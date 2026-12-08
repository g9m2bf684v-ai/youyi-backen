//! Classic V2Board / Xboard / V3Board node API.
//!
//! Classic panels describe one node per protocol row:
//!
//! * `GET  {base}/api/v1/server/UniProxy/config?node_type=vless&node_id=1&token=...`
//! * `GET  {base}/api/v1/server/UniProxy/user?node_type=vless&node_id=1&token=...`
//! * `POST {base}/api/v1/server/UniProxy/push?node_type=vless&node_id=1&token=...`
//! * `POST {base}/api/v1/server/UniProxy/alive?node_type=vless&node_id=1&token=...`
//!
//! The per-protocol config uses different field names and a string `network`,
//! so it is normalized into the managed-node shape and decoded by the same
//! validation path as the `v2node` interface.

use std::{
    collections::{BTreeMap, HashMap},
    net::IpAddr,
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use proxy_core::users::UserSpec;
use reqwest::{Client, Method, Response, StatusCode, Url, header};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    Node, Panel, PanelFuture, PemIdentity, TrafficError, Update, UserList, body_cache::BodyCache,
    identity::LocalIdentity,
};

const MAX_BODY: usize = 16 * 1024 * 1024;
const DEFAULT_PULL: Duration = Duration::from_secs(60);
const DEFAULT_PUSH: Duration = Duration::from_secs(60);

pub struct V2Board {
    base: Url,
    token: String,
    node_type: String,
    client: Client,
    identity: Option<LocalIdentity>,
    pull_interval: Duration,
    push_interval: Duration,
    bodies: BodyCache,
}

