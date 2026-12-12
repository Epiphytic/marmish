//! Encrypted local credentials. All access requires the owner's profile lease.

use crate::{Error, Result, identity};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use oo7::{
    CONTENT_TYPE_ATTRIBUTE, ContentType, Key, Secret,
    file::{Error as KeyringError, UnlockedKeyring},
};
use std::{collections::HashMap, fs::File, io::ErrorKind, path::Path};
use zeroize::Zeroizing;

pub(crate) const FILE_NAME: &str = "keyring.oo7";
const FILE_LIMIT: u64 = 64 * 1024;
const PASSPHRASE_LIMIT: usize = 1024;

pub(crate) struct Binding<'a> {
    pub profile_id: &'a str,
    pub transaction: &'a str,
    pub nostr_ref: &'a str,
    pub sqlcipher_ref: &'a str,
}

impl Binding<'_> {
    fn attributes(&self, purpose: &str, reference: &str) -> HashMap<String, String> {
        [
            ("purpose", purpose),
            ("reference", reference),
            ("profile_id", self.profile_id),
            ("transaction", self.transaction),
            (CONTENT_TYPE_ATTRIBUTE, ContentType::Blob.as_str()),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
    }
}

pub(crate) struct Credentials {
    pub nostr: Zeroizing<[u8; 32]>,
    pub sqlcipher: Zeroizing<[u8; 32]>,
}

/// Reject unsafe paths before attempting an unlock or creating a keyring.
pub(crate) fn exists(profile_root: &Path) -> Result<bool> {
    identity::check_dir(profile_root)?;
    match identity::open_private(&profile_root.join(FILE_NAME), false) {
        Ok(file) if file.metadata()?.len() <= FILE_LIMIT => Ok(true),
        Ok(_) => Err(Error::Identity("embedded_keyring_too_large")),
        Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(Error::Io(error)) if error.raw_os_error() == Some(libc::ELOOP) => {
            Err(Error::Identity("embedded_unsafe_keyring"))
        }
        Err(Error::Identity("unsafe_profile_file")) => {
            Err(Error::Identity("embedded_unsafe_keyring"))
        }
        Err(error) => Err(error),
    }
}

/// Must run in a Tokio blocking worker with the profile lease held.
pub(crate) fn unlock(
    profile_root: &Path,
    binding: Binding<'_>,
    passphrase: Zeroizing<Vec<u8>>,
    create: Option<Credentials>,
) -> Result<Credentials> {
    match (exists(profile_root)?, create.is_some()) {
        (false, false) => return Err(Error::Identity("embedded_keyring_missing")),
        (true, true) => return Err(Error::Identity("embedded_keyring_exists")),
        _ => {}
    }
    let key = derive_key(binding.profile_id, &passphrase)?;
    drop(passphrase);
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|_| Error::Identity("embedded_unlock_worker"))?;
    runtime.block_on(unlock_with_key(profile_root, binding, &key, create))
}

