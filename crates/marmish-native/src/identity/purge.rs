//! Recoverable erasure of one confirmed local profile.
use super::*;
use crate::native_install::anchored::Anchors;
use crate::owned_tree::{
    TreeEntry, entry_names, entry_stat, fd_stat, inode, open_directory, safe_entry, snapshot_entry,
    unlink_tree,
};
use marmish_engine::{Engine, EngineError, ProvidedMaster};
use marmish_vault::helper::{PurgeProof, PurgePurpose, PurgeRequest, PurgeResponse};

const PURGE_FORMAT: u8 = 3;
const PROVIDER_DEADLINE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Progress {
    Pending,
    Issued,
    Done,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: u8,
    original: Manifest,
    directory: (u64, u64),
    lock: (u64, u64),
    engine: Option<(u64, u64)>,
    provider: Option<PurgeProof>,
    progress: [Progress; 2],
}

pub(crate) struct PurgeGuard(File);
impl Drop for PurgeGuard {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}

fn invalid() -> Error {
    Error::Identity("invalid_profile_purge_record")
}

fn engine_failure(error: EngineError) -> Error {
    Error::Identity(match error {
        EngineError::AlreadyOpen | EngineError::Busy => "profile_command_engine_in_use",
        _ => "profile_command_engine_not_quiescent",
    })
}

fn provider(helper: &Path, request: &PurgeRequest) -> Result<PurgeResponse> {
    let bytes = serde_json::to_vec(request).map_err(|_| invalid())?;
    let (bytes, status) = controlled_helper_exchange(
        helper,
        &bytes,
        Instant::now() + PROVIDER_DEADLINE,
        HelperKind::Purge,
        None,
    )?;
    if status.code() == Some(124) {
        return Err(Error::Timeout);
    }
    let response =
        serde_json::from_slice(&bytes).map_err(|_| Error::Identity("invalid_helper_response"))?;
    match response {
        PurgeResponse::Preflight { version: 1, .. }
        | PurgeResponse::Present { version: 1 }
        | PurgeResponse::Deleted { version: 1, .. }
            if status.success() =>
        {
            Ok(response)
        }
        PurgeResponse::Failure { version: 1, error } if status.code() == Some(1) => {
            Err(Error::Identity(match error.as_str() {
                "unavailable" => "unavailable",
                "uninitialized" => "uninitialized",
                "locked_or_denied" => "locked_or_denied",
                "missing" => "missing",
                "ambiguous" => "ambiguous",
                "provider_changed" => "keychain_purge_provider_changed",
                "item_changed" => "keychain_purge_item_changed",
                "delete_unconfirmed" => "keychain_purge_delete_unconfirmed",
                _ => "keychain_purge_failed",
            }))
        }
        _ => Err(Error::Identity("invalid_helper_response")),
    }
}

fn engine_key(root: &Path, original: &Manifest, helper: &Path) -> Result<Zeroizing<[u8; 32]>> {
    match original.backend {
        Backend::Files => FileProvider {
            root: root.join("keys"),
        }
        .load("sqlcipher", &original.sqlcipher_ref),
        Backend::Keychain => NativeProvider {
            helper,
            deadline: Instant::now() + PROVIDER_DEADLINE,
        }
        .load("sqlcipher", &original.sqlcipher_ref),
        Backend::Embedded => Ok(embedded_vault::unlock(
            root,
            embedded_vault::Binding {
                profile_id: &original.profile_id,
                transaction: &original.transaction,
                nostr_ref: &original.nostr_ref,
                sqlcipher_ref: &original.sqlcipher_ref,
            },
            embedded_prompt::read_passphrase(false)?,
            None,
        )?
        .sqlcipher),
    }
}

fn credentials(root: &File, original: &Manifest) -> Result<()> {
    let directory = open_directory(root, c"keys")?;
    let expected = [
        format!("nostr-{}", original.nostr_ref),
        format!("sqlcipher-{}", original.sqlcipher_ref),
    ];
    for name in entry_names(&directory)? {
        if !expected
            .iter()
            .any(|value| value.as_bytes() == name.to_bytes())
        {
            return Err(Error::Identity("unexpected_profile_file"));
        }
        safe_entry(&entry_stat(&directory, &name)?, false)?;
    }
    Ok(())
}

struct Inventory {
    engine: Option<File>,
    entries: Vec<TreeEntry>,
}

