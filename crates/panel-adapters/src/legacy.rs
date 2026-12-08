//! Legacy Xray routing rules sent by V2Board-family panels.
//!
//! Both the V2Node API and the classic UniProxy API can describe routing with a
//! flat `routes` array:
//!
//! ```json
//! {"id": 7, "match": ["domain:example.com"], "action": "dns", "action_value": "1.1.1.1"}
//! ```
//!
//! Oxrift uses its own policy model, so this module translates the subset that
//! has an exact Oxrift equivalent. The `dns` action — shown as
//! “指定DNS服务器进行解析” in the panel — becomes a `dns.rules` entry that
//! sends matching domains to the panel-provided upstream. Other actions are
//! reported once per configuration sync and leave other rules untouched.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, SocketAddr},
};

use anyhow::{Result, bail, ensure};
use proxy_config::{
    Dns, DnsCache, DnsNameserver, DnsRule, NameserverSelection, Outbound, Protocol, Routing,
    Security, Transport,
};
use serde_json::Value;

use crate::RoutingPolicy;

/// The panel action that pins a domain to a custom DNS server.
const DNS_ACTION: &str = "dns";

pub(crate) struct LegacyRoutes {
    routes: Vec<Route>,
    invalid: usize,
}

struct Route {
    action: String,
    action_value: Option<String>,
    /// `None` when the panel sent a shape that is neither a string nor an
    /// array, so the route is skipped instead of becoming a catch-all.
    matches: Option<Vec<String>>,
}

impl LegacyRoutes {
    pub(crate) fn parse(values: &[Value]) -> Self {
        let mut routes = Vec::with_capacity(values.len());
        let mut invalid = 0;
        for value in values {
            match Route::parse(value) {
                Some(route) => routes.push(route),
                None => invalid += 1,
            }
        }
        Self { routes, invalid }
    }

    /// Merge the translated rules into the policy assigned by the panel.
    ///
    /// When the panel sent no Oxrift policy but did send DNS rules, a policy
    /// with a single `direct` outbound is created so the rules take effect.
    pub(crate) fn apply(&self, policy: Option<RoutingPolicy>) -> Option<RoutingPolicy> {
        if self.invalid != 0 {
            log::warn!(
                "ignoring {} malformed legacy route rule(s) from the panel",
                self.invalid
            );
        }
        let mut used: BTreeSet<String> = policy
            .as_ref()
            .and_then(|policy| policy.dns.as_ref())
            .map(|dns| dns.nameserver.keys().cloned().collect())
            .unwrap_or_default();
        // GeoSite categories are only available when the assigned policy also
        // brings a GeoSite data source.
        let geosite = policy
            .as_ref()
            .and_then(|policy| policy.geodata.as_ref())
            .is_some_and(|geodata| geodata.geosite.is_some());
        let mut unsupported: BTreeMap<String, usize> = BTreeMap::new();
        let mut nameservers = BTreeMap::new();
        let mut rules = Vec::new();
        let mut fallback: Option<NameserverSelection> = None;
        for route in &self.routes {
            if route.action != DNS_ACTION {
                *unsupported.entry(route.action.clone()).or_default() += 1;
                continue;
            }
            let Some(matches) = route.matches.as_deref() else {
                log::warn!("ignoring legacy DNS route: match is not a string or array");
                continue;
            };
            let servers = match route.dns_nameservers(&mut used) {
                Ok(servers) => servers,
                Err(error) => {
                    log::warn!("ignoring legacy DNS route: {error:#}");
                    continue;
                }
            };
            let names: Vec<String> = servers.iter().map(|(name, _)| name.clone()).collect();
            for (name, address) in servers {
                nameservers
                    .entry(name)
                    .or_insert(DnsNameserver::Address(address));
            }
            let mut matched = false;
            for entry in matches {
                match dns_rule(entry, &names, geosite) {
                    Ok(Some(rule)) => {
                        rules.push(rule);
                        matched = true;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        log::warn!("ignoring legacy DNS route match {entry:?}: {error:#}")
                    }
                }
            }
            if !matched && matches.is_empty() && fallback.is_none() {
                // A DNS action without match rules is the panel's default
                // resolver; apply it to direct targets only so the node's own
                // address keeps using the system resolver.
                fallback = names.into_iter().next().map(NameserverSelection::One);
            }
        }
        if !unsupported.is_empty() {
            let actions = unsupported
                .into_iter()
                .map(|(action, count)| format!("{action}×{count}"))
                .collect::<Vec<_>>()
                .join(", ");
            log::warn!(
                "ignoring legacy route actions without an Oxrift equivalent ({actions}); \
                 recreate them in an Oxrift routing policy to enforce them"
            );
        }
        if rules.is_empty() && fallback.is_none() {
            return policy;
        }
        log::info!(
            "applying {} panel DNS rule(s) with {} custom upstream(s)",
            rules.len(),
            nameservers.len()
        );
        Some(match policy {
            Some(mut policy) => {
                let mut dns = policy.dns.take().unwrap_or_else(empty_dns);
                for (name, address) in nameservers {
                    dns.nameserver.entry(name).or_insert(address);
                }
                dns.rules.extend(rules);
                if dns.direct_nameserver.is_none() {
                    dns.direct_nameserver = fallback;
                }
                policy.dns = Some(dns);
                policy
            }
            None => {
                let mut dns = empty_dns();
                for (name, address) in nameservers {
                    dns.nameserver.insert(name, address);
                }
                dns.rules = rules;
                dns.direct_nameserver = fallback;
                RoutingPolicy {
                    outbounds: BTreeMap::from([("direct".to_owned(), direct_outbound())]),
                    routing: Routing {
                        default_outbound: "direct".to_owned(),
                        resolve_destination: false,
                        rules: Vec::new(),
                    },
                    dns: Some(dns),
                    geodata: None,
                }
            }
        })
    }
}