fn derive_key(profile_id: &str, passphrase: &[u8]) -> Result<Zeroizing<[u8; 16]>> {
    if passphrase.is_empty() || passphrase.len() > PASSPHRASE_LIMIT {
        return Err(Error::Identity("embedded_invalid_passphrase"));
    }
    let mut salt = [0; 16];
    hex::decode_to_slice(profile_id, &mut salt).map_err(|_| Error::Identity("invalid_manifest"))?;
    // This is the KDF contract of the embedded storage format.
    let params = Params::new(64 * 1024, 3, 1, Some(16))
        .map_err(|_| Error::Identity("embedded_key_derivation_failed"))?;
    let block_count = params.block_count();
    let mut blocks = Zeroizing::new(Vec::new());
    blocks
        .try_reserve_exact(block_count)
        .map_err(|_| Error::Identity("embedded_key_derivation_failed"))?;
    blocks.resize(block_count, Block::default());
    let mut key = Zeroizing::new([0; 16]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(passphrase, &salt, &mut *key, blocks.as_mut_slice())
        .map_err(|_| Error::Identity("embedded_key_derivation_failed"))?;
    Ok(key)
}

async fn unlock_with_key(
    profile_root: &Path,
    binding: Binding<'_>,
    key: &[u8; 16],
    create: Option<Credentials>,
) -> Result<Credentials> {
    let path = profile_root.join(FILE_NAME);
    let nostr_attributes = binding.attributes("nostr", binding.nostr_ref);
    let sqlcipher_attributes = binding.attributes("sqlcipher", binding.sqlcipher_ref);
    if let Some(credentials) = &create {
        let ring = open_keyring(&path, key).await?;
        ring.create_items(vec![
            (
                "Marmish Nostr".into(),
                nostr_attributes.clone(),
                Secret::blob(credentials.nostr.as_slice()),
                false,
            ),
            (
                "Marmish SQLCipher".into(),
                sqlcipher_attributes.clone(),
                Secret::blob(credentials.sqlcipher.as_slice()),
                false,
            ),
        ])
        .await
        .map_err(|_| Error::Identity("embedded_write_failed"))?;
        // oo7 syncs the temporary file before rename. The reopened inventory
        // and parent directory sync below complete the persistence boundary.
    }

    if !exists(profile_root)? {
        return Err(Error::Identity("embedded_keyring_missing"));
    }
    let ring = open_keyring(&path, key).await?;
    let items = ring
        .all_items()
        .await
        .map_err(|_| Error::Identity("embedded_invalid_keyring"))?;
    if items.len() != 2 {
        return Err(Error::Identity("embedded_invalid_keyring"));
    }
    let mut nostr = None;
    let mut sqlcipher = None;
    for item in items {
        let item = item.map_err(|_| Error::Identity("embedded_invalid_keyring"))?;
        let target = if item.attributes() == &nostr_attributes {
            &mut nostr
        } else if item.attributes() == &sqlcipher_attributes {
            &mut sqlcipher
        } else {
            return Err(Error::Identity("embedded_invalid_keyring"));
        };
        let secret = item.secret();
        if target.is_some() || secret.as_bytes().len() != 32 {
            return Err(Error::Identity("embedded_invalid_keyring"));
        }
        let mut bytes = Zeroizing::new([0; 32]);
        bytes.copy_from_slice(secret.as_bytes());
        *target = Some(bytes);
    }
    let credentials = Credentials {
        nostr: nostr.ok_or(Error::Identity("embedded_invalid_keyring"))?,
        sqlcipher: sqlcipher.ok_or(Error::Identity("embedded_invalid_keyring"))?,
    };
    if create.is_some_and(|expected| {
        *expected.nostr != *credentials.nostr || *expected.sqlcipher != *credentials.sqlcipher
    }) {
        return Err(Error::Identity("embedded_invalid_keyring"));
    }
    // Also covers a retry after the writer renamed the file but was stopped
    // before directory sync. The caller can now publish the manifest binding.
    File::open(profile_root)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| Error::Identity("embedded_sync_failed"))?;
    Ok(credentials)
}