impl V2Board {
    pub fn new(
        url: &str,
        token: String,
        node_type: &str,
        proxy: Option<reqwest::Proxy>,
        identity_files: Option<(PathBuf, PathBuf)>,
        pull_interval: Option<u64>,
        push_interval: Option<u64>,
    ) -> Result<Self> {
        let base = Url::parse(url).context("invalid panel URL")?;
        let local = base.host_str().is_some_and(|host| {
            host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
        });
        ensure!(
            base.scheme() == "https" || local && base.scheme() == "http",
            "panel URL requires HTTPS"
        );
        ensure!(
            base.username().is_empty()
                && base.password().is_none()
                && base.query().is_none()
                && base.fragment().is_none(),
            "panel URL contains authentication or extra components"
        );
        ensure!(!token.is_empty(), "panel token is empty");
        let node_type = node_type.trim().to_ascii_lowercase();
        ensure!(
            matches!(
                node_type.as_str(),
                "vless"
                    | "vmess"
                    | "trojan"
                    | "shadowsocks"
                    | "hysteria2"
                    | "tuic"
                    | "anytls"
                    | "mieru"
            ),
            "unsupported classic node type {node_type}"
        );
        let mut client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(15));
        if let Some(proxy) = proxy {
            client = client.proxy(proxy);
        }
        let client = client.build()?;
        Ok(Self {
            base,
            token,
            node_type,
            client,
            identity: identity_files.map(|(cert, key)| LocalIdentity::new(cert, key)),
            pull_interval: Duration::from_secs(pull_interval.unwrap_or(DEFAULT_PULL.as_secs())),
            push_interval: Duration::from_secs(push_interval.unwrap_or(DEFAULT_PUSH.as_secs())),
            bodies: BodyCache::default(),
        })
    }

    pub fn origin(&self) -> String {
        self.base.origin().ascii_serialization()
    }

    fn request(&self, id: u64, method: Method, path: &str) -> Result<reqwest::RequestBuilder> {
        let id = id.to_string();
        // Keep a panel mounted under a sub-path (https://host/proxy) intact.
        let base = self.base.as_str().trim_end_matches('/');
        let url = Url::parse(&format!("{base}{path}"))?;
        Ok(self.client.request(method, url).query(&[
            ("token", self.token.as_str()),
            ("node_type", self.node_type.as_str()),
            ("node_id", id.as_str()),
        ]))
    }

    async fn get(
        &self,
        id: u64,
        path: &str,
        etag: Option<&str>,
        dedupe: bool,
    ) -> Result<Update<Value>> {
        let mut request = self.request(id, Method::GET, path)?;
        if let Some(tag) = etag {
            // Classic panels echo the ETag verbatim, including the quotes.
            request = request.header(header::IF_NONE_MATCH, tag);
        }
        let response = request.send().await.map_err(reqwest::Error::without_url)?;
        if response.status() == StatusCode::NOT_MODIFIED {
            ensure!(etag.is_some(), "unexpected panel 304");
            return Ok(Update::Unchanged);
        }
        ensure!(
            response.status().is_success(),
            "panel returned HTTP {} for node {id}",
            response.status()
        );
        let etag = response
            .headers()
            .get(header::ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_body(response).await?;
        if dedupe && self.bodies.unchanged(id, path, &body) {
            return Ok(Update::Unchanged);
        }
        let value: Value = serde_json::from_slice(&body).context("invalid panel JSON")?;
        let value = unwrap_data(value);
        if let Some(message) = panel_failure(&value) {
            bail!("panel rejected node {id}: {message}");
        }
        Ok(Update::Changed { value, etag })
    }

    /// Check whether this panel speaks the classic UniProxy API without
    /// touching the body cache (see `V2Node::probe`).
    pub(crate) async fn probe(&self, id: u64) -> Result<()> {
        self.get(id, CONFIG, None, false).await.map(|_| ())
    }

    async fn post<T: Serialize>(
        &self,
        id: u64,
        path: &str,
        value: &T,
    ) -> Result<(), TrafficError> {
        let request = self
            .request(id, Method::POST, path)
            .map_err(TrafficError::NotApplied)?
            .json(value)
            .build()
            .map_err(|error| TrafficError::NotApplied(error.without_url().into()))?;
        let response = self.client.execute(request).await.map_err(|error| {
            let connect = error.is_connect();
            let error = error.without_url().into();
            if connect {
                TrafficError::NotApplied(error)
            } else {
                TrafficError::Unconfirmed(error)
            }
        })?;
        if !response.status().is_success() {
            let status = response.status();
            let error = anyhow::anyhow!("panel report HTTP {status}");
            return Err(match status {
                StatusCode::BAD_REQUEST
                | StatusCode::UNAUTHORIZED
                | StatusCode::FORBIDDEN
                | StatusCode::NOT_FOUND
                | StatusCode::METHOD_NOT_ALLOWED => TrafficError::NotApplied(error),
                _ => TrafficError::Unconfirmed(error),
            });
        }
        let body = read_body(response)
            .await
            .map_err(TrafficError::Unconfirmed)?;
        if body.is_empty() {
            return Ok(());
        }
        let Ok(value) = serde_json::from_slice::<Value>(&body) else {
            return Ok(());
        };
        let value = unwrap_data(value);
        if let Some(message) = panel_failure(&value) {
            return Err(TrafficError::Unconfirmed(anyhow::anyhow!(
                "panel rejected the report: {message}"
            )));
        }
        if value.get("data").and_then(Value::as_bool) == Some(false) {
            return Err(TrafficError::Unconfirmed(anyhow::anyhow!(
                "panel did not acknowledge the report"
            )));
        }
        Ok(())
    }

}

const CONFIG: &str = "/api/v1/server/UniProxy/config";
const USERS: &str = "/api/v1/server/UniProxy/user";
const TRAFFIC: &str = "/api/v1/server/UniProxy/push";
const ONLINE: &str = "/api/v1/server/UniProxy/alive";