impl Route {
    fn parse(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let action = object.get("action")?.as_str()?.trim().to_ascii_lowercase();
        let matches = match object.get("match") {
            None | Some(Value::Null) => Some(Vec::new()),
            // Legacy rows may store one entry as a bare JSON string.
            Some(Value::String(text)) => {
                let text = text.trim();
                Some(if text.is_empty() {
                    Vec::new()
                } else {
                    vec![text.to_owned()]
                })
            }
            Some(Value::Array(entries)) => Some(
                entries
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_owned)
                    .collect(),
            ),
            Some(_) => None,
        };
        let action_value = match object.get("action_value") {
            Some(Value::String(text)) => Some(text.clone()),
            Some(Value::Number(number)) => Some(number.to_string()),
            _ => None,
        };
        Some(Self {
            action,
            action_value,
            matches,
        })
    }

    /// Normalize every upstream from `action_value` and return unique names.
    ///
    /// The panel stores `1.1.1.1`, `8.8.8.8:53`, `tcp://…`, `https://…/dns-query`
    /// and comma-separated lists in the same field.
    fn dns_nameservers(&self, used: &mut BTreeSet<String>) -> Result<Vec<(String, String)>> {
        let value = self
            .action_value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("DNS route has no action_value"))?;
        let mut servers = Vec::new();
        let mut failures = Vec::new();
        for (index, part) in value.split(',').enumerate() {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            match normalize_address(part).and_then(|address| {
                proxy_core::dns::validate_upstream(&address)?;
                Ok(address)
            }) {
                Ok(address) => servers.push((unique_name(format!("panel_{index}"), used), address)),
                Err(error) => failures.push(format!("{part:?}: {error:#}")),
            }
        }
        ensure!(
            !servers.is_empty(),
            "no usable DNS server ({})",
            failures.join("; ")
        );
        if !failures.is_empty() {
            log::warn!(
                "skipping unsupported legacy DNS upstream(s): {}",
                failures.join("; ")
            );
        }
        Ok(servers)
    }
}

/// Build a DNS rule for one Xray match entry. Every entry becomes its own rule
/// because Xray alternatives are OR-ed while Oxrift combines rule conditions.
fn dns_rule(entry: &str, nameservers: &[String], geosite: bool) -> Result<Option<DnsRule>> {
    let (kind, value) = split_match(entry);
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if matches!(kind, MatchKind::GeoSite) && !geosite {
        log::warn!(
            "skipping legacy DNS match {entry:?}: GeoSite DNS rules need a panel geodata.geosite source"
        );
        return Ok(None);
    }
    let mut rule = DnsRule {
        domains: Vec::new(),
        domain_suffixes: Vec::new(),
        domain_keywords: Vec::new(),
        domain_wildcards: Vec::new(),
        domain_regexes: Vec::new(),
        geosite: Vec::new(),
        rule_set: Vec::new(),
        nameserver: NameserverSelection::Many(nameservers.to_vec()),
    };
    let target = match kind {
        MatchKind::Full => &mut rule.domains,
        MatchKind::Suffix => &mut rule.domain_suffixes,
        MatchKind::Keyword => &mut rule.domain_keywords,
        MatchKind::Regexp => &mut rule.domain_regexes,
        MatchKind::GeoSite => &mut rule.geosite,
        MatchKind::Unsupported(name) => bail!("unsupported match prefix {name}:"),
    };
    target.push(value.to_owned());
    Ok(Some(rule))
}