fn inventory(root: &File, original: &Manifest) -> Result<Inventory> {
    let device = inode(&fd_stat(root)?).0;
    let mut count = 0;
    let mut engine = None;
    let mut entries = Vec::new();
    for name in entry_names(root)? {
        let text = name
            .to_str()
            .map_err(|_| Error::Identity("unexpected_profile_file"))?;
        let directory = match text {
            "profile.json" | "owner.lock" => continue,
            "commands" | "arti-state" | "arti-cache" => true,
            "keys" if original.backend == Backend::Files => {
                credentials(root, original)?;
                true
            }
            "config.json" | "daemon.log" | "mdk.db" | "mdk.db-wal" | "mdk.db-shm"
            | "mdk.db-journal" | "journal.db" | "journal.db-wal" | "journal.db-shm"
            | "journal.db-journal" => false,
            embedded_vault::FILE_NAME if original.backend == Backend::Embedded => false,
            value
                if [".init-", ".config-"].into_iter().any(|prefix| {
                    value
                        .strip_prefix(prefix)
                        .is_some_and(|rest| valid_hex(rest, 16))
                }) =>
            {
                false
            }
            value
                if original.backend == Backend::Embedded
                    && value
                        .strip_prefix(".tmpkeyring")
                        .is_some_and(|rest| valid_hex(rest, 8)) =>
            {
                false
            }
            _ => return Err(Error::Identity("unexpected_profile_file")),
        };
        safe_entry(&entry_stat(root, &name)?, directory)?;
        let is_engine = text == "commands";
        let entry = snapshot_entry(root, name, 0, &mut count, device)?;
        if is_engine {
            engine = Some(entry.keep_directory()?);
        }
        entries.push(entry);
    }
    Ok(Inventory { engine, entries })
}

fn private_at(anchors: &Anchors, path: &Path) -> Result<File> {
    let file = anchors.open(path, libc::O_RDONLY | libc::O_NONBLOCK, 0)?;
    safe_entry(&fd_stat(&file)?, false)?;
    Ok(file)
}

fn write_record(anchors: &Anchors, root: &Path, record: &Record) -> Result<()> {
    let bytes = serde_json::to_vec(record).map_err(|_| invalid())?;
    if bytes.len() as u64 > MANIFEST_LIMIT {
        return Err(invalid());
    }
    let temp = root.join(format!(".init-{}", random_hex(16)?));
    let file = anchors.open(&temp, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL, 0o600)?;
    let result = (|| {
        (&file).write_all(&bytes)?;
        file.sync_all()?;
        anchors.rename(&temp, &root.join("profile.json"), false)?;
        anchors.sync(root)
    })();
    if result.is_err() {
        let _ = anchors.unlink(&temp, false);
    }
    result
}

fn missing(error: &Error) -> bool {
    matches!(error, Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound)
}

