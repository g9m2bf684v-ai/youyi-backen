//! Remembers the last panel body per node and endpoint.
//!
//! Some panels (or the CDN in front of them) do not answer `If-None-Match`
//! with 304, so without this cache every pull would look like a configuration
//! change and rebuild the routing/DNS policy — including a fresh DNS cache.
//! Comparing the raw body keeps the sync a no-op when nothing changed.

use std::{collections::HashMap, sync::Mutex};

#[derive(Default)]
pub(crate) struct BodyCache(Mutex<HashMap<(u64, String), Vec<u8>>>);

impl BodyCache {
    /// Returns `true` when `body` is identical to the last accepted body for
    /// this node and endpoint, and records it otherwise.
    pub(crate) fn unchanged(&self, id: u64, path: &str, body: &[u8]) -> bool {
        let key = (id, path.to_owned());
        let mut cache = self.0.lock().expect("panel body cache lock");
        if cache.get(&key).is_some_and(|cached| cached == body) {
            return true;
        }
        cache.insert(key, body.to_vec());
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_bodies_are_reported_unchanged() {
        let cache = BodyCache::default();
        assert!(!cache.unchanged(1, "/config", b"{\"a\":1}"));
        assert!(cache.unchanged(1, "/config", b"{\"a\":1}"));
        assert!(!cache.unchanged(1, "/config", b"{\"a\":2}"));
        // Different endpoints and nodes are tracked separately.
        assert!(!cache.unchanged(1, "/users", b"{\"a\":2}"));
        assert!(!cache.unchanged(2, "/config", b"{\"a\":2}"));
    }
}