enum MatchKind<'a> {
    Full,
    Suffix,
    Keyword,
    Regexp,
    GeoSite,
    Unsupported(&'a str),
}

fn split_match(entry: &str) -> (MatchKind<'_>, &str) {
    match entry.trim().split_once(':') {
        Some(("full", value)) => (MatchKind::Full, value),
        Some(("domain", value)) => (MatchKind::Suffix, value),
        Some(("keyword", value)) => (MatchKind::Keyword, value),
        Some(("regexp", value)) => (MatchKind::Regexp, value),
        Some(("geosite", value)) => (MatchKind::GeoSite, value),
        Some((prefix, _)) if is_known_prefix(prefix) => (MatchKind::Unsupported(prefix), ""),
        // A bare entry is Xray's `domain:` (suffix) match.
        _ => (MatchKind::Suffix, entry),
    }
}

fn is_known_prefix(prefix: &str) -> bool {
    matches!(
        prefix,
        "geoip" | "ext" | "include" | "attr" | "source" | "dst" | "dport"
    )
}

/// Convert an Xray DNS address into the Oxrift `dns.nameserver` syntax.
fn normalize_address(raw: &str) -> Result<String> {
    let address = raw.trim();
    ensure!(!address.is_empty(), "empty DNS address");
    if let Some((scheme, _)) = address.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        return match scheme.as_str() {
            "https+local" => {
                let rest = &address["https+local://".len()..];
                ensure!(!rest.is_empty(), "empty DoH address");
                Ok(format!("https://{rest}"))
            }
            "https" | "tls" | "tcp" | "udp" => Ok(address.to_owned()),
            "quic" | "h2c" | "dhcp" => bail!("DNS transport {scheme} is not supported"),
            _ => bail!("unknown DNS transport {scheme}"),
        };
    }
    if matches!(
        address.to_ascii_lowercase().as_str(),
        "localhost" | "system" | "os"
    ) {
        return Ok("system".to_owned());
    }
    if address.parse::<SocketAddr>().is_ok() {
        return Ok(format!("udp://{address}"));
    }
    if let Ok(ip) = address.parse::<IpAddr>() {
        return Ok(match ip {
            IpAddr::V4(ip) => format!("udp://{ip}:53"),
            IpAddr::V6(ip) => format!("udp://[{ip}]:53"),
        });
    }
    if let Some((host, port)) = address.rsplit_once(':') {
        ensure!(!host.is_empty(), "missing DNS host");
        ensure!(
            !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()),
            "invalid DNS port {port:?}"
        );
        return Ok(format!("udp://{address}"));
    }
    Ok(format!("udp://{address}:53"))
}