impl Panel for V2Board {
    fn node<'a>(&'a self, id: u64, etag: Option<&'a str>) -> PanelFuture<'a, Update<Node>> {
        Box::pin(async move {
            let snapshot = match &self.identity {
                Some(identity) => Some(identity.snapshot().await?),
                None => None,
            };
            // A renewed certificate must not be hidden behind a 304 or an
            // unchanged body.
            let refresh = snapshot.as_ref().is_some_and(|s| s.changed);
            let conditional = if refresh { None } else { etag };
            match self.get(id, CONFIG, conditional, !refresh).await? {
                Update::Unchanged => Ok(Update::Unchanged),
                Update::Changed { value, etag } => {
                    let pem = snapshot
                        .as_ref()
                        .filter(|_| tls_mode(&value) == 1)
                        .map(|snapshot| &snapshot.pem);
                    let node = normalize(
                        value,
                        &self.node_type,
                        pem,
                        self.pull_interval,
                        self.push_interval,
                    )?;
                    if let (Some(identity), Some(snapshot)) = (&self.identity, &snapshot) {
                        identity.commit(snapshot.hash);
                    }
                    Ok(Update::Changed { value: node, etag })
                }
            }
        })
    }

    fn users<'a>(&'a self, id: u64, etag: Option<&'a str>) -> PanelFuture<'a, Update<UserList>> {
        Box::pin(async move {
            match self.get(id, USERS, etag, true).await? {
                Update::Unchanged => Ok(Update::Unchanged),
                Update::Changed { value, etag } => {
                    let users = value
                        .get("users")
                        .or_else(|| value.get("data"))
                        .and_then(Value::as_array)
                        .context("panel user response has no users array")?;
                    let mut specs = Vec::with_capacity(users.len());
                    let mut password_overrides = HashMap::new();
                    for user in users {
                        let id = user
                            .get("id")
                            .and_then(Value::as_u64)
                            .context("panel user is missing an id")?;
                        let text = user
                            .get("uuid")
                            .and_then(Value::as_str)
                            .context("panel user is missing a UUID")?;
                        let uuid: Uuid = text.parse().context("invalid panel user UUID")?;
                        let mut canonical = [0; 36];
                        if text != uuid.hyphenated().encode_lower(&mut canonical) {
                            // Classic Shadowsocks subscriptions use the original UUID string as a password.
                            password_overrides.insert(uuid, text.to_owned());
                        }
                        specs.push(UserSpec {
                            uid: id,
                            uuid,
                            flow: None,
                            speed_limit: speed_limit(user.get("speed_limit"))?,
                            device_limit: user
                                .get("device_limit")
                                .and_then(Value::as_u64)
                                .unwrap_or(0)
                                .try_into()
                                .context("invalid panel device limit")?,
                        });
                    }
                    Ok(Update::Changed {
                        value: UserList {
                            specs,
                            password_overrides,
                        },
                        etag,
                    })
                }
            }
        })
    }

    fn traffic<'a>(
        &'a self,
        id: u64,
        data: &'a BTreeMap<u64, [u64; 2]>,
    ) -> PanelFuture<'a, (), TrafficError> {
        Box::pin(async move { self.post(id, TRAFFIC, data).await })
    }

    fn online<'a>(&'a self, id: u64, data: &'a BTreeMap<u64, Vec<IpAddr>>) -> PanelFuture<'a, ()> {
        Box::pin(async move {
            // Classic panels use `ip + "_" + <node_type><node_id>` so one panel
            // row can tell nodes apart.
            let suffix = format!("{}{id}", self.node_type);
            let data: BTreeMap<_, Vec<_>> = data
                .iter()
                .filter(|(_, ips)| !ips.is_empty())
                .map(|(uid, ips)| {
                    (
                        uid,
                        ips.iter()
                            .map(|ip| {
                                if ip.to_string().contains('_') {
                                    ip.to_string()
                                } else {
                                    format!("{ip}_{suffix}")
                                }
                            })
                            .collect(),
                    )
                })
                .collect();
            if data.is_empty() {
                return Ok(());
            }
            self.post(id, ONLINE, &data)
                .await
                .map_err(|error| match error {
                    TrafficError::NotApplied(error) | TrafficError::Unconfirmed(error) => error,
                })
        })
    }
}

async fn read_body(mut response: Response) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        ensure!(
            data.len() + chunk.len() <= MAX_BODY,
            "panel response too large"
        );
        data.extend(chunk);
    }
    Ok(data)
}

