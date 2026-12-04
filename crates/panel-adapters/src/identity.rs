use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::Mutex,
};

use anyhow::{Context, Result, ensure};

use crate::PemIdentity;

/// Local PEM files plus the fingerprint of the pair that was last published
/// to a managed listener. When the fingerprint changes the adapters force a
/// full panel fetch so the runtime can swap the TLS identity in place, without
/// touching established connections.
pub(crate) struct LocalIdentity {
    certificate: PathBuf,
    private_key: PathBuf,
    committed: Mutex<Option<u64>>,
}

pub(crate) struct IdentitySnapshot {
    pub(crate) pem: PemIdentity,
    pub(crate) hash: u64,
    pub(crate) changed: bool,
}

impl LocalIdentity {
    pub(crate) fn new(certificate: PathBuf, private_key: PathBuf) -> Self {
        Self {
            certificate,
            private_key,
            committed: Mutex::new(None),
        }
    }

    pub(crate) async fn snapshot(&self) -> Result<IdentitySnapshot> {
        let certificate = tokio::fs::read_to_string(&self.certificate)
            .await
            .with_context(|| format!("read {}", self.certificate.display()))?;
        let private_key = tokio::fs::read_to_string(&self.private_key)
            .await
            .with_context(|| format!("read {}", self.private_key.display()))?;
        ensure!(
            !certificate.trim().is_empty() && !private_key.trim().is_empty(),
            "local certificate files are empty"
        );
        let mut hasher = DefaultHasher::new();
        certificate.hash(&mut hasher);
        private_key.hash(&mut hasher);
        let hash = hasher.finish();
        let changed = *self
            .committed
            .lock()
            .expect("identity lock poisoned")
            != Some(hash);
        Ok(IdentitySnapshot {
            pem: PemIdentity {
                certificate,
                private_key,
            },
            hash,
            changed,
        })
    }

    pub(crate) fn commit(&self, hash: u64) {
        *self.committed.lock().expect("identity lock poisoned") = Some(hash);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn pair() -> (PathBuf, PathBuf) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("youyi-identity-{nonce}"));
        std::fs::create_dir_all(&dir).unwrap();
        (dir.join("cert.pem"), dir.join("key.pem"))
    }

    #[tokio::test]
    async fn fingerprint_changes_only_after_the_pair_changes() {
        let (cert, key) = pair();
        std::fs::write(&cert, "CERT-1").unwrap();
        std::fs::write(&key, "KEY-1").unwrap();
        let identity = LocalIdentity::new(cert.clone(), key.clone());

        let first = identity.snapshot().await.unwrap();
        assert!(first.changed);
        identity.commit(first.hash);

        let again = identity.snapshot().await.unwrap();
        assert!(!again.changed);
        assert_eq!(again.pem.certificate, "CERT-1");

        std::fs::write(&cert, "CERT-2").unwrap();
        let renewed = identity.snapshot().await.unwrap();
        assert!(renewed.changed);
        assert_eq!(renewed.pem.certificate, "CERT-2");

        std::fs::remove_dir_all(cert.parent().unwrap()).ok();
    }
}