fn unique_name(base: String, used: &mut BTreeSet<String>) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    for index in 2.. {
        let candidate = format!("{base}_{index}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("unique DNS nameserver name")
}

fn empty_dns() -> Dns {
    Dns {
        default_nameserver: NameserverSelection::One("system".to_owned()),
        fallback_nameserver: None,
        fallback_filter: None,
        proxy_server_nameserver: None,
        direct_nameserver: None,
        bootstrap_nameserver: Vec::new(),
        nameserver: BTreeMap::from([(
            "system".to_owned(),
            DnsNameserver::Address("system".to_owned()),
        )]),
        hosts: BTreeMap::new(),
        rules: Vec::new(),
        cache: DnsCache::default(),
        fake_ip: None,
    }
}

fn direct_outbound() -> Outbound {
    Outbound {
        name: None,
        protocol: Protocol::Direct,
        server: None,
        port: None,
        uuid: None,
        encryption: None,
        hysteria2: None,
        tuic: None,
        mieru: None,
        snell: None,
        masque: None,
        flow: None,
        packet_encoding: None,
        multiplex: None,
        udp_over_tcp: None,
        username: None,
        cipher: None,
        password: None,
        transport: Transport::default(),
        security: Security::default(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn route(id: u64, action: &str, action_value: Value, matches: &[&str]) -> Value {
        json!({
            "id": id,
            "action": action,
            "action_value": action_value,
            "match": matches,
        })
    }

    fn address<'a>(dns: &'a Dns, name: &str) -> &'a str {
        match dns.nameserver.get(name).expect("nameserver") {
            DnsNameserver::Address(address) => address,
            DnsNameserver::WithOutbound(_) => panic!("unexpected nameserver options"),
        }
    }

    fn empty_rule(nameserver: Option<&str>, nameservers: &[&str]) -> DnsRule {
        DnsRule {
            domains: Vec::new(),
            domain_suffixes: Vec::new(),
            domain_keywords: Vec::new(),
            domain_wildcards: Vec::new(),
            domain_regexes: Vec::new(),
            geosite: Vec::new(),
            rule_set: Vec::new(),
            nameserver: match nameserver {
                Some(name) => NameserverSelection::One(name.to_owned()),
                None => NameserverSelection::Many(
                    nameservers.iter().map(|name| (*name).to_owned()).collect(),
                ),
            },
        }
    }

    #[test]
    fn xray_dns_addresses_are_normalized() {
        for (raw, expected) in [
            ("1.1.1.1", "udp://1.1.1.1:53"),
            ("8.8.8.8:53", "udp://8.8.8.8:53"),
            (" 8.8.4.4 ", "udp://8.8.4.4:53"),
            ("tcp://9.9.9.9", "tcp://9.9.9.9"),
            ("tcp://9.9.9.9:5353", "tcp://9.9.9.9:5353"),
            ("tls://dot.example.org", "tls://dot.example.org"),
            (
                "https://dns.google/dns-query",
                "https://dns.google/dns-query",
            ),
            (
                "https+local://doh.pub/dns-query",
                "https://doh.pub/dns-query",
            ),
            (
                "[2606:4700:4700::1111]:53",
                "udp://[2606:4700:4700::1111]:53",
            ),
            ("2606:4700:4700::1111", "udp://[2606:4700:4700::1111]:53"),
            ("localhost", "system"),
            ("system", "system"),
        ] {
            assert_eq!(normalize_address(raw).unwrap(), expected, "{raw}");
        }
        assert!(normalize_address("quic://1.1.1.1").is_err());
        assert!(normalize_address("h2c://dns.example.org/dns-query").is_err());
        assert!(normalize_address("   ").is_err());
    }

    #[test]
    fn dns_action_builds_rules_and_nameservers() {
        // 380+ Xray routes, as the panel's 路由管理 page sends them.
        let mut routes: Vec<Value> = (0..380u64)
            .map(|index| {
                let entry = format!("domain:ads{index}.example.org");
                route(index, "block", Value::Null, &[entry.as_str()])
            })
            .collect();
        routes.push(route(
            381,
            "DNS",
            json!("8.8.8.8, 1.1.1.1"),
            &[
                "domain:netflix.com",
                "full:api.example.org",
                "keyword:tracking",
                "regexp:^ads\\.[a-z]+\\.test$",
                "geosite:netflix",
                "geoip:cn",
            ],
        ));
        // Without a GeoSite source the geosite match is skipped; the other
        // four entries still install the panel DNS.
        let legacy = LegacyRoutes::parse(&routes);
        let dns = legacy
            .apply(None)
            .expect("legacy DNS routes create a policy")
            .dns
            .expect("dns config");
        assert_eq!(dns.rules.len(), 4);

        let policy = legacy
            .apply(Some(RoutingPolicy {
                outbounds: BTreeMap::from([("direct".to_owned(), direct_outbound())]),
                routing: Routing {
                    default_outbound: "direct".to_owned(),
                    resolve_destination: false,
                    rules: Vec::new(),
                },
                dns: None,
                geodata: Some(proxy_config::GeoData {
                    geosite: Some(proxy_config::GeoSource::Remote {
                        url: "https://example.org/geosite.dat".to_owned(),
                        sha256: None,
                    }),
                    geoip: None,
                    refresh_interval: None,
                }),
            }))
            .expect("legacy DNS routes merge into the policy");
        assert_eq!(policy.routing.default_outbound, "direct");
        assert!(policy.outbounds.contains_key("direct"));
        let dns = policy.dns.expect("dns config");
        assert_eq!(dns.default_nameserver.names(), ["system"]);
        assert!(dns.nameserver.contains_key("system"));
        assert_eq!(address(&dns, "panel_0"), "udp://8.8.8.8:53");
        assert_eq!(address(&dns, "panel_1"), "udp://1.1.1.1:53");
        // geoip has no DNS equivalent and is skipped, leaving five rules.
        assert_eq!(dns.rules.len(), 5);
        for rule in &dns.rules {
            assert_eq!(rule.nameserver.names(), ["panel_0", "panel_1"]);
        }
        assert_eq!(dns.rules[0].domain_suffixes, vec!["netflix.com"]);
        assert_eq!(dns.rules[1].domains, vec!["api.example.org"]);
        assert_eq!(dns.rules[2].domain_keywords, vec!["tracking"]);
        assert_eq!(dns.rules[3].domain_regexes, vec!["^ads\\.[a-z]+\\.test$"]);
        assert_eq!(dns.rules[4].geosite, vec!["netflix"]);
    }

    #[test]
    fn legacy_rules_merge_into_assigned_policy() {
        let existing = RoutingPolicy {
            outbounds: BTreeMap::from([("direct".to_owned(), direct_outbound())]),
            routing: Routing {
                default_outbound: "direct".to_owned(),
                resolve_destination: false,
                rules: Vec::new(),
            },
            dns: Some(Dns {
                default_nameserver: NameserverSelection::One("office".to_owned()),
                fallback_nameserver: None,
                fallback_filter: None,
                proxy_server_nameserver: None,
                direct_nameserver: None,
                bootstrap_nameserver: Vec::new(),
                nameserver: BTreeMap::from([(
                    "office".to_owned(),
                    DnsNameserver::Address("udp://192.0.2.53:53".to_owned()),
                )]),
                hosts: BTreeMap::new(),
                rules: vec![DnsRule {
                    domain_suffixes: vec!["office.example.org".to_owned()],
                    ..empty_rule(Some("office"), &[])
                }],
                cache: DnsCache::default(),
                fake_ip: None,
            }),
            geodata: None,
        };
        let routes = [route(
            9,
            "dns",
            json!("https://dns.google/dns-query"),
            &["domain:blocked.example"],
        )];
        let policy = LegacyRoutes::parse(&routes)
            .apply(Some(existing))
            .expect("policy");
        let dns = policy.dns.expect("dns config");
        assert_eq!(dns.default_nameserver.names(), ["office"]);
        assert_eq!(dns.rules.len(), 2);
        assert_eq!(dns.rules[1].domain_suffixes, vec!["blocked.example"]);
        assert_eq!(address(&dns, "panel_0"), "https://dns.google/dns-query");
    }

    #[test]
    fn routes_without_dns_action_leave_the_policy_untouched() {
        let routes = [
            route(1, "block", Value::Null, &["domain:ads.example.org"]),
            route(2, "route", json!({"tag": "direct"}), &["domain:a.example"]),
        ];
        assert!(LegacyRoutes::parse(&routes).apply(None).is_none());
    }

    #[test]
    fn dns_route_without_match_sets_the_direct_resolver() {
        let routes = [route(1, "dns", json!("tcp://9.9.9.9"), &[])];
        let policy = LegacyRoutes::parse(&routes).apply(None).expect("policy");
        let dns = policy.dns.expect("dns config");
        assert_eq!(
            dns.direct_nameserver.as_ref().map(NameserverSelection::names),
            Some(&["panel_0".to_owned()][..])
        );
        assert!(dns.rules.is_empty());
    }

    #[test]
    fn string_match_is_accepted_and_object_match_is_skipped() {
        let routes = [
            json!({"id": 1, "match": "plain.example.org", "action": "dns", "action_value": "1.1.1.1"}),
            json!({"id": 2, "match": {"1": "z"}, "action": "dns", "action_value": "8.8.8.8"}),
        ];
        let policy = LegacyRoutes::parse(&routes).apply(None).expect("policy");
        let dns = policy.dns.expect("dns config");
        assert_eq!(dns.rules.len(), 1);
        assert_eq!(dns.rules[0].domain_suffixes, vec!["plain.example.org"]);
        // The malformed match must not become a catch-all resolver.
        assert!(dns.direct_nameserver.is_none());
        let addresses: Vec<&str> = dns
            .nameserver
            .values()
            .filter_map(|nameserver| match nameserver {
                DnsNameserver::Address(address) => Some(address.as_str()),
                DnsNameserver::WithOutbound(_) => None,
            })
            .collect();
        assert!(!addresses.contains(&"udp://8.8.8.8:53"));
    }

    #[test]
    fn invalid_entries_are_skipped_instead_of_failing_the_sync() {
        let routes = [
            json!({"id": 1}),
            json!({"action": 42}),
            route(3, "dns", Value::Null, &["domain:ignored.example"]),
            route(
                4,
                "dns",
                json!("quic://1.1.1.1"),
                &["domain:ignored2.example"],
            ),
        ];
        assert!(LegacyRoutes::parse(&routes).apply(None).is_none());
    }
}
