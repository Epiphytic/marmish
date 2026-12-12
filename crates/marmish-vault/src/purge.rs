use crate::{Error, KeyRef, Purpose};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(target_os = "linux")]
use crate::linux::PurgeProvider;
#[cfg(target_os = "macos")]
use crate::macos::PurgeProvider;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PurgePurpose {
    Nostr,
    Sqlcipher,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum PurgeRequest {
    Preflight {
        nostr: String,
        sqlcipher: String,
    },
    Delete {
        nostr: String,
        sqlcipher: String,
        proof: PurgeProof,
        purpose: PurgePurpose,
        allow_absent: bool,
        check_only: bool,
    },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PurgeProof {
    provider: String,
    references: String,
    nostr: ItemProof,
    sqlcipher: ItemProof,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemProof {
    pub(super) fingerprint: String,
    pub(super) collection: Option<CollectionProof>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CollectionProof {
    pub(super) path: String,
    pub(super) created: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum PurgeResponse {
    Preflight {
        version: u8,
        proof: PurgeProof,
    },
    Deleted {
        version: u8,
        recovered_absence: bool,
    },
    Present {
        version: u8,
    },
    Failure {
        version: u8,
        error: String,
    },
}

pub(super) enum Failure {
    Vault(Error),
    ProviderChanged,
    ItemChanged,
    DeleteUnconfirmed,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Vault(error)
    }
}

impl Failure {
    pub(super) fn category(&self) -> &'static str {
        match self {
            Self::Vault(error) => error.category(),
            Self::ProviderChanged => "provider_changed",
            Self::ItemChanged => "item_changed",
            Self::DeleteUnconfirmed => "delete_unconfirmed",
        }
    }
}

pub(super) fn fingerprint(domain: &[u8], parts: &[&[u8]]) -> String {
    let mut hash = Sha256::new();
    hash.update(domain);
    for part in parts {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    format!("{:x}", hash.finalize())
}

fn valid_fingerprint(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn pair(nostr: &str, sqlcipher: &str) -> Result<([KeyRef; 2], String), Error> {
    let refs = [
        KeyRef::new(2, Purpose::Nostr, nostr)?,
        KeyRef::new(2, Purpose::Sqlcipher, sqlcipher)?,
    ];
    let binding = fingerprint(
        b"marmish-purge-pair-v1",
        &[nostr.as_bytes(), sqlcipher.as_bytes()],
    );
    Ok((refs, binding))
}

pub(super) fn execute(request: PurgeRequest) -> Result<PurgeResponse, Failure> {
    match request {
        PurgeRequest::Preflight { nostr, sqlcipher } => {
            let ([nostr, sqlcipher], references) = pair(&nostr, &sqlcipher)?;
            let provider = PurgeProvider::open()?;
            let binding = provider.binding()?;
            let (nostr, _) = provider.lookup(&nostr)?.ok_or(Error::Missing)?;
            let (sqlcipher, _) = provider.lookup(&sqlcipher)?.ok_or(Error::Missing)?;
            provider.verify_current(&binding)?;
            Ok(PurgeResponse::Preflight {
                version: 1,
                proof: PurgeProof {
                    provider: binding,
                    references,
                    nostr,
                    sqlcipher,
                },
            })
        }
        PurgeRequest::Delete {
            nostr,
            sqlcipher,
            proof,
            purpose,
            allow_absent,
            check_only,
        } => {
            let ([nostr, sqlcipher], references) = pair(&nostr, &sqlcipher)?;
            if (check_only && allow_absent)
                || proof.references != references
                || !valid_fingerprint(&proof.provider)
                || !valid_fingerprint(&proof.nostr.fingerprint)
                || !valid_fingerprint(&proof.sqlcipher.fingerprint)
            {
                return Err(Error::Malformed.into());
            }
            let (reference, expected) = match purpose {
                PurgePurpose::Nostr => (nostr, &proof.nostr),
                PurgePurpose::Sqlcipher => (sqlcipher.clone(), &proof.sqlcipher),
            };
            let provider = PurgeProvider::open()?;
            provider.verify_current(&proof.provider)?;
            provider.verify_scope(&proof.nostr)?;
            provider.verify_scope(&proof.sqlcipher)?;
            let recovered_absence = match provider.lookup(&reference)? {
                None if allow_absent => {
                    if matches!(purpose, PurgePurpose::Nostr) {
                        // A still-present exact item distinguishes the original
                        // provider from an empty collection at the same path.
                        let (remaining, _) = provider.lookup(&sqlcipher)?.ok_or(Error::Missing)?;
                        if remaining.fingerprint != proof.sqlcipher.fingerprint {
                            return Err(Failure::ItemChanged);
                        }
                    }
                    true
                }
                None => return Err(Error::Missing.into()),
                Some((observed, item)) => {
                    if observed.fingerprint != expected.fingerprint {
                        return Err(Failure::ItemChanged);
                    }
                    provider.verify_current(&proof.provider)?;
                    if check_only {
                        return Ok(PurgeResponse::Present { version: 1 });
                    }
                    if provider.delete(item).is_err() {
                        return Err(Failure::DeleteUnconfirmed);
                    }
                    false
                }
            };
            // A contradictory provider reply after Delete means an uncertain delete.
            let verified = (|| {
                provider.verify_current(&proof.provider)?;
                provider.verify_scope(&proof.nostr)?;
                provider.verify_scope(&proof.sqlcipher)?;
                if provider.lookup(&reference)?.is_some() {
                    return Err(Failure::ItemChanged);
                }
                provider.verify_current(&proof.provider)
            })();
            if recovered_absence {
                verified?;
            } else if verified.is_err() {
                return Err(Failure::DeleteUnconfirmed);
            }
            Ok(PurgeResponse::Deleted {
                version: 1,
                recovered_absence,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_request_and_reference_pair() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let (_, ab) = pair(&a, &b).unwrap();
        assert_ne!(ab, pair(&b, &a).unwrap().1);
        assert!(pair(&a, &b.to_ascii_uppercase()).is_err());
        let request = format!(r#"{{"action":"preflight","nostr":"{a}","sqlcipher":"{b}"}}"#);
        assert!(serde_json::from_str::<PurgeRequest>(&request).is_ok());
        for malformed in [
            request.replace("preflight", "destroy_all"),
            request.replace("\"sqlcipher\"", "\"secret\""),
            request.replacen('}', ",\"unexpected\":true}", 1),
        ] {
            assert!(serde_json::from_str::<PurgeRequest>(&malformed).is_err());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires an isolated, unlocked Secret Service fixture"]
    fn secret_service_purge_preserves_unrelated_items() {
        use crate::{Label, Namespace, Secret, Vault};
        use std::path::Path;

        // Require the explicit test-only HOME and bus socket layout of LinuxProvider.
        let home = std::env::var("HOME").unwrap();
        let home = Path::new(&home);
        let base = home.parent().unwrap();
        assert_eq!(home.file_name().unwrap(), "home");
        assert_eq!(
            std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap(),
            format!(
                "unix:path={}",
                base.join("active-bus/session-bus").display()
            )
        );
        assert_eq!(
            std::env::var("XDG_DATA_HOME").unwrap(),
            base.join("data").to_string_lossy()
        );
        let vault = Vault::open_namespaced(Namespace::MarmishV2).unwrap();
        let nostr = "1".repeat(64);
        let sqlcipher = "2".repeat(64);
        let a = KeyRef::new(2, Purpose::Nostr, &nostr).unwrap();
        let b = KeyRef::new(2, Purpose::Sqlcipher, &sqlcipher).unwrap();
        let sibling = KeyRef::new(2, Purpose::Nostr, &"3".repeat(64)).unwrap();
        let label = Label::new("Marmish disposable purge test").unwrap();
        let secret = Secret::from_bytes([42; 32]);
        let preflight = || PurgeRequest::Preflight {
            nostr: nostr.clone(),
            sqlcipher: sqlcipher.clone(),
        };
        vault.create(&a, &label, &secret).unwrap();
        assert!(matches!(
            execute(preflight()),
            Err(Failure::Vault(Error::Missing))
        ));
        vault.create(&b, &label, &secret).unwrap();
        vault.create(&sibling, &label, &secret).unwrap();
        let PurgeResponse::Preflight { version: 1, proof } =
            execute(preflight()).unwrap_or_else(|error| panic!("{}", error.category()))
        else {
            panic!("invalid preflight response");
        };
        let delete = |purpose, allow_absent, check_only| PurgeRequest::Delete {
            nostr: nostr.clone(),
            sqlcipher: sqlcipher.clone(),
            proof: proof.clone(),
            purpose,
            allow_absent,
            check_only,
        };
        assert!(matches!(
            execute(delete(PurgePurpose::Nostr, false, false))
                .unwrap_or_else(|error| panic!("{}", error.category())),
            PurgeResponse::Deleted {
                version: 1,
                recovered_absence: false
            }
        ));
        assert!(matches!(
            execute(delete(PurgePurpose::Nostr, false, false)),
            Err(Failure::Vault(Error::Missing))
        ));
        drop(vault);
        if std::env::var_os("MARMISH_TEST_PURGE_RESTART").is_some() {
            use std::time::{Duration, Instant};

            std::fs::write(base.join("purge-restart-ready"), []).unwrap();
            let deadline = Instant::now() + Duration::from_secs(20);
            while !base.join("purge-restart-done").is_file() {
                assert!(Instant::now() < deadline, "provider did not restart");
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        let vault = Vault::open_namespaced(Namespace::MarmishV2).unwrap();
        assert_eq!(vault.load(&b).unwrap().as_bytes(), secret.as_bytes());
        let mut wrong_collection = delete(PurgePurpose::Nostr, true, false);
        if let PurgeRequest::Delete { proof, .. } = &mut wrong_collection {
            proof.nostr.collection.as_mut().unwrap().path =
                "/org/freedesktop/secrets/collection/unrelated".into();
        }
        assert!(matches!(
            execute(wrong_collection),
            Err(Failure::ProviderChanged)
        ));
        assert!(matches!(
            execute(delete(PurgePurpose::Nostr, true, false))
                .unwrap_or_else(|error| panic!("{}", error.category())),
            PurgeResponse::Deleted {
                version: 1,
                recovered_absence: true
            }
        ));
        assert_eq!(vault.load(&b).unwrap().as_bytes(), secret.as_bytes());
        assert!(matches!(
            execute(delete(PurgePurpose::Sqlcipher, false, false))
                .unwrap_or_else(|error| panic!("{}", error.category())),
            PurgeResponse::Deleted {
                version: 1,
                recovered_absence: false
            }
        ));
        assert!(matches!(vault.load(&a), Err(Error::Missing)));
        assert!(matches!(vault.load(&b), Err(Error::Missing)));
        assert_eq!(vault.load(&sibling).unwrap().as_bytes(), secret.as_bytes());
        for _ in 0..2 {
            assert!(matches!(
                execute(delete(PurgePurpose::Sqlcipher, false, true)),
                Err(Failure::Vault(Error::Missing))
            ));
        }
        assert!(matches!(
            execute(delete(PurgePurpose::Nostr, true, false)),
            Err(Failure::Vault(Error::Missing))
        ));
    }
}