pub(crate) fn remove_profile(base: &Path, name: &str, helper: &Path) -> Result<Option<PurgeGuard>> {
    validate_name(name)?;
    match check_dir(base) {
        Err(error) if missing(&error) => return Ok(None),
        result => result?,
    }
    let base = base.canonicalize()?;
    let root = base.join(name);
    let anchors = Anchors::default();
    let directory = match anchors.directory(&root) {
        Err(error) if missing(&error) => return Ok(None),
        result => result?,
    };
    let meta = fd_stat(&directory)?;
    safe_entry(&meta, true)?;
    let lock = private_at(&anchors, &root.join("owner.lock"))?;
    lock.try_lock_exclusive()
        .map_err(|_| Error::Identity("profile_in_use"))?;
    let lock = PurgeGuard(lock);
    let (directory_id, lock_id) = (inode(&meta), inode(&fd_stat(&lock.0)?));

    let profile = root.join("profile.json");
    let manifest = match private_at(&anchors, &profile) {
        Ok(file) => file,
        Err(error) if missing(&error) && entry_names(&directory)? == [c"owner.lock".to_owned()] => {
            return Ok(Some(lock));
        }
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    manifest.take(MANIFEST_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MANIFEST_LIMIT {
        return Err(invalid());
    }
    let (mut record, retry) = match serde_json::from_slice::<Manifest>(&bytes) {
        Ok(original) => (
            Record {
                format: PURGE_FORMAT,
                original,
                directory: directory_id,
                lock: lock_id,
                engine: None,
                provider: None,
                progress: [Progress::Pending; 2],
            },
            false,
        ),
        Err(_) => (
            serde_json::from_slice::<Record>(&bytes).map_err(|_| invalid())?,
            true,
        ),
    };
    validate_manifest(&record.original, name)?;
    if record.format != PURGE_FORMAT
        || record.directory != directory_id
        || record.lock != lock_id
        || (record.original.backend == Backend::Keychain) != record.provider.is_some() && retry
        || (record.provider.is_none() && record.progress != [Progress::Pending; 2])
        || (record.progress[0] != Progress::Done && record.progress[1] != Progress::Pending)
    {
        return Err(invalid());
    }
    // Keep the engine directory open across the proof. SQLite may close
    // sidecars, so release the first inventory and capture deletion targets again.
    let Inventory { engine, entries } = inventory(&directory, &record.original)?;
    drop(entries);
    let engine_id = engine
        .as_ref()
        .map(|file| fd_stat(file).map(|stat| inode(&stat)))
        .transpose()?;
    if retry {
        if engine_id.is_some() && engine_id != record.engine {
            return Err(invalid());
        }
    } else {
        record.engine = engine_id;
    }
    let engine_path = root.join("commands");
    let mut resumed = None;
    let mut proved = None;
    if let Some(engine_id) = engine_id {
        if retry {
            resumed =
                Some(Engine::resume_native_purge(&engine_path, engine_id).map_err(engine_failure)?);
        } else {
            let account =
                PublicKey::from_hex(record.original.public_key.as_deref().ok_or_else(invalid)?)
                    .map_err(|_| invalid())?;
            let key = engine_key(&root, &record.original, helper)?;
            let material = crate::command_identity::derive(
                &record.original.profile_id,
                account.to_bytes(),
                &key,
            )?;
            proved = Some(
                Engine::prepare_native_purge(
                    &engine_path,
                    engine_id,
                    material.binding,
                    ProvidedMaster::new(*material.master),
                )
                .map_err(engine_failure)?,
            );
        }
    }
    if !retry && record.original.backend == Backend::Keychain {
        let PurgeResponse::Preflight { proof, .. } = provider(
            helper,
            &PurgeRequest::Preflight {
                nostr: record.original.nostr_ref.clone(),
                sqlcipher: record.original.sqlcipher_ref.clone(),
            },
        )?
        else {
            return Err(invalid());
        };
        record.provider = Some(proof);
    }
    let deletion = inventory(&directory, &record.original)?;
    let deletion_engine = deletion
        .engine
        .as_ref()
        .map(|file| fd_stat(file).map(|stat| inode(&stat)))
        .transpose()?;
    if deletion_engine != engine_id {
        return Err(invalid());
    }
    if !retry {
        let runtime = std::env::temp_dir().join(format!(
            "mr2-{}-{}",
            unsafe { libc::geteuid() },
            record.original.profile_id,
        ));
        cleanup_bound_runtime(&runtime, &root, &record.original.profile_id, true)?;
        write_record(&anchors, &root, &record)?;
    }

    if let Some(proof) = record.provider.clone() {
        for (index, purpose) in [PurgePurpose::Nostr, PurgePurpose::Sqlcipher]
            .into_iter()
            .enumerate()
        {
            if record.progress[index] == Progress::Done {
                continue;
            }
            let allow_absent = record.progress[index] == Progress::Issued;
            let request = |check_only| PurgeRequest::Delete {
                nostr: record.original.nostr_ref.clone(),
                sqlcipher: record.original.sqlcipher_ref.clone(),
                proof: proof.clone(),
                purpose,
                allow_absent,
                check_only,
            };
            if !allow_absent {
                if !matches!(
                    provider(helper, &request(true))?,
                    PurgeResponse::Present { .. }
                ) {
                    return Err(invalid());
                }
                record.progress[index] = Progress::Issued;
                write_record(&anchors, &root, &record)?;
            }
            match provider(helper, &request(false)) {
                Ok(PurgeResponse::Deleted { .. }) => {}
                Err(error) => {
                    if !allow_absent
                        && matches!(
                            error,
                            Error::Identity(
                                "unavailable"
                                    | "uninitialized"
                                    | "locked_or_denied"
                                    | "missing"
                                    | "ambiguous"
                                    | "keychain_purge_provider_changed"
                                    | "keychain_purge_item_changed"
                            )
                        )
                    {
                        record.progress[index] = Progress::Pending;
                        write_record(&anchors, &root, &record)?;
                    }
                    return Err(error);
                }
                Ok(_) => return Err(invalid()),
            }
            record.progress[index] = Progress::Done;
            write_record(&anchors, &root, &record)?;
        }
    }
    unlink_tree(&directory, deletion.entries)?;
    drop((proved, resumed, engine));
    anchors.sync(&root)?;
    anchors.unlink(&profile, false)?;
    anchors.sync(&root)?;
    Ok(Some(lock))
}