fn unwrap_data(value: Value) -> Value {
    match value {
        Value::Object(mut object) => match object.remove("data") {
            Some(Value::Object(data)) => Value::Object(data),
            _ => Value::Object(object),
        },
        other => other,
    }
}

fn panel_failure(value: &Value) -> Option<String> {
    if value.get("status").and_then(Value::as_str) != Some("fail") {
        return None;
    }
    Some(
        value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("panel returned status fail")
            .to_owned(),
    )
}

fn speed_limit(value: Option<&Value>) -> Result<u32> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(0);
    };
    let number = value
        .as_f64()
        .filter(|number| number.is_finite() && *number >= 0.0)
        .context("invalid panel speed limit")?;
    ensure!(number < u32::MAX as f64, "panel speed limit is too large");
    Ok(number.round() as u32)
}

fn get<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .find_map(|key| value.get(*key).filter(|value| !value.is_null()))
}

fn text(value: &Value, keys: &[&str]) -> Option<String> {
    get(value, keys)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|text| !text.is_empty())
}

fn number(value: &Value, keys: &[&str]) -> Option<f64> {
    get(value, keys).and_then(|value| {
        value
            .as_f64()
            .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
    })
}

fn boolean(value: &Value, keys: &[&str]) -> Option<bool> {
    get(value, keys).and_then(|value| {
        value
            .as_bool()
            .or_else(|| value.as_u64().map(|number| number != 0))
            .or_else(|| {
                value
                    .as_str()
                    .map(|text| matches!(text, "1" | "true" | "yes" | "on"))
            })
    })
}

/// Which security the classic node uses: 0 none, 1 TLS, 2 REALITY.
fn tls_mode(value: &Value) -> u8 {
    let raw = get(value, &["tls"]);
    let by_number = raw.and_then(|value| {
        value
            .as_u64()
            .map(|number| number.min(2) as u8)
            .or_else(|| value.as_bool().map(u8::from))
    });
    if let Some(mode) = by_number {
        return mode;
    }
    if let Some(mode) = raw.and_then(Value::as_str) {
        return match mode.to_ascii_lowercase().as_str() {
            "reality" => 2,
            "tls" | "1" | "true" => 1,
            _ => 0,
        };
    }
    match text(value, &["security"]).map(|mode| mode.to_ascii_lowercase()) {
        Some(mode) if mode == "reality" => 2,
        Some(mode) if mode == "tls" => 1,
        _ => 0,
    }
}

/// V2Board reports a list of servers instead of a single listen address; use
/// the first one when present.
fn listen_ip(value: &Value) -> Option<String> {
    if let Some(ip) = text(value, &["listen_ip", "listenIp"]) {
        return Some(ip);
    }
    let servers = get(value, &["server", "servers"])?.as_array()?;
    servers
        .first()
        .and_then(Value::as_str)
        .map(|text| text.split(':').next().unwrap_or(text).to_owned())
}

fn header_host(settings: &Value) -> Option<String> {
    let headers = settings.get("headers")?;
    text(headers, &["Host", "host"])
}

