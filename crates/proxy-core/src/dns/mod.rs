mod cache;
mod config;
mod doh;
mod upstream;

use std::{
    collections::BTreeMap,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, anyhow};
use hickory_proto::rr::{Name, RecordType};
use proxy_config::{Dns, Outbound};
use tokio::net::{TcpStream, UdpSocket, lookup_host};

use crate::{
    protocol::{
        Destination,
        address::{Host, connect_udp_address},
    },
    routing::{geodata::GeoData, matcher::normalize_domain},
};

use self::{
    cache::{Cache, Key, Work},
    config::Settings,
    upstream::{Upstream, domain_name},
};

pub(crate) use upstream::ProxyDial;

/// Check that an address is accepted by the `dns.nameserver` parser.
pub fn validate_upstream(address: &str) -> Result<()> {
    Upstream::parse(address).map(|_| ())
}

const QUERY_TIMEOUT: Duration = Duration::from_secs(3);
const BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Clone, Default)]
pub struct Resolver {
    state: Option<Arc<State>>,
    proxy: Option<Arc<BTreeMap<String, Arc<dyn ProxyDial>>>>,
}

#[derive(Clone, Default)]
pub(crate) struct NodeResolver(Option<Arc<State>>);

struct State {
    settings: Settings,
    cache: Arc<Cache>,
}

impl Resolver {
    pub(crate) fn new(
        config: Option<Dns>,
        outbounds: &BTreeMap<String, Outbound>,
        geodata: Option<Arc<GeoData>>,
    ) -> Result<Self> {
        let state = config
            .map(|config| {
                let capacity = config.cache.max_entries;
                let settings = Settings::new(config, outbounds, geodata).context("dns")?;
                Ok::<_, anyhow::Error>(Arc::new(State {
                    settings,
                    cache: Arc::new(Cache::new(capacity)),
                }))
            })
            .transpose()?;
        Ok(Self { state, proxy: None })
    }

    pub(crate) fn via_names(&self) -> impl Iterator<Item = &str> {
        self.state
            .iter()
            .flat_map(|state| state.settings.upstreams.iter())
            .filter_map(|nameserver| nameserver.via.as_deref())
    }

    pub(crate) fn with_proxy(mut self, proxies: BTreeMap<String, Arc<dyn ProxyDial>>) -> Self {
        if !proxies.is_empty() {
            self.proxy = Some(Arc::new(proxies));
        }
        self
    }

    pub(crate) fn nodes(&self) -> NodeResolver {
        NodeResolver(self.state.clone())
    }

    pub(crate) async fn tcp(&self, target: &Destination) -> Result<TcpStream> {
        if let (Some(state), Host::Domain(host)) = (&self.state, &target.host) {
            let addresses = self.target(state, host, target.port).await?;
            return Ok(TcpStream::connect(addresses.as_slice()).await?);
        }
        Ok(target.connect().await?)
    }

    pub async fn udp(&self, target: &Destination) -> Result<UdpSocket> {
        connect_udp_address(self.udp_address(target).await?).await
    }

    pub async fn udp_address(&self, target: &Destination) -> Result<SocketAddr> {
        match (&target.host, &self.state) {
            (Host::Ip(ip), _) => Ok(SocketAddr::new(*ip, target.port)),
            (Host::Domain(host), Some(state)) => self
                .target(state, host, target.port)
                .await?
                .into_iter()
                .next()
                .context("UDP target not resolved"),
            (Host::Domain(host), None) => lookup_host((host.as_str(), target.port))
                .await?
                .next()
                .context("UDP target not resolved"),
        }
    }

    async fn target(&self, state: &Arc<State>, host: &str, port: u16) -> Result<Vec<SocketAddr>> {
        let domain = normalize_domain(host);
        let settings = &state.settings;
        // A rule may list several upstreams; they are tried in order so a
        // panel-provided "1.1.1.1,8.8.8.8" list still resolves when the first
        // server is unreachable.
        // Borrow the rule's upstream list instead of cloning it: this runs for
        // every direct connection, including cache hits.
        let ids: &[usize] = settings
            .rules
            .iter()
            .find(|(rule, _)| rule.matches(&domain, settings.geo.as_deref()))
            .map_or_else(
                || std::slice::from_ref(&settings.direct),
                |(_, ids)| ids.as_slice(),
            );
        let mut failure = None;
        for &id in ids {
            let via = settings.upstreams[id]
                .via
                .as_ref()
                .map(|name| {
                    self.proxy
                        .as_ref()
                        .and_then(|proxies| proxies.get(name))
                        .cloned()
                        .with_context(|| format!("DNS proxy outbound {name:?} is unavailable"))
                })
                .transpose()?;
            match state
                .addresses(host, port, Some(id), Work::Target, via)
                .await
            {
                Ok(addresses) if !addresses.is_empty() => return Ok(addresses),
                Ok(_) => {}
                Err(error) => failure = Some(error),
            }
        }
        Err(failure.unwrap_or_else(|| anyhow!("DNS rule has no usable nameserver")))
    }
}

