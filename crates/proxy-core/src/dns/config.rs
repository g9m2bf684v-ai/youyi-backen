use std::{collections::BTreeMap, net::IpAddr, sync::Arc};

use anyhow::{Context, Result, ensure};
use hickory_proto::rr::Name;
use proxy_config::{Dns, DnsNameserver, Outbound, Protocol};

use crate::routing::{
    geodata::{Category, GeoData},
    matcher::DomainMatcher,
};

use super::upstream::{Connectors, Endpoint, Upstream, domain_name};

pub(super) struct Settings {
    pub upstreams: Vec<Nameserver>,
    pub node: Option<usize>,
    pub direct: usize,
    pub bootstrap: Vec<Endpoint>,
    pub hosts: BTreeMap<Name, Arc<[IpAddr]>>,
    pub rules: Vec<(RuleMatcher, Vec<usize>)>,
    pub connectors: Connectors,
    pub geo: Option<Arc<GeoData>>,
}

pub(super) struct Nameserver {
    pub name: String,
    pub upstream: Upstream,
    pub via: Option<String>,
}

/// A DNS rule condition. The domain lists and the GeoSite categories are
/// alternatives: a name matches the rule when any of them matches.
pub(super) struct RuleMatcher {
    domains: DomainMatcher,
    sites: Vec<Arc<Category>>,
}

impl RuleMatcher {
    pub(super) fn matches(&self, domain: &str, geo: Option<&GeoData>) -> bool {
        if !self.domains.is_empty() && self.domains.matches(domain) {
            return true;
        }
        self.sites
            .iter()
            .any(|site| geo.is_some_and(|geo| geo.matches_site(site, domain)))
    }
}

impl Settings {
    pub(super) fn new(
        config: Dns,
        outbounds: &BTreeMap<String, Outbound>,
        geodata: Option<Arc<GeoData>>,
    ) -> Result<Self> {
        ensure!(
            !config.nameserver.is_empty(),
            "nameserver must contain at least one entry"
        );
        ensure!(
            config.cache.max_entries <= 65536,
            "cache.max_entries exceeds 65536"
        );
        let mut ids = BTreeMap::new();
        let mut connectors = Connectors::default();
        let upstreams = config
            .nameserver
            .into_iter()
            .enumerate()
            .map(|(id, (name, value))| {
                let nameserver = Nameserver::new(name.clone(), value, outbounds, &mut connectors)
                    .with_context(|| format!("nameserver.{name}"))?;
                ids.insert(name, id);
                Ok(nameserver)
            })
            .collect::<Result<Vec<_>>>()?;
        let resolve = |name: &str| {
            ids.get(name)
                .copied()
                .with_context(|| format!("unknown DNS nameserver {name:?}"))
        };
        let default = resolve(&config.default_nameserver).context("default_nameserver")?;
        let direct = config
            .direct_nameserver
            .as_deref()
            .map(resolve)
            .transpose()
            .context("direct_nameserver")?
            .unwrap_or(default);
        let node = config
            .proxy_server_nameserver
            .as_deref()
            .map(resolve)
            .transpose()
            .context("proxy_server_nameserver")?;
        if let Some(id) = node
            && let Some(outbound) = &upstreams[id].via
        {
            anyhow::bail!(
                "proxy_server_nameserver must be direct: nameserver.{} uses outbounds.{outbound}.server, which needs proxy_server_nameserver",
                upstreams[id].name
            );
        }
        let bootstrap = config
            .bootstrap_nameserver
            .iter()
            .enumerate()
            .map(|(index, address)| {
                Endpoint::bootstrap(address)
                    .with_context(|| format!("bootstrap_nameserver[{index}]"))
            })
            .collect::<Result<_>>()?;
        let mut hosts = BTreeMap::new();
        for (name, addresses) in config.hosts {
            let domain = domain_name(&name).with_context(|| format!("hosts.{name}"))?;
            ensure!(!addresses.is_empty(), "hosts.{name} requires an IP address");
            ensure!(
                hosts.insert(domain, addresses.into()).is_none(),
                "duplicate DNS host {name:?}"
            );
        }
        let rules = config
            .rules
            .into_iter()
            .enumerate()
            .map(|(index, rule)| {
                compile_rule(rule, geodata.as_deref(), &resolve)
                    .with_context(|| format!("rules[{index}]"))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            upstreams,
            node,
            direct,
            bootstrap,
            hosts,
            rules,
            connectors,
            geo: geodata,
        })
    }
}

fn compile_rule(
    rule: proxy_config::DnsRule,
    geodata: Option<&GeoData>,
    resolve: &impl Fn(&str) -> Result<usize>,
) -> Result<(RuleMatcher, Vec<usize>)> {
    ensure!(
        rule.nameserver.is_none() || rule.nameservers.is_empty(),
        "use either nameserver or nameservers"
    );
    let names = match rule.nameserver {
        Some(name) => vec![name],
        None => rule.nameservers,
    };
    ensure!(!names.is_empty(), "rule requires a nameserver");
    let mut ids = Vec::with_capacity(names.len());
    for name in &names {
        let id = resolve(name).context("nameserver")?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let domains = DomainMatcher::new(
        rule.domains,
        rule.domain_suffixes,
        rule.domain_keywords,
        rule.domain_wildcards,
        rule.domain_regexes,
    )?;
    let sites = rule
        .geosite
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let geodata = geodata.context("geosite requires geodata.geosite")?;
            geodata
                .resolve_site(name)
                .with_context(|| format!("geosite[{index}]"))
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        !domains.is_empty() || !sites.is_empty(),
        "rule requires a domain condition"
    );
    Ok((RuleMatcher { domains, sites }, ids))
}

impl Nameserver {
    fn new(
        name: String,
        config: DnsNameserver,
        outbounds: &BTreeMap<String, Outbound>,
        connectors: &mut Connectors,
    ) -> Result<Self> {
        ensure!(
            !name.trim().is_empty() && name.trim() == name,
            "invalid nameserver name"
        );
        let (address, via) = match config {
            DnsNameserver::Address(address) => (address, None),
            DnsNameserver::WithOutbound(options) => (options.address, options.via),
        };
        let upstream = Upstream::parse(&address).context("address")?;
        let via = if let Some(via) = via {
            let outbound = outbounds
                .get(&via)
                .with_context(|| format!("via references unknown outbound {via:?}"))?;
            ensure!(
                outbound.protocol != Protocol::Reject,
                "via cannot use a reject outbound"
            );
            ensure!(
                !matches!(upstream, Upstream::System),
                "system nameserver cannot use via"
            );
            (outbound.protocol != Protocol::Direct).then_some(via)
        } else {
            None
        };
        if let Upstream::Network(endpoint) = &upstream {
            connectors.configure(endpoint)?;
        }
        Ok(Self {
            name,
            upstream,
            via,
        })
    }
}
