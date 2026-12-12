//! Fresh v2 profiles and bounded, immutable native-key custody.
use crate::{Error, Result, embedded_prompt, embedded_vault};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fs2::FileExt;
use nostr::key::{Keys, PublicKey, SecretKey};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

mod purge;
pub(crate) use purge::remove_profile;

pub(crate) const PROFILE_FORMAT: u8 = 2;
const MANIFEST_LIMIT: u64 = 8192;
const HELPER_LIMIT: usize = 8192;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    Auto,
    Keychain,
    File,
    Embedded,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Backend {
    Keychain,
    Files,
    Embedded,
}
impl Backend {
    fn choice(self) -> BackendChoice {
        match self {
            Self::Keychain => BackendChoice::Keychain,
            Self::Files => BackendChoice::File,
            Self::Embedded => BackendChoice::Embedded,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmbeddedTerminal {
    Setup,
    Foreground,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Initializing,
    Ready,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u8,
    profile_id: String,
    name: String,
    transaction: String,
    phase: Phase,
    backend: Backend,
    nostr_ref: String,
    sqlcipher_ref: String,
    device_slot: String,
    public_key: Option<String>,
}
/// No secret fields or implicit serialization on an opened identity.
pub struct IdentityMaterial {
    signer: Arc<Keys>,
    root: Zeroizing<[u8; 32]>,
    slot: [u8; 16],
}
impl IdentityMaterial {
    pub fn signer(&self) -> Arc<Keys> {
        self.signer.clone()
    }
    pub fn public_key(&self) -> PublicKey {
        self.signer.public_key()
    }
    pub fn sqlcipher_root(&self) -> &[u8; 32] {
        &self.root
    }
    pub fn device_slot(&self) -> &[u8; 16] {
        &self.slot
    }
}
pub(crate) struct SetupSnapshot {
    pub ready: bool,
    pub public_key: Option<PublicKey>,
    pub backend: Option<BackendChoice>,
}
/// One lifetime lock, held before any key provider/database/network operation.
pub struct ProfileLease {
    _lock: File,
    root: PathBuf,
    manifest: Option<Manifest>,
    profile_id: String,
    name: String,
    mdk: PathBuf,
    journal: PathBuf,
    arti_state: PathBuf,
    arti_cache: PathBuf,
    runtime: PathBuf,
}
impl Drop for ProfileLease {
    fn drop(&mut self) {
        // Closing only this descriptor leaves flock held if a concurrent
        // process spawn inherited the same open-file description before exec.
        // The lease lifetime, rather than the last inherited close, owns it.
        let _ = FileExt::unlock(&self._lock);
    }
}
impl ProfileLease {
    pub fn acquire(base: &Path, name: &str) -> Result<Self> {
        validate_name(name)?;
        private_dir(base)?;
        let base = base.canonicalize()?;
        let root = base.join(name);
        private_dir(&root)?;
        let lock = open_private(&root.join("owner.lock"), true)?;
        lock.try_lock_exclusive()
            .map_err(|_| Error::Identity("profile_in_use"))?;
        let manifest = read_manifest(&root.join("profile.json"))?;
        if let Some(m) = &manifest {
            validate_manifest(m, name)?;
        }
        Self::from_locked(root, name, lock, manifest)
    }

    fn from_locked(
        root: PathBuf,
        name: &str,
        lock: File,
        manifest: Option<Manifest>,
    ) -> Result<Self> {
        let profile_id = match &manifest {
            Some(manifest) => manifest.profile_id.clone(),
            None => random_hex(16)?,
        };
        let runtime =
            std::env::temp_dir().join(format!("mr2-{}-{profile_id}", unsafe { libc::geteuid() }));
        if runtime.as_os_str().as_encoded_bytes().len() + 10 >= 104 {
            return Err(Error::Identity("runtime_path_too_long"));
        }
        Ok(Self {
            _lock: lock,
            mdk: root.join("mdk.db"),
            journal: root.join("journal.db"),
            arti_state: root.join("arti-state"),
            arti_cache: root.join("arti-cache"),
            root,
            manifest,
            profile_id,
            name: name.to_owned(),
            runtime,
        })
    }
    /// Open only an existing ready Keychain profile, without creating state.
    pub(crate) fn acquire_existing(base: &Path, name: &str) -> Result<Self> {
        validate_name(name)?;
        check_dir(base)?;
        let root = base.canonicalize()?.join(name);
        check_dir(&root)?;
        let lock = open_private(&root.join("owner.lock"), false)?;
        lock.try_lock_exclusive()
            .map_err(|_| Error::Identity("profile_in_use"))?;
        let manifest = read_manifest(&root.join("profile.json"))?
            .ok_or(Error::Identity("missing_manifest"))?;
        validate_manifest(&manifest, name)?;
        if manifest.phase != Phase::Ready {
            return Err(Error::Identity("profile_not_ready"));
        }
        if manifest.backend != Backend::Keychain {
            return Err(Error::Identity("keychain_profile_required"));
        }
        Self::from_locked(root, name, lock, Some(manifest))
    }

    fn authorization_request(&self) -> Result<Zeroizing<Vec<u8>>> {
        let m = self
            .manifest
            .as_ref()
            .ok_or(Error::Identity("missing_manifest"))?;
        validate_manifest(m, &self.name)?;
        if m.phase != Phase::Ready || m.backend != Backend::Keychain {
            return Err(Error::Identity("keychain_profile_required"));
        }
        use marmish_vault::{KeyRef, Purpose};
        KeyRef::new(2, Purpose::Nostr, &m.nostr_ref)
            .map_err(|_| Error::Identity("invalid_manifest"))?;
        KeyRef::new(2, Purpose::Sqlcipher, &m.sqlcipher_ref)
            .map_err(|_| Error::Identity("invalid_manifest"))?;
        serde_json::to_vec(&serde_json::json!({
            "version":1,"namespace":"marmish-v2",
            "nostr":{"version":2,"purpose":"nostr","id":m.nostr_ref},
            "sqlcipher":{"version":2,"purpose":"sqlcipher","id":m.sqlcipher_ref}
        }))
        .map(Zeroizing::new)
        .map_err(|_| Error::Identity("invalid_helper_request"))
    }

    pub(crate) fn authorize_keychain(
        &self,
        helper: &Path,
        start: Instant,
        cancel: &AtomicBool,
    ) -> Result<()> {
        let request = self.authorization_request()?;
        for (kind, deadline) in [
            (HelperKind::Authorize, start + Duration::from_secs(105)),
            (HelperKind::Verify, start + Duration::from_secs(120)),
        ] {
            if cancel.load(Ordering::SeqCst) {
                return Err(Error::Identity("keychain_authorize_interrupted"));
            }
            let (bytes, status) =
                controlled_helper_exchange(helper, &request, deadline, kind, Some(cancel))
                    .map_err(|error| match error {
                        Error::Io(_) => Error::Identity("keychain_authorize_helper_failed"),
                        error => error,
                    })?;
            authorization_response(&bytes, status, kind)?;
        }
        Ok(())
    }

    pub(crate) fn setup_snapshot(&self) -> SetupSnapshot {
        SetupSnapshot {
            ready: self
                .manifest
                .as_ref()
                .is_some_and(|m| m.phase == Phase::Ready),
            public_key: self.public_key(),
            backend: self.manifest.as_ref().map(|m| m.backend.choice()),
        }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn mdk_database(&self) -> &Path {
        &self.mdk
    }
    pub fn journal_database(&self) -> &Path {
        &self.journal
    }
    pub fn arti_state(&self) -> &Path {
        &self.arti_state
    }
    pub fn arti_cache(&self) -> &Path {
        &self.arti_cache
    }
    pub fn runtime_dir(&self) -> &Path {
        &self.runtime
    }
    pub fn mdk_path(&self) -> &Path {
        &self.mdk
    }
    pub fn journal_path(&self) -> &Path {
        &self.journal
    }
    pub fn socket_path(&self) -> PathBuf {
        self.runtime.join("s")
    }
    pub fn profile_id(&self) -> &str {
        &self.profile_id
    }
    pub fn public_key(&self) -> Option<PublicKey> {
        self.manifest
            .as_ref()?
            .public_key
            .as_ref()
            .and_then(|s| PublicKey::from_hex(s).ok())
    }
    /// Must run outside Tokio executor workers. Only an unavailable provider may select files.
    pub fn prepare(
        &mut self,
        choice: BackendChoice,
        helper: &Path,
        deadline: Instant,
    ) -> Result<IdentityMaterial> {
        self.prepare_with_terminal(choice, helper, deadline, None)
    }
    pub(crate) fn prepare_with_terminal(
        &mut self,
        choice: BackendChoice,
        helper: &Path,
        deadline: Instant,
        terminal: Option<EmbeddedTerminal>,
    ) -> Result<IdentityMaterial> {
        let backend = self.manifest.as_ref().map(|m| m.backend);
        if backend
            .is_some_and(|backend| choice != BackendChoice::Auto && choice != backend.choice())
        {
            return Err(Error::Identity("backend_mismatch"));
        }
        if backend == Some(Backend::Embedded) || choice == BackendChoice::Embedded {
            let terminal = terminal.ok_or(Error::Identity("embedded_foreground_required"))?;
            return self.prepare_embedded(terminal, embedded_prompt::read_passphrase);
        }
        self.prepare_with(choice, &mut NativeProvider { helper, deadline })
    }
    fn initialize_manifest(&mut self, backend: Backend) -> Result<()> {
        let manifest = Manifest {
            format: PROFILE_FORMAT,
            profile_id: self.profile_id.clone(),
            name: self.name.clone(),
            transaction: random_hex(16)?,
            phase: Phase::Initializing,
            backend,
            nostr_ref: random_hex(32)?,
            sqlcipher_ref: random_hex(32)?,
            device_slot: random_hex(16)?,
            public_key: None,
        };
        atomic_json(&self.root.join("profile.json"), &manifest)?;
        self.manifest = Some(manifest);
        Ok(())
    }
    fn prepare_with(
        &mut self,
        choice: BackendChoice,
        provider: &mut impl Provider,
    ) -> Result<IdentityMaterial> {
        if self.manifest.is_none() {
            if embedded_vault::exists(&self.root)? {
                return Err(Error::Identity("embedded_manifest_required"));
            }
            let backend = match choice {
                BackendChoice::File => Backend::Files,
                BackendChoice::Embedded => {
                    return Err(Error::Identity("embedded_foreground_required"));
                }
                BackendChoice::Auto | BackendChoice::Keychain => match provider.probe() {
                    Ok(()) => Backend::Keychain,
                    Err(Error::Identity("unavailable")) if choice == BackendChoice::Auto => {
                        Backend::Files
                    }
                    Err(e) => return Err(e),
                },
            };
            self.initialize_manifest(backend)?;
        }
        let m = self
            .manifest
            .as_ref()
            .ok_or(Error::Identity("missing_manifest"))?;
        if choice != BackendChoice::Auto && choice != m.backend.choice() {
            return Err(Error::Identity("backend_mismatch"));
        }
        let initializing = m.phase == Phase::Initializing;
        let mut files = FileProvider {
            root: self.root.join("keys"),
        };
        let selected: &mut dyn Provider = match m.backend {
            Backend::Files => {
                private_dir(&files.root)?;
                &mut files
            }
            Backend::Keychain => provider,
            Backend::Embedded => return Err(Error::Identity("embedded_foreground_required")),
        };
        let secret = load_or_create(
            selected,
            "nostr",
            &m.nostr_ref,
            initializing && m.public_key.is_none(),
        )?;
        let signer = self.bind_signer(secret)?;
        let m = self
            .manifest
            .as_ref()
            .ok_or(Error::Identity("missing_manifest"))?;
        let root = load_or_create(selected, "sqlcipher", &m.sqlcipher_ref, initializing)?;
        self.finish_material(signer, root)
    }
    fn prepare_embedded(
        &mut self,
        terminal: EmbeddedTerminal,
        prompt: impl FnOnce(bool) -> Result<Zeroizing<Vec<u8>>>,
    ) -> Result<IdentityMaterial> {
        let exists = embedded_vault::exists(&self.root)?;
        let create = !exists;
        if exists && self.manifest.is_none() {
            return Err(Error::Identity("embedded_manifest_required"));
        }
        if create {
            if terminal != EmbeddedTerminal::Setup
                || self
                    .manifest
                    .as_ref()
                    .is_some_and(|m| m.phase != Phase::Initializing || m.public_key.is_some())
            {
                return Err(Error::Identity("embedded_vault_missing"));
            }
            self.check_embedded_creation_boundary()?;
        }
        let passphrase = prompt(create)?;
        if self.manifest.is_none() {
            self.initialize_manifest(Backend::Embedded)?;
        }
        let m = self
            .manifest
            .as_ref()
            .ok_or(Error::Identity("missing_manifest"))?;
        let to_create = if create {
            Some(embedded_vault::Credentials {
                nostr: random_credential("nostr")?,
                sqlcipher: random_credential("sqlcipher")?,
            })
        } else {
            None
        };
        let credentials = embedded_vault::unlock(
            &self.root,
            embedded_vault::Binding {
                profile_id: &m.profile_id,
                transaction: &m.transaction,
                nostr_ref: &m.nostr_ref,
                sqlcipher_ref: &m.sqlcipher_ref,
            },
            passphrase,
            to_create,
        )?;
        let signer = self.bind_signer(credentials.nostr)?;
        self.finish_material(signer, credentials.sqlcipher)
    }
    fn check_embedded_creation_boundary(&self) -> Result<()> {
        match fs::symlink_metadata(&self.runtime) {
            Ok(_) => return Err(Error::Identity("embedded_profile_not_pristine")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let filename = entry.file_name();
            let name = filename
                .to_str()
                .ok_or(Error::Identity("embedded_profile_not_pristine"))?;
            if name == "owner.lock" || (name == "profile.json" && self.manifest.is_some()) {
                continue;
            }
            // A crash before an atomic rename can leave a private temporary
            // manifest or encrypted batch. Neither path is an identity binding.
            if name
                .strip_prefix(".init-")
                .is_some_and(|s| valid_hex(s, 16))
                || name
                    .strip_prefix(".tmpkeyring")
                    .is_some_and(|s| valid_hex(s, 8))
            {
                open_private(&entry.path(), false)?;
                continue;
            }
            return Err(Error::Identity("embedded_profile_not_pristine"));
        }
        Ok(())
    }
    fn bind_signer(&mut self, secret: Zeroizing<[u8; 32]>) -> Result<Arc<Keys>> {
        let key =
            SecretKey::from_slice(&secret[..]).map_err(|_| Error::Identity("invalid_nostr_key"))?;
        let signer = Arc::new(Keys::new(key));
        let public = signer.public_key().to_hex();
        let manifest = self
            .manifest
            .as_ref()
            .ok_or(Error::Identity("missing_manifest"))?;
        if let Some(expected) = &manifest.public_key {
            if *expected != public {
                return Err(Error::Identity("identity_mismatch"));
            }
        } else {
            let mut updated = manifest.clone();
            updated.public_key = Some(public);
            atomic_json(&self.root.join("profile.json"), &updated)?;
            self.manifest = Some(updated);
        }
        Ok(signer)
    }
    fn finish_material(
        &self,
        signer: Arc<Keys>,
        root: Zeroizing<[u8; 32]>,
    ) -> Result<IdentityMaterial> {
        let manifest = self
            .manifest
            .as_ref()
            .ok_or(Error::Identity("missing_manifest"))?;
        private_dir(&self.arti_state)?;
        private_dir(&self.arti_cache)?;
        self.bind_runtime()?;
        Ok(IdentityMaterial {
            signer,
            root,
            slot: decode_hex(&manifest.device_slot)?,
        })
    }
    fn bind_runtime(&self) -> Result<()> {
        private_dir(&self.runtime)?;
        #[derive(Serialize, Deserialize, PartialEq)]
        #[serde(deny_unknown_fields)]
        struct Binding {
            format: u8,
            profile_id: String,
            root: PathBuf,
        }
        let expected = Binding {
            format: PROFILE_FORMAT,
            profile_id: self.profile_id.clone(),
            root: self.root.clone(),
        };
        let path = self.runtime.join("binding.json");
        match open_private(&path, false) {
            Ok(f) => {
                let mut bytes = Vec::new();
                f.take(MANIFEST_LIMIT + 1).read_to_end(&mut bytes)?;
                let actual: Binding = serde_json::from_slice(&bytes)
                    .map_err(|_| Error::Identity("runtime_collision"))?;
                if actual != expected {
                    return Err(Error::Identity("runtime_collision"));
                }
            }
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                write_new(
                    &path,
                    &serde_json::to_vec(&expected)
                        .map_err(|_| Error::Identity("invalid_manifest"))?,
                )?;
                File::open(&self.runtime)?.sync_all()?;
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }
    /// Explicit fixture cleanup after the daemon and its transport have stopped.
    /// Never recursively removes runtime contents; the profile lease remains held.
    pub fn cleanup_runtime(&self) -> Result<()> {
        cleanup_bound_runtime(&self.runtime, &self.root, &self.profile_id, false)
    }
    pub fn mark_ready(&mut self, opened: &crate::mdk_adapter::OpenedAccountBinding) -> Result<()> {
        if opened.profile_id() != self.profile_id || Some(opened.public_key()) != self.public_key()
        {
            return Err(Error::Identity("storage_binding_mismatch"));
        }
        let m = self
            .manifest
            .as_mut()
            .ok_or(Error::Identity("missing_manifest"))?;
        m.phase = Phase::Ready;
        atomic_json(&self.root.join("profile.json"), m)
    }
}
pub(crate) fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err(Error::Identity("invalid_profile_name"));
    }
    Ok(())
}
/// Resolve an existing daemon socket without opening its owner lock or databases.
pub fn socket_path_for(base: &Path, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    check_dir(base)?;
    let root = base.canonicalize()?.join(name);
    check_dir(&root)?;
    let m =
        read_manifest(&root.join("profile.json"))?.ok_or(Error::Identity("missing_manifest"))?;
    validate_manifest(&m, name)?;
    let runtime = std::env::temp_dir().join(format!(
        "mr2-{}-{}",
        unsafe { libc::geteuid() },
        m.profile_id
    ));
    checked_runtime_socket(&runtime, &root, &m.profile_id)
}

fn checked_runtime_socket(runtime: &Path, root: &Path, profile_id: &str) -> Result<PathBuf> {
    check_dir(runtime)?;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Binding {
        format: u8,
        profile_id: String,
        root: PathBuf,
    }
    let mut bytes = Vec::new();
    open_private(&runtime.join("binding.json"), false)?
        .take(MANIFEST_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    let binding: Binding =
        serde_json::from_slice(&bytes).map_err(|_| Error::Identity("runtime_collision"))?;
    if binding.format != 2 || binding.profile_id != profile_id || binding.root != root {
        return Err(Error::Identity("runtime_collision"));
    }
    let socket = runtime.join("s");
    if socket.as_os_str().as_encoded_bytes().len() >= 104 {
        return Err(Error::Identity("runtime_path_too_long"));
    }
    Ok(socket)
}

fn cleanup_bound_runtime(
    runtime: &Path,
    root: &Path,
    profile_id: &str,
    allow_empty: bool,
) -> Result<()> {
    use crate::native_install::anchored::Anchors;
    let anchors = Anchors::default();
    let runtime_parent = runtime
        .parent()
        .ok_or(Error::Identity("runtime_collision"))?;
    let runtime = runtime_parent.canonicalize()?.join(
        runtime
            .file_name()
            .ok_or(Error::Identity("runtime_collision"))?,
    );
    let directory = match anchors.directory(&runtime) {
        Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    use crate::owned_tree::{entry_names, entry_stat, fd_stat, safe_entry};
    safe_entry(&fd_stat(&directory)?, true)?;
    let entries = entry_names(&directory)?;
    if entries.is_empty() && allow_empty {
        // The previous attempt can be interrupted between these two unlinks.
        // The empty, private directory contains no data to preserve.
        return anchors.unlink(&runtime, true);
    }
    let socket = checked_runtime_socket(&runtime, root, profile_id)?;
    for entry in entries {
        match entry.as_c_str() {
            name if name == c"binding.json" => (),
            name if name == c"s" => {
                let metadata = entry_stat(&directory, name)?;
                if metadata.st_mode & libc::S_IFMT != libc::S_IFSOCK
                    || metadata.st_uid != unsafe { libc::geteuid() }
                    || metadata.st_nlink != 1
                    || metadata.st_mode & 0o777 != 0o600
                {
                    return Err(Error::Identity("unsafe_runtime_socket"));
                }
            }
            _ => return Err(Error::Identity("unexpected_runtime_file")),
        }
    }
    match anchors.unlink(&socket, false) {
        Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => (),
        result => result?,
    }
    anchors.unlink(&runtime.join("binding.json"), false)?;
    anchors.unlink(&runtime, true)
}

fn validate_manifest(m: &Manifest, name: &str) -> Result<()> {
    if m.format != PROFILE_FORMAT {
        return Err(Error::Storage("incompatible_state"));
    }
    if m.name != name
        || !valid_hex(&m.profile_id, 16)
        || !valid_hex(&m.transaction, 16)
        || !valid_hex(&m.nostr_ref, 32)
        || !valid_hex(&m.sqlcipher_ref, 32)
        || m.nostr_ref == m.sqlcipher_ref
        || !valid_hex(&m.device_slot, 16)
        || m.public_key
            .as_ref()
            .is_some_and(|s| !valid_hex(s, 32) || PublicKey::from_hex(s).is_err())
        || (m.phase == Phase::Ready && m.public_key.is_none())
    {
        return Err(Error::Identity("invalid_manifest"));
    }
    Ok(())
}
fn read_manifest(path: &Path) -> Result<Option<Manifest>> {
    let mut file = match open_private(path, false) {
        Ok(f) => f,
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(MANIFEST_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MANIFEST_LIMIT as usize {
        return Err(Error::Identity("invalid_manifest"));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| Error::Identity("invalid_manifest"))
}
fn valid_hex(s: &str, n: usize) -> bool {
    s.len() == 2 * n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn decode_hex<const N: usize>(s: &str) -> Result<[u8; N]> {
    if !valid_hex(s, N) {
        return Err(Error::Identity("invalid_hex"));
    }
    let mut out = [0; N];
    for (i, p) in s.as_bytes().chunks_exact(2).enumerate() {
        let d = |v: u8| if v <= b'9' { v - b'0' } else { v - b'a' + 10 };
        out[i] = d(p[0]) * 16 + d(p[1]);
    }
    Ok(out)
}
fn random_hex(n: usize) -> Result<String> {
    let mut bytes = Zeroizing::new(vec![0; n]);
    getrandom::fill(&mut bytes).map_err(|_| Error::Identity("random_failed"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn private_dir(path: &Path) -> Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    check_dir(path)
}
pub(crate) fn check_dir(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o777 != 0o700 {
        return Err(Error::Identity("unsafe_profile_path"));
    }
    Ok(())
}
pub(crate) fn open_private(path: &Path, create: bool) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(create)
        .create(create)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)?;
    let m = f.metadata()?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o777 != 0o600
    {
        return Err(Error::Identity("unsafe_profile_file"));
    }
    Ok(f)
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
fn atomic_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| Error::Identity("invalid_manifest"))?;
    let parent = path
        .parent()
        .ok_or(Error::Identity("unsafe_profile_path"))?;
    let temp = parent.join(format!(".init-{}", random_hex(16)?));
    write_new(&temp, &bytes)?;
    let result = fs::rename(&temp, path).and_then(|()| File::open(parent)?.sync_all());
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(Error::from)
}
trait Provider {
    fn probe(&mut self) -> Result<()>;
    fn load(&mut self, purpose: &str, id: &str) -> Result<Zeroizing<[u8; 32]>>;
    fn create(&mut self, purpose: &str, id: &str, secret: &[u8; 32]) -> Result<()>;
}
fn random_credential(purpose: &str) -> Result<Zeroizing<[u8; 32]>> {
    let mut bytes = Zeroizing::new([0; 32]);
    loop {
        getrandom::fill(&mut *bytes).map_err(|_| Error::Identity("random_failed"))?;
        if purpose != "nostr" || SecretKey::from_slice(&bytes[..]).is_ok() {
            return Ok(bytes);
        }
    }
}
fn load_or_create(
    provider: &mut dyn Provider,
    purpose: &str,
    id: &str,
    initializing: bool,
) -> Result<Zeroizing<[u8; 32]>> {
    match provider.load(purpose, id) {
        Ok(value) => Ok(value),
        Err(Error::Identity("missing")) if initializing => {
            let bytes = random_credential(purpose)?;
            match provider.create(purpose, id, &bytes) {
                Ok(()) => (),
                Err(Error::Identity("exists")) => (),
                Err(e) => return Err(e),
            }
            let loaded = provider.load(purpose, id)?;
            if *loaded != *bytes {
                return Err(Error::Identity("key_readback_mismatch"));
            }
            Ok(loaded)
        }
        Err(e) => Err(e),
    }
}
struct FileProvider {
    root: PathBuf,
}
impl Provider for FileProvider {
    fn probe(&mut self) -> Result<()> {
        Ok(())
    }
    fn load(&mut self, purpose: &str, id: &str) -> Result<Zeroizing<[u8; 32]>> {
        let mut f = match open_private(&self.root.join(format!("{purpose}-{id}")), false) {
            Ok(f) => f,
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::Identity("missing"));
            }
            Err(e) => return Err(e),
        };
        let mut bytes = Zeroizing::new(Vec::with_capacity(33));
        Read::by_ref(&mut f).take(33).read_to_end(&mut bytes)?;
        if bytes.len() != 32 {
            return Err(Error::Identity("invalid_secret"));
        }
        let mut out = Zeroizing::new([0; 32]);
        out.copy_from_slice(&bytes);
        Ok(out)
    }
    fn create(&mut self, purpose: &str, id: &str, secret: &[u8; 32]) -> Result<()> {
        match write_new(&self.root.join(format!("{purpose}-{id}")), secret) {
            Ok(()) => {
                File::open(&self.root)?.sync_all()?;
                Ok(())
            }
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(Error::Identity("exists"))
            }
            Err(e) => Err(e),
        }
    }
}
struct NativeProvider<'a> {
    helper: &'a Path,
    deadline: Instant,
}
impl NativeProvider<'_> {
    fn call(
        &self,
        action: &str,
        purpose: Option<&str>,
        id: Option<&str>,
        secret: Option<&[u8; 32]>,
    ) -> Result<Option<Zeroizing<[u8; 32]>>> {
        let mut request = serde_json::json!({"action":action,"version":1,"namespace":"marmish-v2"});
        if let (Some(purpose), Some(id)) = (purpose, id) {
            request["reference"] = serde_json::json!({"version":2,"purpose":purpose,"id":id});
        }
        if let Some(secret) = secret {
            request["label"] = serde_json::json!("Marmish v2");
            request["secret"] = serde_json::Value::String(STANDARD.encode(secret));
        }
        let mut bytes = Zeroizing::new(vec![0u8; HELPER_LIMIT]);
        let encoded = {
            let mut writer = std::io::Cursor::new(&mut bytes[..]);
            serde_json::to_writer(&mut writer, &request)
                .map(|()| writer.position() as usize)
                .map_err(|_| Error::Identity("invalid_helper_request"))
        };
        // The only secret-bearing Value is removed and explicitly wiped before drop.
        if let Some(serde_json::Value::String(mut value)) =
            request.as_object_mut().and_then(|o| o.remove("secret"))
        {
            use zeroize::Zeroize;
            value.zeroize();
        }
        bytes.truncate(encoded?);
        let response = helper_exchange(self.helper, &bytes, self.deadline)?;
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Response {
            version: u8,
            ok: bool,
            #[serde(default)]
            result: Option<Loaded>,
            #[serde(default)]
            error: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Loaded {
            #[serde(default)]
            secret: Option<SecretText>,
        }
        struct SecretText(Zeroizing<String>);
        impl<'de> Deserialize<'de> for SecretText {
            fn deserialize<D: serde::Deserializer<'de>>(
                d: D,
            ) -> std::result::Result<Self, D::Error> {
                String::deserialize(d).map(|s| Self(Zeroizing::new(s)))
            }
        }
        let mut result: Response = serde_json::from_slice(&response)
            .map_err(|_| Error::Identity("invalid_helper_response"))?;
        if result.version != 1
            || result.ok == result.error.is_some()
            || (!result.ok && result.result.is_some())
        {
            return Err(Error::Identity("invalid_helper_response"));
        }
        if !result.ok {
            return Err(Error::Identity(match result.error.as_deref() {
                Some("unavailable") => "unavailable",
                Some("uninitialized") => "uninitialized",
                Some("locked_or_denied") => "locked_or_denied",
                Some("missing") => "missing",
                Some("exists") => "exists",
                Some("ambiguous") => "ambiguous",
                Some("malformed") => "invalid_secret",
                _ => "keychain_failed",
            }));
        }
        let loaded = result
            .result
            .as_mut()
            .ok_or(Error::Identity("invalid_helper_response"))?;
        match loaded.secret.take() {
            None if action != "load" => Ok(None),
            Some(s) if action == "load" => {
                let s = s.0;
                let raw = Zeroizing::new(
                    STANDARD
                        .decode(s.as_bytes())
                        .map_err(|_| Error::Identity("invalid_secret"))?,
                );
                if raw.len() != 32 || Zeroizing::new(STANDARD.encode(&raw)).as_str() != s.as_str() {
                    return Err(Error::Identity("invalid_secret"));
                }
                let mut out = Zeroizing::new([0; 32]);
                out.copy_from_slice(&raw);
                Ok(Some(out))
            }
            _ => Err(Error::Identity("invalid_helper_response")),
        }
    }
}
impl Provider for NativeProvider<'_> {
    fn probe(&mut self) -> Result<()> {
        self.call("probe", None, None, None).map(|_| ())
    }
    fn load(&mut self, p: &str, id: &str) -> Result<Zeroizing<[u8; 32]>> {
        self.call("load", Some(p), Some(id), None)?
            .ok_or(Error::Identity("invalid_helper_response"))
    }
    fn create(&mut self, p: &str, id: &str, s: &[u8; 32]) -> Result<()> {
        self.call("create", Some(p), Some(id), Some(s)).map(|_| ())
    }
}
#[derive(Clone, Copy)]
enum HelperKind {
    Ordinary,
    Authorize,
    Verify,
    Purge,
}
impl HelperKind {
    fn argument(self) -> &'static str {
        match self {
            Self::Ordinary => "_vault-helper",
            Self::Authorize => "_vault-authorize",
            Self::Verify => "_vault-verify-authorization",
            Self::Purge => "_vault-purge",
        }
    }
}
struct OwnedHelper(std::process::Child);
impl Drop for OwnedHelper {
    fn drop(&mut self) {
        // Also runs on unwinding: an unfinished provider must never outlive us.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn helper_exchange(path: &Path, request: &[u8], deadline: Instant) -> Result<Zeroizing<Vec<u8>>> {
    controlled_helper_exchange(path, request, deadline, HelperKind::Ordinary, None)
        .map(|(bytes, _)| bytes)
}
fn controlled_helper_exchange(
    path: &Path,
    request: &[u8],
    deadline: Instant,
    kind: HelperKind,
    cancel: Option<&AtomicBool>,
) -> Result<(Zeroizing<Vec<u8>>, std::process::ExitStatus)> {
    if !path.is_absolute() || request.len() > HELPER_LIMIT {
        return Err(Error::Identity("invalid_helper"));
    }
    if Instant::now() >= deadline {
        return Err(Error::Timeout);
    }
    let mut command = Command::new(path);
    command
        .arg(kind.argument())
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for name in ["HOME", "DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let mut owned = OwnedHelper(command.spawn()?);
    let child = &mut owned.0;
    let mut result = (|| {
        let mut input = Some(child.stdin.take().ok_or(Error::Identity("helper_pipe"))?);
        let mut output = child.stdout.take().ok_or(Error::Identity("helper_pipe"))?;
        for fd in [input.as_ref().unwrap().as_raw_fd(), output.as_raw_fd()] {
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
            {
                return Err(Error::Identity("helper_pipe"));
            }
        }
        let mut offset = 0;
        let mut bytes = Zeroizing::new(Vec::with_capacity(HELPER_LIMIT + 1));
        let mut eof = false;
        let mut status = None;
        loop {
            if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
                return Err(Error::Identity("keychain_authorize_interrupted"));
            }
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            if let Some(writer) = input.as_mut() {
                match writer.write(&request[offset..]) {
                    Ok(n) => {
                        offset += n;
                        if offset == request.len() {
                            input.take();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                    Err(e) => return Err(e.into()),
                }
            }
            let mut chunk = Zeroizing::new([0u8; 1024]);
            // Read at most the remaining capacity, including one oversize byte.
            // The buffer must never reallocate after receiving secret data.
            let available = chunk.len().min(HELPER_LIMIT + 1 - bytes.len());
            match output.read(&mut chunk[..available]) {
                Ok(0) => eof = true,
                Ok(n) => {
                    bytes.extend_from_slice(&chunk[..n]);
                    if bytes.len() > HELPER_LIMIT {
                        return Err(Error::Identity("helper_oversize"));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                Err(e) => return Err(e.into()),
            }
            if status.is_none() {
                status = child.try_wait()?;
            }
            if let (true, Some(status)) = (eof, status) {
                if matches!(kind, HelperKind::Ordinary) && !status.success() && bytes.is_empty() {
                    return Err(Error::Identity("keychain_failed"));
                }
                return Ok((bytes, status));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    })();
    if result.is_err() {
        if !matches!(kind, HelperKind::Ordinary)
            && let Ok(Some(status)) = child.try_wait()
        {
            if status.code() == Some(124) {
                result = Err(Error::Timeout);
            } else if status.code().is_none() {
                result = Err(Error::Identity(if matches!(kind, HelperKind::Purge) {
                    "keychain_purge_interrupted"
                } else {
                    "keychain_authorize_interrupted"
                }));
            }
        }
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}

fn authorization_response(
    bytes: &[u8],
    status: std::process::ExitStatus,
    kind: HelperKind,
) -> Result<()> {
    if status.code() == Some(124) {
        return Err(Error::Timeout);
    }
    if status.code().is_none() {
        return Err(Error::Identity("keychain_authorize_interrupted"));
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Success {
        version: u8,
        ok: bool,
        result: Empty,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Failure {
        version: u8,
        ok: bool,
        error: String,
        purpose: String,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Response {
        Success(Success),
        Failure(Failure),
    }
    let r: Response =
        serde_json::from_slice(bytes).map_err(|_| Error::Identity("invalid_helper_response"))?;
    let r = match r {
        Response::Success(r) => {
            let _ = r.result;
            return if r.version == 1 && r.ok && status.success() {
                Ok(())
            } else {
                Err(Error::Identity("invalid_helper_response"))
            };
        }
        Response::Failure(r) if r.version == 1 && !r.ok && !status.success() => r,
        _ => return Err(Error::Identity("invalid_helper_response")),
    };
    let purpose = match r.purpose.as_str() {
        "nostr" => "nostr",
        "sqlcipher" => "sqlcipher",
        "provider" => "provider",
        _ => return Err(Error::Identity("invalid_helper_response")),
    };
    let verify = matches!(kind, HelperKind::Verify);
    // Every user-facing value is a closed static label, never provider text.
    let label = match (verify, Some(r.error.as_str())) {
        (false, Some("interaction_not_allowed")) => "keychain_authorize_interaction_not_allowed",
        (false, Some("authentication_failed")) => "keychain_authorize_authentication_failed",
        (false, Some("user_cancelled")) => "keychain_authorize_user_cancelled",
        (false, Some("missing")) => "keychain_authorize_missing",
        (false, Some("uninitialized")) => "keychain_authorize_uninitialized",
        (false, Some("keychain_locked")) => "keychain_authorize_keychain_locked",
        (false, Some("ambiguous")) => "keychain_authorize_ambiguous",
        (false, Some("malformed")) => "keychain_authorize_malformed",
        (false, Some("backend_failure")) => "keychain_authorize_backend_failure",
        (true, Some("interaction_not_allowed")) => "keychain_verify_interaction_not_allowed",
        (true, Some("authentication_failed")) => "keychain_verify_authentication_failed",
        (true, Some("user_cancelled")) => "keychain_verify_user_cancelled",
        (true, Some("missing")) => "keychain_verify_missing",
        (true, Some("uninitialized")) => "keychain_verify_uninitialized",
        (true, Some("keychain_locked")) => "keychain_verify_keychain_locked",
        (true, Some("ambiguous")) => "keychain_verify_ambiguous",
        (true, Some("malformed")) => "keychain_verify_malformed",
        (true, Some("backend_failure")) => "keychain_verify_backend_failure",
        _ => return Err(Error::Identity("invalid_helper_response")),
    };
    eprintln!("marmish: keychain purpose={purpose}");
    if Some(r.error.as_str()) == Some("keychain_locked") {
        eprintln!("Unlock the default Keychain explicitly, then rerun keychain-authorize.");
    }
    Err(Error::Identity(label))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::os::unix::fs::{PermissionsExt, symlink};
    #[derive(Default)]
    struct Fake {
        values: HashMap<(String, String), [u8; 32]>,
        creates: usize,
        fail_at: Option<usize>,
        probe_error: Option<&'static str>,
    }
    impl Provider for Fake {
        fn probe(&mut self) -> Result<()> {
            match self.probe_error {
                Some(e) => Err(Error::Identity(e)),
                None => Ok(()),
            }
        }
        fn load(&mut self, p: &str, id: &str) -> Result<Zeroizing<[u8; 32]>> {
            self.values
                .get(&(p.into(), id.into()))
                .copied()
                .map(Zeroizing::new)
                .ok_or(Error::Identity("missing"))
        }
        fn create(&mut self, p: &str, id: &str, secret: &[u8; 32]) -> Result<()> {
            self.creates += 1;
            if self.fail_at == Some(self.creates) {
                return Err(Error::Identity("locked_or_denied"));
            }
            if self.values.insert((p.into(), id.into()), *secret).is_some() {
                return Err(Error::Identity("exists"));
            }
            Ok(())
        }
    }
    struct Fixture {
        base: tempfile::TempDir,
        runtime: Option<PathBuf>,
    }
    impl Fixture {
        fn new() -> Self {
            let base = tempfile::tempdir().unwrap();
            fs::set_permissions(base.path(), fs::Permissions::from_mode(0o700)).unwrap();
            Self {
                base,
                runtime: None,
            }
        }
        fn lease(&self, name: &str) -> ProfileLease {
            ProfileLease::acquire(self.base.path(), name).unwrap()
        }
        fn remember(&mut self, p: &ProfileLease) {
            self.runtime = Some(p.runtime.clone());
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Some(p) = &self.runtime {
                let _ = fs::remove_dir_all(p);
            }
        }
    }
    #[test]
    fn dropping_owner_releases_lock_even_with_an_inherited_descriptor() {
        let f = Fixture::new();
        let lease = f.lease("alice");
        // A duplicated descriptor shares the open-file description, as does
        // a descriptor briefly inherited by a concurrent fork before exec.
        let inherited = lease._lock.try_clone().unwrap();
        drop(lease);
        let replacement = f.lease("alice");
        assert!(matches!(
            ProfileLease::acquire(f.base.path(), "alice"),
            Err(Error::Identity("profile_in_use"))
        ));
        drop(inherited);
        assert!(matches!(
            ProfileLease::acquire(f.base.path(), "alice"),
            Err(Error::Identity("profile_in_use"))
        ));
        drop(replacement);
        let _next = f.lease("alice");
    }
    #[test]
    fn profile_lock_precedes_provider_and_socket_reader_needs_no_lock() {
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        let mut fake = Fake::default();
        let material = lease
            .prepare_with(BackendChoice::Keychain, &mut fake)
            .unwrap();
        f.remember(&lease);
        assert!(matches!(
            ProfileLease::acquire(f.base.path(), "alice"),
            Err(Error::Identity("profile_in_use"))
        ));
        assert_eq!(
            socket_path_for(f.base.path(), "alice").unwrap(),
            lease.socket_path()
        );
        assert!(lease.socket_path().as_os_str().as_encoded_bytes().len() < 104);
        assert_eq!(Some(material.public_key()), lease.public_key());
        assert_ne!(
            material.signer().secret_key().to_secret_bytes(),
            *material.sqlcipher_root()
        );
        let before = *material.sqlcipher_root();
        let public = material.public_key();
        drop(material);
        drop(lease);
        let mut lease = f.lease("alice");
        let material = lease.prepare_with(BackendChoice::Auto, &mut fake).unwrap();
        assert_eq!(material.public_key(), public);
        assert_eq!(*material.sqlcipher_root(), before);
        assert_eq!(fake.creates, 2);
    }
    #[test]
    fn interrupted_initialization_resumes_exact_references() {
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        let mut fake = Fake {
            fail_at: Some(2),
            ..Fake::default()
        };
        assert!(matches!(
            lease.prepare_with(BackendChoice::Keychain, &mut fake),
            Err(Error::Identity("locked_or_denied"))
        ));
        let original = lease.manifest.as_ref().unwrap().nostr_ref.clone();
        let key = lease.public_key().unwrap();
        drop(lease);
        let mut lease = f.lease("alice");
        fake.fail_at = None;
        let loaded = lease
            .prepare_with(BackendChoice::Keychain, &mut fake)
            .unwrap();
        f.remember(&lease);
        assert_eq!(loaded.public_key(), key);
        assert_eq!(lease.manifest.as_ref().unwrap().nostr_ref, original);
        assert_eq!(fake.creates, 3);
    }
    #[test]
    fn embedded_creation_gates_precede_the_prompt() {
        let f = Fixture::new();
        let mut lease = f.lease("embedded");
        let before = tree(&lease.root);
        assert!(matches!(
            lease.prepare(
                BackendChoice::Embedded,
                Path::new("/unused"),
                Instant::now()
            ),
            Err(Error::Identity("embedded_foreground_required"))
        ));
        assert!(matches!(
            lease.prepare_embedded(EmbeddedTerminal::Foreground, |_| panic!(
                "unexpected prompt"
            )),
            Err(Error::Identity("embedded_vault_missing"))
        ));
        assert_eq!(tree(&lease.root), before);

        let sidecar = lease.root.join("mdk.db-wal");
        write_new(&sidecar, b"existing state").unwrap();
        let before = tree(&lease.root);
        assert!(matches!(
            lease.prepare_embedded(EmbeddedTerminal::Setup, |_| panic!("unexpected prompt")),
            Err(Error::Identity("embedded_profile_not_pristine"))
        ));
        assert_eq!(tree(&lease.root), before);
        fs::remove_file(sidecar).unwrap();

        let vault = lease.root.join(embedded_vault::FILE_NAME);
        write_new(&vault, b"orphaned vault").unwrap();
        let before = tree(&lease.root);
        assert!(matches!(
            lease.prepare(BackendChoice::Auto, Path::new("/unused"), Instant::now()),
            Err(Error::Identity("embedded_manifest_required"))
        ));
        assert!(matches!(
            lease.prepare_embedded(EmbeddedTerminal::Setup, |_| panic!("unexpected prompt")),
            Err(Error::Identity("embedded_manifest_required"))
        ));
        assert_eq!(tree(&lease.root), before);
    }
    #[tokio::test]
    async fn embedded_retry_reuses_credentials_on_both_sides_of_identity_publication() {
        tokio::task::spawn_blocking(|| {
            let passphrase = || Zeroizing::new(b"fixture passphrase".to_vec());
            let mut f = Fixture::new();
            let mut lease = f.lease("embedded");
            lease.initialize_manifest(Backend::Embedded).unwrap();
            let m = lease.manifest.as_ref().unwrap();
            let transaction = m.transaction.clone();
            let created = embedded_vault::unlock(
                &lease.root,
                embedded_vault::Binding {
                    profile_id: &m.profile_id,
                    transaction: &m.transaction,
                    nostr_ref: &m.nostr_ref,
                    sqlcipher_ref: &m.sqlcipher_ref,
                },
                passphrase(),
                Some(embedded_vault::Credentials {
                    nostr: random_credential("nostr").unwrap(),
                    sqlcipher: random_credential("sqlcipher").unwrap(),
                }),
            )
            .unwrap();
            drop(lease);

            let mut lease = f.lease("embedded");
            let before = tree(&lease.root);
            assert!(lease.public_key().is_none());
            assert!(matches!(
                lease.prepare_embedded(EmbeddedTerminal::Setup, |confirm| {
                    assert!(!confirm);
                    Ok(Zeroizing::new(b"wrong passphrase".to_vec()))
                }),
                Err(Error::Identity("embedded_unlock_failed"))
            ));
            assert_eq!(tree(&lease.root), before);
            assert!(matches!(
                lease.prepare_with_terminal(
                    BackendChoice::File,
                    Path::new("/unused"),
                    Instant::now(),
                    Some(EmbeddedTerminal::Setup),
                ),
                Err(Error::Identity("backend_mismatch"))
            ));
            let material = lease
                .prepare_embedded(EmbeddedTerminal::Setup, |confirm| {
                    assert!(!confirm);
                    Ok(passphrase())
                })
                .unwrap();
            f.remember(&lease);
            assert_eq!(
                material.signer().secret_key().to_secret_bytes(),
                *created.nostr
            );
            assert_eq!(material.sqlcipher_root(), &*created.sqlcipher);
            assert_eq!(lease.manifest.as_ref().unwrap().transaction, transaction);
            assert_eq!(lease.public_key(), Some(material.public_key()));
            let public = material.public_key();
            drop(material);
            drop(lease);

            // Reopen without mark_ready to model interruption after the
            // authoritative npub was committed and before database binding.
            let mut lease = f.lease("embedded");
            assert!(!lease.setup_snapshot().ready);
            assert_eq!(lease.public_key(), Some(public));
            let before = tree(&lease.root);
            let material = lease
                .prepare_embedded(EmbeddedTerminal::Foreground, |confirm| {
                    assert!(!confirm);
                    Ok(passphrase())
                })
                .unwrap();
            assert_eq!(material.public_key(), public);
            assert_eq!(material.sqlcipher_root(), &*created.sqlcipher);
            assert_eq!(tree(&lease.root), before);
            drop(material);

            let vault = lease.root.join(embedded_vault::FILE_NAME);
            fs::write(&vault, b"invalid keyring").unwrap();
            let before = tree(&lease.root);
            assert!(matches!(
                lease.prepare_embedded(EmbeddedTerminal::Setup, |confirm| {
                    assert!(!confirm);
                    Ok(passphrase())
                }),
                Err(Error::Identity("embedded_invalid_keyring"))
            ));
            assert_eq!(tree(&lease.root), before);

            fs::remove_file(vault).unwrap();
            let before = tree(&lease.root);
            assert!(matches!(
                lease.prepare_embedded(EmbeddedTerminal::Setup, |_| panic!("unexpected prompt")),
                Err(Error::Identity("embedded_vault_missing"))
            ));
            assert_eq!(tree(&lease.root), before);
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn embedded_publish_rename_failure_leaves_no_npub_or_runtime_binding() {
        tokio::task::spawn_blocking(|| {
            let f = Fixture::new();
            let mut lease = f.lease("embedded");
            lease.initialize_manifest(Backend::Embedded).unwrap();
            let manifest = lease.root.join("profile.json");
            let unbound = fs::read(&manifest).unwrap();
            let result = lease.prepare_embedded(EmbeddedTerminal::Setup, |confirm| {
                assert!(confirm);
                assert!(matches!(
                    ProfileLease::acquire(f.base.path(), "embedded"),
                    Err(Error::Identity("profile_in_use"))
                ));
                // A real filesystem blocker on the manifest rename. The
                // independent vault write can still finish normally.
                fs::remove_file(&manifest).unwrap();
                fs::create_dir(&manifest).unwrap();
                Ok(Zeroizing::new(b"fixture passphrase".to_vec()))
            });
            assert!(matches!(
                result,
                Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::IsADirectory
            ));
            assert!(embedded_vault::exists(&lease.root).unwrap());
            assert!(manifest.is_dir());
            assert!(lease.public_key().is_none());
            assert!(!lease.setup_snapshot().ready);
            assert!(!lease.runtime.exists());
            assert!(!lease.mdk_database().exists());
            assert!(!lease.journal_database().exists());
            assert!(fs::read_dir(&lease.root).unwrap().all(|entry| {
                !entry
                    .unwrap()
                    .file_name()
                    .as_encoded_bytes()
                    .starts_with(b".init-")
            }));
            fs::remove_dir(&manifest).unwrap();
            write_new(&manifest, &unbound).unwrap();
            drop(lease);

            let lease = f.lease("embedded");
            assert_eq!(fs::read(manifest).unwrap(), unbound);
            assert!(lease.public_key().is_none());
            assert!(!lease.setup_snapshot().ready);
        })
        .await
        .unwrap();
    }
    #[test]
    fn ready_missing_key_never_regenerates_or_switches_backend() {
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        let mut fake = Fake::default();
        let material = lease
            .prepare_with(BackendChoice::Keychain, &mut fake)
            .unwrap();
        f.remember(&lease);
        drop(material);
        lease.manifest.as_mut().unwrap().phase = Phase::Ready;
        atomic_json(
            &lease.root.join("profile.json"),
            lease.manifest.as_ref().unwrap(),
        )
        .unwrap();
        fake.values.clear();
        assert!(matches!(
            lease.prepare_with(BackendChoice::Auto, &mut fake),
            Err(Error::Identity("missing"))
        ));
        assert_eq!(fake.creates, 2);
        assert!(!lease.root.join("keys").exists());
    }
    #[test]
    fn only_unavailable_can_select_files() {
        for category in [
            "locked_or_denied",
            "ambiguous",
            "uninitialized",
            "keychain_failed",
        ] {
            let f = Fixture::new();
            let mut lease = f.lease("alice");
            let mut fake = Fake {
                probe_error: Some(category),
                ..Fake::default()
            };
            assert!(lease.prepare_with(BackendChoice::Auto, &mut fake).is_err());
            assert!(!lease.root.join("profile.json").exists());
        }
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        let mut fake = Fake {
            probe_error: Some("unavailable"),
            ..Fake::default()
        };
        let material = lease.prepare_with(BackendChoice::Auto, &mut fake).unwrap();
        f.remember(&lease);
        assert!(lease.root.join("keys").is_dir());
        assert_eq!(fake.creates, 0);
        let public = material.public_key();
        drop(lease);
        let mut lease = f.lease("alice");
        assert_eq!(
            lease
                .prepare_with(BackendChoice::Auto, &mut Fake::default())
                .unwrap()
                .public_key(),
            public
        );
    }
    #[test]
    fn names_paths_permissions_and_manifest_are_strict() {
        let f = Fixture::new();
        for name in ["", "../bob", "a/b", "雪", "."] {
            assert!(ProfileLease::acquire(f.base.path(), name).is_err());
        }
        let target = f.base.path().join("target");
        private_dir(&target).unwrap();
        symlink(&target, f.base.path().join("alice")).unwrap();
        assert!(ProfileLease::acquire(f.base.path(), "alice").is_err());
        fs::remove_file(f.base.path().join("alice")).unwrap();
        let lease = f.lease("alice");
        drop(lease);
        let path = f.base.path().join("alice/profile.json");
        write_new(&path, b"{\"format\":2,\"format\":2}").unwrap();
        assert!(ProfileLease::acquire(f.base.path(), "alice").is_err());
        fs::remove_file(&path).unwrap();
        let lock = f.base.path().join("alice/owner.lock");
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(ProfileLease::acquire(f.base.path(), "alice").is_err());
    }
    #[test]
    fn file_secrets_reject_links_corruption_and_wrong_identity() {
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        let mut fake = Fake::default();
        drop(lease.prepare_with(BackendChoice::File, &mut fake).unwrap());
        f.remember(&lease);
        let m = lease.manifest.as_ref().unwrap();
        let path = lease
            .root
            .join("keys")
            .join(format!("nostr-{}", m.nostr_ref));
        fs::write(&path, [0u8; 32]).unwrap();
        assert!(matches!(
            lease.prepare_with(BackendChoice::File, &mut fake),
            Err(Error::Identity("invalid_nostr_key"))
        ));
        fs::remove_file(&path).unwrap();
        symlink("/dev/null", &path).unwrap();
        assert!(lease.prepare_with(BackendChoice::File, &mut fake).is_err());
    }
    #[test]
    fn helper_absolute_path_and_deadline_are_enforced() {
        assert!(matches!(
            helper_exchange(
                Path::new("relative"),
                b"{}",
                Instant::now() + Duration::from_secs(1)
            ),
            Err(Error::Identity("invalid_helper"))
        ));
        assert!(matches!(
            helper_exchange(Path::new("/unused"), b"{}", Instant::now()),
            Err(Error::Timeout)
        ));
    }
    #[test]
    fn native_helper_timeout_and_oversize_are_bounded() {
        let f = Fixture::new();
        let timeout_helper = f.base.path().join("timeout-helper");
        // write_new closes each file before that helper is spawned.
        write_new(
            &timeout_helper,
            b"#!/bin/sh\n/bin/cat >/dev/null\nexec /bin/sleep 10\n",
        )
        .unwrap();
        fs::set_permissions(&timeout_helper, fs::Permissions::from_mode(0o700)).unwrap();
        let start = Instant::now();
        let result = helper_exchange(&timeout_helper, b"{}", start + Duration::from_millis(60));
        assert!(
            matches!(result, Err(Error::Timeout)),
            "{result:?} after {:?}",
            start.elapsed()
        );
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{result:?} after {:?}",
            start.elapsed()
        );
        let oversize_helper = f.base.path().join("oversize-helper");
        write_new(
            &oversize_helper,
            b"#!/bin/sh\n/bin/cat >/dev/null\nexec /usr/bin/head -c 9000 /dev/zero\n",
        )
        .unwrap();
        fs::set_permissions(&oversize_helper, fs::Permissions::from_mode(0o700)).unwrap();
        let start = Instant::now();
        let result = helper_exchange(&oversize_helper, b"{}", start + Duration::from_secs(2));
        assert!(
            matches!(result, Err(Error::Identity("helper_oversize"))),
            "{result:?} after {:?}",
            start.elapsed()
        );
    }
    #[test]
    fn named_profiles_have_independent_keys_roots_and_slots() {
        let mut first = Fixture::new();
        let mut second = Fixture::new();
        let mut a = first.lease("alice");
        let mut b = second.lease("bob");
        let mut provider = Fake::default();
        let one = a
            .prepare_with(BackendChoice::Keychain, &mut provider)
            .unwrap();
        let two = b
            .prepare_with(BackendChoice::Keychain, &mut provider)
            .unwrap();
        first.remember(&a);
        second.remember(&b);
        assert_ne!(one.public_key(), two.public_key());
        assert_ne!(one.sqlcipher_root(), two.sqlcipher_root());
        assert_ne!(one.device_slot(), two.device_slot());
        assert_ne!(a.profile_id(), b.profile_id());
        assert_eq!(provider.creates, 4);
    }
    #[test]
    fn hardlinked_secrets_and_manifests_are_rejected() {
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        drop(
            lease
                .prepare_with(BackendChoice::File, &mut Fake::default())
                .unwrap(),
        );
        f.remember(&lease);
        let secret = lease.root.join("keys").join(format!(
            "sqlcipher-{}",
            lease.manifest.as_ref().unwrap().sqlcipher_ref
        ));
        let alias = f.base.path().join("secret-alias");
        fs::hard_link(&secret, &alias).unwrap();
        assert!(matches!(
            lease.prepare_with(BackendChoice::File, &mut Fake::default()),
            Err(Error::Identity("unsafe_profile_file"))
        ));
        fs::remove_file(alias).unwrap();
        let manifest = lease.root.join("profile.json");
        fs::hard_link(&manifest, f.base.path().join("manifest-alias")).unwrap();
        drop(lease);
        assert!(matches!(
            ProfileLease::acquire(f.base.path(), "alice"),
            Err(Error::Identity("unsafe_profile_file"))
        ));
    }
    #[test]
    fn provider_readback_must_match_created_secret() {
        struct Conflicting {
            created: bool,
        }
        impl Provider for Conflicting {
            fn probe(&mut self) -> Result<()> {
                Ok(())
            }
            fn load(&mut self, _: &str, _: &str) -> Result<Zeroizing<[u8; 32]>> {
                if self.created {
                    Ok(Zeroizing::new([3; 32]))
                } else {
                    Err(Error::Identity("missing"))
                }
            }
            fn create(&mut self, _: &str, _: &str, _: &[u8; 32]) -> Result<()> {
                self.created = true;
                Err(Error::Identity("exists"))
            }
        }
        assert!(matches!(
            load_or_create(
                &mut Conflicting { created: false },
                "nostr",
                &"a".repeat(64),
                true
            ),
            Err(Error::Identity("key_readback_mismatch"))
        ));
    }
    #[test]
    fn explicit_runtime_cleanup_rejects_unknown_files_then_allows_reopen() {
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        drop(
            lease
                .prepare_with(BackendChoice::File, &mut Fake::default())
                .unwrap(),
        );
        f.remember(&lease);
        let extra = lease.runtime.join("extra");
        write_new(&extra, b"do not delete").unwrap();
        assert!(matches!(
            lease.cleanup_runtime(),
            Err(Error::Identity("unexpected_runtime_file"))
        ));
        assert!(lease.runtime.join("binding.json").exists());
        fs::remove_file(extra).unwrap();
        let listener = std::os::unix::net::UnixListener::bind(lease.socket_path()).unwrap();
        fs::set_permissions(lease.socket_path(), fs::Permissions::from_mode(0o600)).unwrap();
        drop(listener);
        lease.cleanup_runtime().unwrap();
        assert!(!lease.runtime.exists());
        drop(
            lease
                .prepare_with(BackendChoice::File, &mut Fake::default())
                .unwrap(),
        );
        assert!(lease.runtime.join("binding.json").exists());
    }
    #[test]
    fn persisted_public_identity_prevents_regeneration_during_recovery() {
        let f = Fixture::new();
        let mut lease = f.lease("alice");
        let mut fake = Fake {
            fail_at: Some(2),
            ..Fake::default()
        };
        assert!(
            lease
                .prepare_with(BackendChoice::Keychain, &mut fake)
                .is_err()
        );
        assert!(lease.public_key().is_some());
        fake.values.clear();
        fake.fail_at = None;
        assert!(matches!(
            lease.prepare_with(BackendChoice::Keychain, &mut fake),
            Err(Error::Identity("missing"))
        ));
        assert_eq!(fake.creates, 2);
    }
    #[test]
    fn native_helper_accepts_exact_limit_without_reallocation_and_rejects_next_byte() {
        let f = Fixture::new();
        let helper = f.base.path().join("fake");
        // Keep stdin open until the parent finishes writing the request.
        write_new(
            &helper,
            b"#!/bin/sh\n/bin/cat >/dev/null && exec head -c 8192 /dev/zero\n",
        )
        .unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
        let response =
            helper_exchange(&helper, b"{}", Instant::now() + Duration::from_secs(2)).unwrap();
        assert_eq!(response.len(), HELPER_LIMIT);
        assert_eq!(response.capacity(), HELPER_LIMIT + 1);
        assert!(response.iter().all(|b| *b == 0));
        fs::write(
            &helper,
            b"#!/bin/sh\n/bin/cat >/dev/null && exec head -c 8193 /dev/zero\n",
        )
        .unwrap();
        assert!(matches!(
            helper_exchange(&helper, b"{}", Instant::now() + Duration::from_secs(2)),
            Err(Error::Identity("helper_oversize"))
        ));
    }
    #[test]
    fn oversized_helper_request_is_rejected_before_process_launch() {
        let provider = NativeProvider {
            helper: Path::new("/unused"),
            deadline: Instant::now() + Duration::from_secs(1),
        };
        assert!(matches!(
            provider.call(
                "create",
                Some("nostr"),
                Some(&"a".repeat(HELPER_LIMIT)),
                Some(&[1; 32])
            ),
            Err(Error::Identity("invalid_helper_request"))
        ));
    }
    fn tree(path: &Path) -> Vec<(PathBuf, u32, Vec<u8>)> {
        fn visit(path: &Path, out: &mut Vec<(PathBuf, u32, Vec<u8>)>) {
            let metadata = fs::symlink_metadata(path).unwrap();
            out.push((
                path.to_owned(),
                metadata.mode(),
                if metadata.is_file() {
                    fs::read(path).unwrap()
                } else {
                    Vec::new()
                },
            ));
            if metadata.is_dir() {
                let mut paths = fs::read_dir(path)
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .collect::<Vec<_>>();
                paths.sort();
                for path in paths {
                    visit(&path, out);
                }
            }
        }
        let mut out = Vec::new();
        visit(path, &mut out);
        out
    }
    #[test]
    fn authorization_existing_only_never_creates_or_rewrites_profile() {
        let mut f = Fixture::new();
        let before = tree(f.base.path());
        assert!(ProfileLease::acquire_existing(f.base.path(), "absent").is_err());
        assert_eq!(tree(f.base.path()), before);
        drop(f.lease("no-manifest"));
        let before = tree(f.base.path());
        assert!(matches!(
            ProfileLease::acquire_existing(f.base.path(), "no-manifest"),
            Err(Error::Identity("missing_manifest"))
        ));
        assert_eq!(tree(f.base.path()), before);
        let mut lease = f.lease("alice");
        let before = tree(f.base.path());
        assert!(matches!(
            ProfileLease::acquire_existing(f.base.path(), "alice"),
            Err(Error::Identity("profile_in_use"))
        ));
        assert_eq!(tree(f.base.path()), before);
        lease
            .prepare_with(BackendChoice::Keychain, &mut Fake::default())
            .unwrap();
        f.remember(&lease);
        lease.manifest.as_mut().unwrap().phase = Phase::Ready;
        atomic_json(
            &lease.root.join("profile.json"),
            lease.manifest.as_ref().unwrap(),
        )
        .unwrap();
        let root = lease.root.clone();
        drop(lease);
        let before = tree(f.base.path());
        let existing = ProfileLease::acquire_existing(f.base.path(), "alice").unwrap();
        let request: serde_json::Value =
            serde_json::from_slice(&existing.authorization_request().unwrap()).unwrap();
        assert_eq!(
            request["nostr"]["id"],
            existing.manifest.as_ref().unwrap().nostr_ref
        );
        assert_eq!(
            request["sqlcipher"]["id"],
            existing.manifest.as_ref().unwrap().sqlcipher_ref
        );
        drop(existing);
        assert_eq!(tree(f.base.path()), before);
        for (phase, backend, expected) in [
            (Phase::Initializing, Backend::Keychain, "profile_not_ready"),
            (Phase::Ready, Backend::Files, "keychain_profile_required"),
        ] {
            let mut manifest = read_manifest(&root.join("profile.json")).unwrap().unwrap();
            manifest.phase = phase;
            manifest.backend = backend;
            atomic_json(&root.join("profile.json"), &manifest).unwrap();
            let before = tree(f.base.path());
            assert!(
                matches!(ProfileLease::acquire_existing(f.base.path(), "alice"),Err(Error::Identity(label)) if label == expected)
            );
            assert_eq!(tree(f.base.path()), before);
        }
        fs::set_permissions(root.join("owner.lock"), fs::Permissions::from_mode(0o644)).unwrap();
        let before = tree(f.base.path());
        assert!(matches!(
            ProfileLease::acquire_existing(f.base.path(), "alice"),
            Err(Error::Identity("unsafe_profile_file"))
        ));
        assert_eq!(tree(f.base.path()), before);
    }
    #[test]
    fn authorization_response_requires_closed_schema_and_matching_exit() {
        use std::os::unix::process::ExitStatusExt;
        let ok = std::process::ExitStatus::from_raw(0);
        let fail = std::process::ExitStatus::from_raw(256);
        let success = br#"{"version":1,"ok":true,"result":{}}"#;
        assert!(authorization_response(success, ok, HelperKind::Authorize).is_ok());
        assert!(authorization_response(success, fail, HelperKind::Authorize).is_err());
        for bytes in [
            br#"{"version":1,"ok":true,"result":{},"error":null}"#.as_slice(),
            br#"{"version":1,"ok":true,"result":{"secret":"secret"}}"#,
            br#"{"version":1,"ok":true,"ok":true,"result":{}}"#,
            br#"{"version":1,"ok":false,"error":"raw-provider-message","purpose":"provider"}"#,
            br#"{"version":1,"ok":false,"error":"missing","purpose":"arbitrary-secret"}"#,
            br#"{"version":1,"ok":false,"error":"missing","purpose":"nostr","ui":true}"#,
        ] {
            assert!(matches!(
                authorization_response(bytes, fail, HelperKind::Authorize),
                Err(Error::Identity("invalid_helper_response"))
            ));
        }
        let denied =
            br#"{"version":1,"ok":false,"error":"interaction_not_allowed","purpose":"nostr"}"#;
        assert!(matches!(
            authorization_response(denied, fail, HelperKind::Verify),
            Err(Error::Identity("keychain_verify_interaction_not_allowed"))
        ));
        assert!(matches!(
            authorization_response(
                b"",
                std::process::ExitStatus::from_raw(124 << 8),
                HelperKind::Authorize
            ),
            Err(Error::Timeout)
        ));
        assert!(matches!(
            authorization_response(
                b"",
                std::process::ExitStatus::from_raw(libc::SIGTERM),
                HelperKind::Authorize
            ),
            Err(Error::Identity("keychain_authorize_interrupted"))
        ));
    }
    fn helper_fixture(root: &Path, body: &str) -> PathBuf {
        let path = root.join("helper");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path
    }
    #[test]
    fn authorization_fresh_process_sequence_uses_identical_frozen_refs_and_stops_on_failure() {
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        lease
            .prepare_with(BackendChoice::Keychain, &mut Fake::default())
            .unwrap();
        f.remember(&lease);
        lease.manifest.as_mut().unwrap().phase = Phase::Ready;
        atomic_json(
            &lease.root.join("profile.json"),
            lease.manifest.as_ref().unwrap(),
        )
        .unwrap();
        let scripts = Fixture::new();
        let trace = scripts.base.path().join("trace");
        let helper = helper_fixture(
            scripts.base.path(),
            &format!(
                r#"IFS= read -r request
printf '%s\n%s\n' "$1" "$request" >> '{}'
printf '%s' '{{"version":1,"ok":true,"result":{{}}}}'"#,
                trace.display()
            ),
        );
        lease
            .authorize_keychain(&helper, Instant::now(), &AtomicBool::new(false))
            .unwrap();
        let trace_text = fs::read_to_string(&trace).unwrap();
        let lines = trace_text.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "_vault-authorize");
        assert_eq!(lines[2], "_vault-verify-authorization");
        assert_eq!(lines[1], lines[3]);
        fs::remove_file(&trace).unwrap();
        helper_fixture(
            scripts.base.path(),
            &format!(
                r#"IFS= read -r request
printf '%s\n' "$1" >> '{}'
printf '%s' '{{"version":1,"ok":false,"error":"missing","purpose":"nostr"}}'
exit 1"#,
                trace.display()
            ),
        );
        assert!(matches!(
            lease.authorize_keychain(&helper, Instant::now(), &AtomicBool::new(false)),
            Err(Error::Identity("keychain_authorize_missing"))
        ));
        assert_eq!(fs::read_to_string(trace).unwrap(), "_vault-authorize\n");
    }
    #[test]
    fn authorization_cancel_and_timeout_reap_real_owned_child() {
        let scripts = Fixture::new();
        let pid_path = scripts.base.path().join("pid");
        let helper = helper_fixture(
            scripts.base.path(),
            &format!(
                "printf '%s' $$ > '{}'\nexec /bin/sleep 30",
                pid_path.display()
            ),
        );
        for cancelled in [false, true] {
            let cancel = Arc::new(AtomicBool::new(false));
            let signal = cancel.clone();
            let trigger = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(30));
                if cancelled {
                    signal.store(true, Ordering::SeqCst);
                }
            });
            let started = Instant::now();
            let result = controlled_helper_exchange(
                &helper,
                b"{}",
                started + Duration::from_millis(if cancelled { 1000 } else { 80 }),
                HelperKind::Authorize,
                Some(&cancel),
            );
            trigger.join().unwrap();
            if cancelled {
                assert!(matches!(
                    result,
                    Err(Error::Identity("keychain_authorize_interrupted"))
                ));
            } else {
                assert!(matches!(result, Err(Error::Timeout)));
            }
            assert!(started.elapsed() < Duration::from_secs(2));
            let pid = fs::read_to_string(&pid_path)
                .unwrap()
                .parse::<i32>()
                .unwrap();
            assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
        }
        // A consumed original interactive budget may not be renewed on entry.
        let mut f = Fixture::new();
        let mut lease = f.lease("alice");
        lease
            .prepare_with(BackendChoice::Keychain, &mut Fake::default())
            .unwrap();
        f.remember(&lease);
        lease.manifest.as_mut().unwrap().phase = Phase::Ready;
        atomic_json(
            &lease.root.join("profile.json"),
            lease.manifest.as_ref().unwrap(),
        )
        .unwrap();
        assert!(matches!(
            lease.authorize_keychain(
                &helper,
                Instant::now() - Duration::from_secs(106),
                &AtomicBool::new(false)
            ),
            Err(Error::Timeout)
        ));
    }
    #[test]
    fn authorization_owned_exchange_rejects_oversize_and_interrupted_children() {
        let scripts = Fixture::new();
        let helper = helper_fixture(
            scripts.base.path(),
            "IFS= read -r request
i=0; while [ $i -lt 9000 ]; do printf x; i=$((i + 1)); done",
        );
        assert!(matches!(
            controlled_helper_exchange(
                &helper,
                b"{}",
                Instant::now() + Duration::from_secs(2),
                HelperKind::Authorize,
                None
            ),
            Err(Error::Identity("helper_oversize"))
        ));
        // Consume the request before exiting so this tests signal reporting,
        // rather than racing the parent's initial write with a closed pipe.
        helper_fixture(scripts.base.path(), "IFS= read -r request\nkill -TERM $$");
        let result = controlled_helper_exchange(
            &helper,
            b"{}",
            Instant::now() + Duration::from_secs(2),
            HelperKind::Authorize,
            None,
        )
        .and_then(|(bytes, status)| authorization_response(&bytes, status, HelperKind::Authorize));
        assert!(
            matches!(
                result,
                Err(Error::Identity("keychain_authorize_interrupted"))
            ),
            "{result:?}"
        );
    }
}