impl NodeResolver {
    pub(crate) fn configured(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) async fn addresses(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>> {
        if let Ok(ip) = host.parse() {
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        if let Some(state) = &self.0 {
            return state
                .addresses(host, port, state.settings.node, Work::Node, None)
                .await;
        }
        Ok(lookup_host((host, port)).await?.collect())
    }

    pub(crate) async fn tcp(&self, host: &str, port: u16) -> Result<TcpStream> {
        if !self.configured() {
            return Ok(TcpStream::connect((host, port)).await?);
        }
        Ok(TcpStream::connect(self.addresses(host, port).await?.as_slice()).await?)
    }

    pub(crate) async fn udp_address(&self, host: &str, port: u16) -> Result<SocketAddr> {
        self.addresses(host, port)
            .await?
            .into_iter()
            .next()
            .context("UDP peer not resolved")
    }
}

impl State {
    async fn addresses(
        self: &Arc<Self>,
        host: &str,
        port: u16,
        id: Option<usize>,
        work: Work,
        via: Option<Arc<dyn ProxyDial>>,
    ) -> Result<Vec<SocketAddr>> {
        let name = domain_name(host).with_context(|| format!("invalid DNS name {host:?}"))?;
        if let Some(ips) = self.settings.hosts.get(&name) {
            return Ok(socket_addresses(ips.iter().copied(), port));
        }
        let Some(id) =
            id.filter(|&id| matches!(self.settings.upstreams[id].upstream, Upstream::Network(_)))
        else {
            return Ok(lookup_host((host, port)).await?.collect());
        };
        let nameserver = &self.settings.upstreams[id];
        let (v4, v6) = tokio::join!(
            self.query(id, name.clone(), RecordType::A, work, via.clone()),
            self.query(id, name, RecordType::AAAA, work, via),
        );
        combine(v4, v6, port)
            .with_context(|| format!("resolve {host:?} with dns.nameserver.{}", nameserver.name))
    }

    async fn query(
        self: &Arc<Self>,
        id: usize,
        name: Name,
        kind: RecordType,
        work: Work,
        via: Option<Arc<dyn ProxyDial>>,
    ) -> Result<Arc<[IpAddr]>> {
        let state = self.clone();
        let key = Key {
            upstream: id,
            name: name.clone(),
            kind,
        };
        self.cache
            .lookup(key, work, QUERY_TIMEOUT, move || async move {
                let Upstream::Network(endpoint) = &state.settings.upstreams[id].upstream else {
                    unreachable!("system resolver does not issue wire queries");
                };
                let addresses = match &endpoint.host {
                    Host::Ip(ip) => vec![SocketAddr::new(*ip, endpoint.port)],
                    Host::Domain(host) => state.bootstrap(host, endpoint.port).await?,
                };
                endpoint
                    .lookup(
                        &addresses,
                        name,
                        kind,
                        &state.settings.connectors,
                        via.as_deref(),
                    )
                    .await
            })
            .await
    }

    async fn bootstrap(self: &Arc<Self>, host: &str, port: u16) -> Result<Vec<SocketAddr>> {
        let name = domain_name(host)?;
        if let Some(ips) = self.settings.hosts.get(&name) {
            return Ok(socket_addresses(ips.iter().copied(), port));
        }
        if self.settings.bootstrap.is_empty() {
            return Ok(lookup_host((host, port)).await?.collect());
        }
        let mut last = None;
        for index in 0..self.settings.bootstrap.len() {
            let (v4, v6) = tokio::join!(
                self.bootstrap_query(index, name.clone(), RecordType::A),
                self.bootstrap_query(index, name.clone(), RecordType::AAAA),
            );
            match combine(v4, v6, port) {
                Ok(addresses) => return Ok(addresses),
                Err(error) => last = Some(error),
            }
        }
        Err(last.expect("nonempty bootstrap list"))
            .with_context(|| format!("bootstrap DNS host {host:?}"))
    }

    async fn bootstrap_query(
        self: &Arc<Self>,
        index: usize,
        name: Name,
        kind: RecordType,
    ) -> Result<Arc<[IpAddr]>> {
        let state = self.clone();
        let key = Key {
            upstream: self.settings.upstreams.len() + index,
            name: name.clone(),
            kind,
        };
        self.cache
            .lookup(
                key,
                Work::Bootstrap,
                BOOTSTRAP_TIMEOUT,
                move || async move {
                    let endpoint = &state.settings.bootstrap[index];
                    let Host::Ip(ip) = endpoint.host else {
                        unreachable!("bootstrap has an IP address")
                    };
                    endpoint
                        .lookup(
                            &[SocketAddr::new(ip, endpoint.port)],
                            name,
                            kind,
                            &state.settings.connectors,
                            None,
                        )
                        .await
                },
            )
            .await
    }
}

fn socket_addresses(ips: impl Iterator<Item = IpAddr>, port: u16) -> Vec<SocketAddr> {
    ips.map(|ip| SocketAddr::new(ip, port)).collect()
}

fn combine(
    v4: Result<Arc<[IpAddr]>>,
    v6: Result<Arc<[IpAddr]>>,
    port: u16,
) -> Result<Vec<SocketAddr>> {
    let ips = v4
        .as_deref()
        .unwrap_or_default()
        .iter()
        .chain(v6.as_deref().unwrap_or_default())
        .copied();
    let addresses = socket_addresses(ips, port);
    if addresses.is_empty() {
        return Err(v4
            .err()
            .or_else(|| v6.err())
            .unwrap_or_else(|| anyhow!("no IPv4 or IPv6 address")));
    }
    Ok(addresses)
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, net::Ipv4Addr};

    use hickory_proto::{
        op::Message,
        rr::{RData, Record, RecordType, rdata::A},
    };
    use proxy_config::{DnsCache, DnsNameserver, DnsRule};
    use tokio::net::UdpSocket;

    use super::*;

    /// Minimal UDP DNS server that answers every A query with `ip`.
    async fn upstream(ip: Ipv4Addr) -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buffer = [0; 2048];
            loop {
                let Ok((count, peer)) = socket.recv_from(&mut buffer).await else {
                    break;
                };
                let Ok(request) = Message::from_vec(&buffer[..count]) else {
                    continue;
                };
                let mut response = Message::response(request.metadata.id, request.metadata.op_code);
                response.metadata.recursion_desired = true;
                response.metadata.recursion_available = true;
                response.queries = request.queries.clone();
                for query in &request.queries {
                    if query.query_type() == RecordType::A {
                        response.answers.push(Record::from_rdata(
                            query.name().clone(),
                            60,
                            RData::A(A(ip)),
                        ));
                    }
                }
                if let Ok(packet) = response.to_vec() {
                    let _ = socket.send_to(&packet, peer).await;
                }
            }
        });
        address
    }

    fn rule(nameservers: &[&str]) -> DnsRule {
        DnsRule {
            domains: Vec::new(),
            domain_suffixes: vec!["netflix.com".to_owned()],
            domain_keywords: Vec::new(),
            domain_wildcards: Vec::new(),
            domain_regexes: Vec::new(),
            geosite: Vec::new(),
            nameserver: None,
            nameservers: nameservers.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    fn config(custom: SocketAddr, default: SocketAddr, servers: &[&str]) -> Dns {
        let mut nameserver = BTreeMap::new();
        nameserver.insert(
            "system".to_owned(),
            DnsNameserver::Address("system".to_owned()),
        );
        nameserver.insert(
            "custom".to_owned(),
            DnsNameserver::Address(format!("udp://{custom}")),
        );
        nameserver.insert(
            "default".to_owned(),
            DnsNameserver::Address(format!("udp://{default}")),
        );
        Dns {
            default_nameserver: "default".to_owned(),
            proxy_server_nameserver: None,
            direct_nameserver: None,
            bootstrap_nameserver: Vec::new(),
            nameserver,
            hosts: BTreeMap::new(),
            rules: vec![rule(servers)],
            cache: DnsCache::default(),
        }
    }

    #[tokio::test]
    async fn matched_domains_use_the_rule_nameserver() {
        let custom = upstream(Ipv4Addr::new(10, 0, 0, 1)).await;
        let default = upstream(Ipv4Addr::new(10, 0, 0, 2)).await;
        let resolver = Resolver::new(
            Some(config(custom, default, &["custom"])),
            &BTreeMap::new(),
            None,
        )
        .expect("dns config");
        let state = resolver.state.as_ref().expect("dns state");
        let matched = resolver
            .target(state, "www.netflix.com", 443)
            .await
            .expect("matched query");
        assert_eq!(matched[0].ip(), IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)));
        let unmatched = resolver
            .target(state, "example.org", 443)
            .await
            .expect("unmatched query");
        assert_eq!(unmatched[0].ip(), IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)));
    }

    #[tokio::test]
    async fn nameserver_lists_fall_back_in_order() {
        let custom = upstream(Ipv4Addr::new(10, 0, 0, 1)).await;
        let default = upstream(Ipv4Addr::new(10, 0, 0, 2)).await;
        // Bind and drop a socket so the first upstream is certainly closed.
        let dead = {
            let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            socket.local_addr().unwrap()
        };
        let mut dns = config(custom, default, &["dead", "custom"]);
        dns.nameserver.insert(
            "dead".to_owned(),
            DnsNameserver::Address(format!("udp://{dead}")),
        );
        let resolver = Resolver::new(Some(dns), &BTreeMap::new(), None).expect("dns config");
        let state = resolver.state.as_ref().expect("dns state");
        let matched = resolver
            .target(state, "www.netflix.com", 443)
            .await
            .expect("fallback query");
        assert_eq!(matched[0].ip(), IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)));
    }
}