/// Normalize a classic per-protocol node config into the managed-node shape
/// consumed by [`crate::v2node::decode_node`].
fn normalize(
    value: Value,
    node_type: &str,
    identity: Option<&PemIdentity>,
    pull: Duration,
    push: Duration,
) -> Result<Node> {
    let settings = get(&value, &["tls_settings", "tlsSettings"])
        .cloned()
        .unwrap_or(Value::Null);
    let network_settings = get(
        &value,
        &[
            "network_settings",
            "networkSettings",
            "transport_settings",
            "transportSettings",
        ],
    )
    .cloned()
    .unwrap_or(Value::Null);

    if node_type == "hysteria2" && number(&value, &["version"]) == Some(1.0) {
        bail!("Hysteria v1 is unsupported; create a Hysteria2 node instead");
    }

    let network = text(&value, &["network", "transport"])
        .unwrap_or_else(|| {
            if matches!(node_type, "hysteria2" | "tuic") {
                "udp".into()
            } else {
                "tcp".into()
            }
        })
        .to_ascii_lowercase();
    let path = text(&value, &["path"]).or_else(|| text(&network_settings, &["path"]));
    let host = text(&value, &["host"])
        .or_else(|| text(&network_settings, &["host"]))
        .or_else(|| header_host(&network_settings));

    let mut network_out = match network_settings.as_object() {
        Some(object) => object.clone(),
        None => Map::new(),
    };
    if let Some(path) = &path {
        network_out.insert("path".into(), Value::String(path.clone()));
    }
    if let Some(host) = &host {
        network_out.insert("host".into(), Value::String(host.clone()));
    }
    if network == "kcp" || network == "mkcp" {
        if !network_out.contains_key("mode") {
            // Classic Xray mKCP has no modern/legacy switch; panels expect the
            // legacy handshake.
            network_out.insert("mode".into(), Value::String("legacy".into()));
        }
    }
    if network == "xhttp" {
        for (target, source) in [
            ("mode", "mode"),
            ("http_version", "httpVersion"),
            ("http_version", "http_version"),
        ] {
            if let Some(value) = text(&network_settings, &[source])
                && !network_out.contains_key(target)
            {
                network_out.insert(target.into(), Value::String(value));
            }
        }
    }

    let server_name = text(&settings, &["server_name", "serverName"])
        .or_else(|| {
            settings
                .get("server_names")
                .and_then(Value::as_array)
                .and_then(|names| names.first())
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| text(&value, &["server_name", "serverName"]))
        .or_else(|| host.clone());

    let mut mode = tls_mode(&value);
    if mode == 0 && matches!(node_type, "trojan" | "anytls" | "hysteria2" | "tuic") {
        mode = 1;
    }
    // Shadowsocks and Mieru use their own encryption layer.
    if matches!(node_type, "shadowsocks" | "mieru") {
        mode = 0;
    }

    let mut tls_out = Map::new();
    if let Some(name) = &server_name {
        tls_out.insert("server_name".into(), Value::String(name.clone()));
    }
    match mode {
        2 => {
            let private_key = text(&settings, &["private_key", "privateKey"])
                .or_else(|| text(&value, &["private_key", "privateKey"]))
                .context(
                    "panel did not send a REALITY private key; generate one in the panel node settings",
                )?;
            let dest = text(&settings, &["dest", "target"])
                .or_else(|| text(&value, &["dest"]))
                .unwrap_or_else(|| server_name.clone().unwrap_or_default());
            ensure!(!dest.is_empty(), "panel did not send a REALITY target");
            let port = number(&settings, &["server_port", "serverPort"])
                .or_else(|| number(&value, &["server_port", "serverPort"]))
                .unwrap_or(443.0) as u64;
            let short_ids: Vec<String> = match settings.get("short_ids") {
                Some(Value::Array(ids)) => serde_json::from_value(Value::Array(ids.clone()))
                    .context("invalid panel REALITY short_ids")?,
                _ => text(&settings, &["short_id"])
                    .or_else(|| text(&value, &["short_id"]))
                    .into_iter()
                    .collect(),
            };
            tls_out.insert("target".into(), Value::String(dest));
            tls_out.insert("server_port".into(), json!(port));
            tls_out.insert("private_key".into(), Value::String(private_key));
            tls_out.insert("short_ids".into(), json!(short_ids));
            tls_out.insert(
                "server_names".into(),
                json!(server_name.iter().cloned().collect::<Vec<_>>()),
            );
        }
        1 => match identity {
            Some(identity) => {
                tls_out.insert("tls_cert".into(), Value::String(identity.certificate.clone()));
                tls_out.insert("tls_key".into(), Value::String(identity.private_key.clone()));
            }
            None => {
                let names: Vec<String> = server_name.iter().cloned().collect();
                tls_out.insert("cert_mode".into(), Value::String("self".into()));
                tls_out.insert("server_names".into(), json!(names));
            }
        },
        _ => {}
    }

    let cipher = text(&value, &["cipher", "method"]);
    let server_key = text(&value, &["server_key", "serverKey"]).or_else(|| {
        if node_type == "shadowsocks"
            && cipher
                .as_deref()
                .is_some_and(|cipher| cipher.starts_with("2022-"))
        {
            text(&value, &["password"])
        } else {
            None
        }
    });

    let pull_interval = number(
        get(&value, &["base_config", "baseConfig"]).unwrap_or(&Value::Null),
        &["pull_interval", "pullInterval"],
    )
    .map(|seconds| seconds.max(10.0) as u64)
    .unwrap_or_else(|| pull.as_secs());
    let push_interval = number(
        get(&value, &["base_config", "baseConfig"]).unwrap_or(&Value::Null),
        &["push_interval", "pushInterval"],
    )
    .map(|seconds| seconds.max(10.0) as u64)
    .unwrap_or_else(|| push.as_secs());

    let obfs = text(&value, &["obfs", "obfs_type", "obfsType"])
        .map(|value| value.to_ascii_lowercase())
        .filter(|value| !matches!(value.as_str(), "" | "none"));
    if node_type == "shadowsocks"
        && text(&value, &["protocol"]).is_some_and(|panel| panel == "shadowsocksr")
    {
        bail!("ShadowsocksR nodes are unsupported");
    }
    let server_port = number(&value, &["server_port", "serverPort"])
        .filter(|port| *port > 0.0 && *port < u16::MAX as f64)
        .context("panel did not send a valid server_port")? as u64;

    // Classic panels that expose routing send the same Xray `routes` array as
    // the V2Node API. Pass it through so the `dns` action is not lost.
    let routes = get(&value, &["routes"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let normalized = json!({
        "protocol": node_type,
        "cipher": cipher,
        "server_key": server_key,
        "server_port": server_port,
        "listen_ip": listen_ip(&value),
        "network": network,
        "network_settings": Value::Object(network_out),
        "tls": mode,
        "tls_settings": Value::Object(tls_out),
        "flow": text(&value, &["flow"]),
        "up_mbps": number(&value, &["up_mbps", "upMbps"]),
        "down_mbps": number(&value, &["down_mbps", "downMbps"]),
        "ignore_client_bandwidth": boolean(&value, &["ignore_client_bandwidth", "ignoreClientBandwidth"]),
        "obfs": obfs,
        "obfs_password": text(&value, &["obfs-password", "obfs_password", "obfsPassword"]).or_else(|| {
            // Some older Hysteria2 panels keep the password in `obfs` and the
            // type in a separate field.
            (node_type == "hysteria2").then(|| text(&value, &["obfs"])).flatten()
        }),
        "congestion_control": text(
            &value,
            &["congestion_control", "congestion-controller", "congestionControl"],
        )
        .map(|value| value.to_ascii_lowercase()),
        "zero_rtt_handshake": boolean(&value, &["zero_rtt_handshake", "zeroRttHandshake"]).unwrap_or(false),
        "padding_scheme": get(&value, &["padding_scheme", "paddingScheme"]).cloned().unwrap_or(Value::Null),
        "user_hint_is_mandatory": boolean(&value, &["user_hint_is_mandatory"]),
        "mtu": number(&value, &["mtu"]).map(|mtu| mtu as u64),
        "traffic_pattern": text(&value, &["traffic_pattern", "trafficPattern"]),
        "encryption": text(&value, &["encryption"]),
        "encryption_settings": get(&value, &["encryption_settings", "encryptionSettings"]).cloned(),
        "oxrift_tuic": Value::Null,
        "oxrift_multiplex": Value::Null,
        "base_config": {
            "pull_interval": pull_interval,
            "push_interval": push_interval,
            "node_report_min_traffic": 0,
        },
        "routes": routes,
    });
    let node = super::v2node::decode_node(normalized)?;
    if node_type == "shadowsocks"
        && text(&value, &["obfs"]).is_some_and(|obfs| {
            matches!(obfs.to_ascii_lowercase().as_str(), "http" | "tls")
        })
    {
        log::warn!("panel enables Shadowsocks simple-obfs, which this build does not support");
    }
    Ok(node)
}

// Keep the compile-time contract explicit: a normalized node must decode into
// the shared managed-node type.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeSecurity, TlsIdentity};

    fn vless_reality() -> Value {
        json!({
            "server_port": 443,
            "network": "tcp",
            "tls": 2,
            "flow": "xtls-rprx-vision",
            "tls_settings": {
                "server_name": "www.example.com",
                "public_key": "PUBKEY",
                "private_key": "PRIVKEY",
                "short_id": "0123456789abcdef",
                "server_port": "443",
                "dest": "www.example.com"
            },
            "base_config": {"push_interval": 45, "pull_interval": 30}
        })
    }

    #[test]
    fn vless_reality_is_mapped() {
        let node = normalize(
            vless_reality(),
            "vless",
            None,
            DEFAULT_PULL,
            DEFAULT_PUSH,
        )
        .unwrap();
        assert_eq!(node.listen.port(), 443);
        assert!(matches!(
            node.security,
            NodeSecurity::Reality { .. }
        ));
        assert!(matches!(
            node.protocol,
            crate::NodeProtocol::Vless {
                flow: Some(proxy_config::VlessFlow::Vision),
                ..
            }
        ));
        assert_eq!(node.pull_interval, Duration::from_secs(30));
        assert_eq!(node.push_interval, Duration::from_secs(45));
    }

    #[test]
    fn websocket_tls_uses_self_signed_certificate() {
        let node = normalize(
            json!({
                "server_port": 8443,
                "network": "ws",
                "tls": 1,
                "tls_settings": {"server_name": "cdn.example.com"},
                "network_settings": {"path": "/tunnel", "headers": {"Host": "cdn.example.com"}},
            }),
            "vless",
            None,
            DEFAULT_PULL,
            DEFAULT_PUSH,
        )
        .unwrap();
        match node.security {
            NodeSecurity::Tls(TlsIdentity::SelfSigned { server_names }) => {
                assert_eq!(server_names, vec!["cdn.example.com".to_string()]);
            }
            _ => panic!("expected self-signed TLS"),
        }
        assert!(matches!(
            node.transport,
            proxy_config::Transport::Ws { ref path, .. } if path == "/tunnel"
        ));
    }

    #[test]
    fn local_certificate_is_injected() {
        let identity = PemIdentity {
            certificate: "CERT".into(),
            private_key: "KEY".into(),
        };
        let node = normalize(
            json!({
                "server_port": 443,
                "network": "tcp",
                "tls": 1,
                "tls_settings": {"server_name": "node.example.com"},
            }),
            "vless",
            Some(&identity),
            DEFAULT_PULL,
            DEFAULT_PUSH,
        )
        .unwrap();
        match node.security {
            NodeSecurity::Tls(TlsIdentity::Pem(pem)) => {
                assert_eq!(pem.certificate, "CERT");
                assert_eq!(pem.private_key, "KEY");
            }
            _ => panic!("expected PEM TLS"),
        }
    }

    #[test]
    fn trojan_defaults_to_tls() {
        let node = normalize(
            json!({
                "host": "trojan.example.com",
                "network": "ws",
                "networkSettings": {"path": "/tr"},
                "server_port": 443,
                "server_name": "trojan.example.com",
            }),
            "trojan",
            None,
            DEFAULT_PULL,
            DEFAULT_PUSH,
        )
        .unwrap();
        assert!(matches!(node.security, NodeSecurity::Tls(_)));
        assert!(matches!(node.protocol, crate::NodeProtocol::Trojan));
    }

    #[test]
    fn hysteria2_bandwidth_and_obfs() {
        let node = normalize(
            json!({
                "version": 2,
                "host": "hy.example.com",
                "server_port": 8443,
                "up_mbps": 100,
                "down_mbps": 200,
                "obfs": "Salamander",
                "obfs-password": "pw",
            }),
            "hysteria2",
            None,
            DEFAULT_PULL,
            DEFAULT_PUSH,
        )
        .unwrap();
        match node.protocol {
            crate::NodeProtocol::Hysteria2 { send, receive, obfs, .. } => {
                assert_eq!(send, 100 * 125_000);
                assert_eq!(receive, 200 * 125_000);
                assert_eq!(obfs.as_deref(), Some("pw"));
            }
            _ => panic!("expected Hysteria2"),
        }
        assert!(matches!(node.security, NodeSecurity::Tls(_)));
    }

    #[test]
    fn shadowsocks_2022_server_key() {
        let node = normalize(
            json!({
                "server_port": 8388,
                "cipher": "2022-blake3-aes-256-gcm",
                "server_key": "SERVERKEY",
            }),
            "shadowsocks",
            None,
            DEFAULT_PULL,
            DEFAULT_PUSH,
        )
        .unwrap();
        assert!(matches!(
            node.protocol,
            crate::NodeProtocol::Shadowsocks2022 { ref cipher, .. }
                if cipher == "2022-blake3-aes-256-gcm"
        ));
    }

    #[test]
    fn soft_panel_failure_is_detected() {
        let error = panel_failure(&json!({"status": "fail", "message": "token is error"}));
        assert_eq!(error.as_deref(), Some("token is error"));
        assert!(panel_failure(&json!({"server_port": 443})).is_none());
    }

    #[test]
    fn data_wrapper_is_unwrapped() {
        let value = unwrap_data(json!({"data": {"server_port": 443}}));
        assert_eq!(value["server_port"], 443);
        let value = unwrap_data(json!({"server_port": 443, "data": true}));
        assert_eq!(value["server_port"], 443);
    }

    #[test]
    fn speed_limit_rejects_invalid_values() {
        assert_eq!(speed_limit(Some(&json!(100))).unwrap(), 100);
        assert_eq!(speed_limit(Some(&json!(0.6))).unwrap(), 1);
        assert!(speed_limit(Some(&json!(-1))).is_err());
        assert!(speed_limit(None).unwrap() == 0);
    }

    /// The classic UniProxy payload carries the same Xray `routes` array as
    /// the V2Node API. This is the `--panel-type=v2board-uniproxy` path.
    #[test]
    fn uniproxy_dns_route_becomes_a_panel_dns_rule() {
        let node = normalize(
            json!({
                "server_port": 443,
                "network": "tcp",
                "tls": 0,
                "base_config": {"push_interval": 60, "pull_interval": 60},
                "routes": [
                    {
                        "id": 1,
                        "match": ["domain:netflix.com", "geosite:netflix"],
                        "action": "dns",
                        "action_value": "1.1.1.1, 8.8.8.8"
                    },
                    {"id": 2, "match": ["domain:ads.example.org"], "action": "block"},
                    {
                        "id": 3,
                        "match": "plain.example.org",
                        "action": "dns",
                        "action_value": "tcp://9.9.9.9"
                    },
                    {"id": 4, "match": {"bad": true}, "action": "dns", "action_value": "8.8.4.4"}
                ]
            }),
            "vless",
            None,
            DEFAULT_PULL,
            DEFAULT_PUSH,
        )
        .expect("classic node");
        let dns = node
            .routing
            .expect("routing policy")
            .dns
            .expect("dns config");
        // geosite needs geodata (none for classic panels) and the malformed
        // object match is skipped, leaving the two domain rules.
        assert_eq!(dns.rules.len(), 2);
        assert_eq!(dns.rules[0].domain_suffixes, vec!["netflix.com"]);
        assert_eq!(dns.rules[0].nameserver.names().len(), 2);
        assert_eq!(dns.rules[1].domain_suffixes, vec!["plain.example.org"]);
        let addresses: Vec<&str> = dns
            .nameserver
            .values()
            .filter_map(|nameserver| match nameserver {
                proxy_config::DnsNameserver::Address(address) => Some(address.as_str()),
                proxy_config::DnsNameserver::WithOutbound(_) => None,
            })
            .collect();
        for expected in ["udp://1.1.1.1:53", "udp://8.8.8.8:53", "tcp://9.9.9.9"] {
            assert!(
                addresses.contains(&expected),
                "missing {expected}: {addresses:?}"
            );
        }
        assert!(!addresses.iter().any(|address| address.contains("8.8.4.4")));
    }

}
