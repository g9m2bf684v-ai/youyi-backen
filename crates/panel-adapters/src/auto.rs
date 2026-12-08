//! Automatic panel API selection.
//!
//! Panels in the V2Board family expose either the V2Node API
//! (`/api/v2/server/config`) or the classic per-protocol UniProxy API
//! (`/api/v1/server/UniProxy/*`). The installer writes `interface: auto` for
//! `--panel-type=v2board`, so one command works on both. The first successful
//! node-config request decides the API for that node id, matching the
//! behaviour of Elise's automatic mode.

use std::{
    collections::HashMap,
    net::IpAddr,
    path::PathBuf,
};

use anyhow::{Context, Result, anyhow};
use tokio::sync::Mutex;

use crate::{
    Node, Panel, PanelFuture, TrafficError, Update, UserList, V2Board, V2Node,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    V2Node,
    Classic,
}

pub struct AutoPanel {
    v2node: V2Node,
    classic: Option<V2Board>,
    modes: Mutex<HashMap<u64, Mode>>,
}

impl AutoPanel {
    pub fn new(
        url: &str,
        token: String,
        node_type: Option<String>,
        proxy: Option<reqwest::Proxy>,
        identity: Option<(PathBuf, PathBuf)>,
        pull_interval: Option<u64>,
        push_interval: Option<u64>,
    ) -> Result<Self> {
        let v2node = V2Node::new(url, token.clone(), proxy.clone(), identity.clone())
            .context("V2Node interface")?;
        let classic = match &node_type {
            Some(node_type) => Some(
                V2Board::new(
                    url,
                    token,
                    node_type,
                    proxy,
                    identity,
                    pull_interval,
                    push_interval,
                )
                .context("classic UniProxy interface")?,
            ),
            None => None,
        };
        Ok(Self {
            v2node,
            classic,
            modes: Mutex::new(HashMap::new()),
        })
    }

    pub fn origin(&self) -> String {
        self.v2node.origin()
    }

    async fn cached(&self, id: u64) -> Option<Mode> {
        self.modes.lock().await.get(&id).copied()
    }

    async fn remember(&self, id: u64, mode: Mode) {
        self.modes.lock().await.insert(id, mode);
    }

    async fn decide(&self, id: u64) -> Result<Mode> {
        if let Some(mode) = self.cached(id).await {
            return Ok(mode);
        }
        match self.v2node.probe(id).await {
            Ok(_) => {
                self.remember(id, Mode::V2Node).await;
                Ok(Mode::V2Node)
            }
            Err(v2node) => match &self.classic {
                Some(classic) => match classic.probe(id).await {
                    Ok(_) => {
                        self.remember(id, Mode::Classic).await;
                        Ok(Mode::Classic)
                    }
                    Err(classic) => Err(anyhow!(
                        "node {id}: v2node API failed: {v2node:#}; \
                         classic UniProxy API failed: {classic:#}"
                    )),
                },
                None => Err(anyhow!(
                    "node {id}: v2node API failed: {v2node:#}; \
                     no --node-type was configured for a classic fallback"
                )),
            },
        }
    }

    async fn node_with(&self, id: u64, etag: Option<&str>, mode: Mode) -> Result<Update<Node>> {
        match mode {
            Mode::V2Node => self.v2node.node(id, etag).await,
            Mode::Classic => self
                .classic
                .as_ref()
                .context("classic adapter is not configured")?
                .node(id, etag)
                .await,
        }
    }

    async fn users_with(
        &self,
        id: u64,
        etag: Option<&str>,
        mode: Mode,
    ) -> Result<Update<UserList>> {
        match mode {
            Mode::V2Node => self.v2node.users(id, etag).await,
            Mode::Classic => self
                .classic
                .as_ref()
                .context("classic adapter is not configured")?
                .users(id, etag)
                .await,
        }
    }

    async fn traffic_with(
        &self,
        id: u64,
        data: &std::collections::BTreeMap<u64, [u64; 2]>,
        mode: Mode,
    ) -> Result<(), TrafficError> {
        match mode {
            Mode::V2Node => self.v2node.traffic(id, data).await,
            Mode::Classic => self
                .classic
                .as_ref()
                .context("classic adapter is not configured")
                .map_err(TrafficError::NotApplied)?
                .traffic(id, data)
                .await,
        }
    }

    async fn online_with(
        &self,
        id: u64,
        data: &std::collections::BTreeMap<u64, Vec<IpAddr>>,
        mode: Mode,
    ) -> Result<()> {
        match mode {
            Mode::V2Node => self.v2node.online(id, data).await,
            Mode::Classic => self
                .classic
                .as_ref()
                .context("classic adapter is not configured")?
                .online(id, data)
                .await,
        }
    }
}

impl Panel for AutoPanel {
    fn node<'a>(&'a self, id: u64, etag: Option<&'a str>) -> PanelFuture<'a, Update<Node>> {
        Box::pin(async move {
            if let Some(mode) = self.cached(id).await {
                return self.node_with(id, etag, mode).await;
            }
            match self.v2node.node(id, etag).await {
                Ok(update) => {
                    self.remember(id, Mode::V2Node).await;
                    Ok(update)
                }
                Err(v2node) => match &self.classic {
                    Some(classic) => match classic.node(id, etag).await {
                        Ok(update) => {
                            self.remember(id, Mode::Classic).await;
                            Ok(update)
                        }
                        Err(classic) => Err(anyhow!(
                            "node {id}: v2node API failed: {v2node:#}; \
                             classic UniProxy API failed: {classic:#}"
                        )),
                    },
                    None => Err(anyhow!(
                        "node {id}: v2node API failed: {v2node:#}; \
                         no --node-type was configured for a classic fallback"
                    )),
                },
            }
        })
    }

    fn users<'a>(&'a self, id: u64, etag: Option<&'a str>) -> PanelFuture<'a, Update<UserList>> {
        Box::pin(async move {
            let mode = self.decide(id).await?;
            self.users_with(id, etag, mode).await
        })
    }

    fn traffic<'a>(
        &'a self,
        id: u64,
        data: &'a std::collections::BTreeMap<u64, [u64; 2]>,
    ) -> PanelFuture<'a, (), TrafficError> {
        Box::pin(async move {
            let mode = self.decide(id).await.map_err(TrafficError::NotApplied)?;
            self.traffic_with(id, data, mode).await
        })
    }

    fn online<'a>(
        &'a self,
        id: u64,
        data: &'a std::collections::BTreeMap<u64, Vec<IpAddr>>,
    ) -> PanelFuture<'a, ()> {
        Box::pin(async move {
            let mode = self.decide(id).await?;
            self.online_with(id, data, mode).await
        })
    }
}