async fn open_keyring(path: &Path, key: &[u8; 16]) -> Result<UnlockedKeyring> {
    UnlockedKeyring::load_with_key(path, Key::new(key.to_vec()))
        .await
        .map_err(|error| match error {
            KeyringError::IncorrectSecret => Error::Identity("embedded_unlock_failed"),
            KeyringError::Io(_) => Error::Identity("embedded_read_failed"),
            _ => Error::Identity("embedded_invalid_keyring"),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oo7::AsAttributes;
    use std::{fs, os::unix::fs::PermissionsExt};

    const BINDING: Binding<'static> = Binding {
        profile_id: "fc0c60a1e88cefc751bc9488674cd975",
        transaction: "fixture transaction",
        nostr_ref: "fixture Nostr reference",
        sqlcipher_ref: "fixture SQLCipher reference",
    };
    const NOSTR_KEY: [u8; 32] = [0x9d; 32];
    const SQLCIPHER_KEY: [u8; 32] = [0xc0; 32];

    fn private_profile() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    fn credentials() -> Credentials {
        Credentials {
            nostr: Zeroizing::new(NOSTR_KEY),
            sqlcipher: Zeroizing::new(SQLCIPHER_KEY),
        }
    }

    #[tokio::test]
    async fn binary_records_survive_reopen_and_wrong_passphrase() {
        tokio::task::spawn_blocking(move || {
            let dir = private_profile();
            let passphrase = || Zeroizing::new(b"test passphrase".to_vec());
            let first = unlock(dir.path(), BINDING, passphrase(), Some(credentials())).unwrap();
            assert!(*first.nostr == NOSTR_KEY && *first.sqlcipher == SQLCIPHER_KEY);
            let path = dir.path().join(FILE_NAME);
            let before = fs::read(&path).unwrap();
            assert!(
                before
                    .windows(32)
                    .all(|window| window != NOSTR_KEY && window != SQLCIPHER_KEY)
            );

            let wrong = Zeroizing::new(b"incorrect passphrase".to_vec());
            assert!(matches!(
                unlock(dir.path(), BINDING, wrong, None),
                Err(Error::Identity("embedded_unlock_failed"))
            ));
            let reopened = unlock(dir.path(), BINDING, passphrase(), None).unwrap();
            assert!(*reopened.nostr == NOSTR_KEY && *reopened.sqlcipher == SQLCIPHER_KEY);
            assert_eq!(fs::read(&path).unwrap(), before);
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn refuses_partially_corrupted_keyring() {
        let dir = private_profile();
        let key = [0x7d; 16];
        unlock_with_key(dir.path(), BINDING, &key, Some(credentials()))
            .await
            .unwrap();

        let path = dir.path().join(FILE_NAME);
        let mut corrupt = fs::read(&path).unwrap();
        let (_, mac) = BINDING
            .attributes("nostr", BINDING.nostr_ref)
            .hash(&Key::new(key.to_vec()))
            .into_iter()
            .find(|(attribute, _)| attribute == "reference")
            .unwrap();
        let mac: Vec<u8> =
            serde_json::from_value(serde_json::to_value(mac.unwrap()).unwrap()).unwrap();
        let offset = corrupt
            .windows(mac.len())
            .position(|bytes| bytes == mac)
            .unwrap();
        corrupt[offset] ^= 1;
        fs::write(&path, &corrupt).unwrap();

        // This combination passes oo7 unlock because one item decrypts.
        let ring = open_keyring(&path, &key).await.unwrap();
        let items = ring.all_items().await.unwrap();
        assert_eq!(items.iter().filter(|item| item.is_ok()).count(), 1);
        assert!(matches!(
            unlock_with_key(dir.path(), BINDING, &key, None).await,
            Err(Error::Identity("embedded_invalid_keyring"))
        ));
        assert_eq!(fs::read(&path).unwrap(), corrupt);
    }

    #[tokio::test]
    async fn refuses_duplicate_records_even_when_both_decrypt() {
        let dir = private_profile();
        let path = dir.path().join(FILE_NAME);
        let key = [0x5c; 16];
        let ring = open_keyring(&path, &key).await.unwrap();
        let item = || {
            (
                "Duplicate Nostr ref".into(),
                BINDING.attributes("nostr", BINDING.nostr_ref),
                Secret::blob(NOSTR_KEY),
                false,
            )
        };
        ring.create_items(vec![item(), item()]).await.unwrap();
        let before = fs::read(&path).unwrap();
        assert!(matches!(
            unlock_with_key(dir.path(), BINDING, &key, None).await,
            Err(Error::Identity("embedded_invalid_keyring"))
        ));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn refuses_unsafe_and_oversized_files() {
        let dir = private_profile();
        let path = dir.path().join(FILE_NAME);
        assert!(!exists(dir.path()).unwrap());
        std::os::unix::fs::symlink("missing", &path).unwrap();
        assert!(matches!(
            exists(dir.path()),
            Err(Error::Identity("embedded_unsafe_keyring"))
        ));
        fs::remove_file(&path).unwrap();
        fs::write(&path, [0]).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            exists(dir.path()),
            Err(Error::Identity("embedded_unsafe_keyring"))
        ));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let other = dir.path().join("hard-link");
        fs::hard_link(&path, &other).unwrap();
        assert!(matches!(
            exists(dir.path()),
            Err(Error::Identity("embedded_unsafe_keyring"))
        ));
        fs::remove_file(&other).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(FILE_LIMIT + 1)
            .unwrap();
        assert!(matches!(
            exists(dir.path()),
            Err(Error::Identity("embedded_keyring_too_large"))
        ));
    }
}
