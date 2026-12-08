//! Offline qualification of an isolated Pending stage on the locked native engine.
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use cgka_traits::app_components::{
    AppComponentData, NOSTR_ROUTING_COMPONENT_ID, NostrRoutingV1,
    PRIVATE_USE_APP_COMPONENT_ID_START, decode_nostr_routing_v1, default_group_components,
    encode_nostr_routing_v1,
};
use cgka_traits::engine::{CreateGroupRequest, GroupEvent, KeyPackage, KeyPackageSource};
use cgka_traits::error::PeelerError;
use cgka_traits::group::ProtocolProfile;
use cgka_traits::group_context::GroupContextSnapshot;
use cgka_traits::ingest::{IngestOutcome, PeeledContent, PeeledMessage};
use cgka_traits::maintenance::{
    KeyPackageLifecycleState, MaintenanceRandom, SignedPublicationArtifact,
    TransportFanoutAttemptState, TransportFanoutTarget, WallClock,
};
use cgka_traits::message::{MessageState, StoredMessagePayload};
use cgka_traits::peeler::TransportPeeler;
use cgka_traits::storage::{GroupStorage, MessageStorage, StorageError};
use cgka_traits::transport::{EncryptedPayload, TransportEnvelope, TransportMessage};
use cgka_traits::{
    GroupId, MemberId, MessageId, Timestamp, TransportDelivery, TransportDeliveryPlane,
    TransportDeliverySource, TransportEndpoint,
};
use marmot_session::{
    AccountDeviceSession, AccountIdentityProofRequest, AccountIdentityProofSigner, IngestEffects,
    PublishWork, SessionConfig, key_package_metadata,
};
use nostr::event::{Event, EventBuilder, FinalizeEvent, Kind, Tag};
use nostr::key::Keys;
use nostr::types::Timestamp as NostrTimestamp;
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use storage_sqlite::{
    SqlCipherHardening, SqlCipherKey, SqliteAccountStorage, SqliteJournalMode,
    SqliteStorageOptions, SqliteSynchronous, open_hardened_sqlcipher,
};
use transport_nostr_adapter::NostrKeyPackagePublication;
use transport_nostr_peeler::{NostrMlsPeeler, NostrTransportEvent, SdkSigner, gift_wrap_rumor};

const RELAY: &str = "wss://peer-probe.invalid/";
const SLOT: &str = "peer-probe-slot";
const DESCRIPTION: &str = "marmish-peer/1 peer transport";
const MAX_CLOSED_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ARTIFACT_BYTES: usize = 64 * 1024;
const FUTURE_SKEW_SECS: u64 = 5 * 60;
const MIN_REFRESH_SECS: u64 = 6 * 24 * 60 * 60;
const MAX_REFRESH_SECS: u64 = 7 * 24 * 60 * 60;

fn now() -> Timestamp {
    Timestamp(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
}

struct FixedClock(Timestamp);
impl WallClock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }

    fn now_ms(&self) -> u64 {
        self.0.0 * 1000
    }
}

struct FixedJitter;
impl MaintenanceRandom for FixedJitter {
    fn next_u64(&self) -> u64 {
        17
    }
}

// Match the pure MDK adapter signer steps without constructing a publisher.
struct ProofSigner(Arc<Keys>);
impl AccountIdentityProofSigner for ProofSigner {
    fn sign_account_identity_proof(
        &self,
        request: &AccountIdentityProofRequest,
    ) -> Result<[u8; 64], String> {
        if request.account_identity.as_slice() != self.0.public_key().to_bytes() {
            return Err("proof_account".into());
        }
        let event = request
            .proof_event()?
            .finalize(self.0.as_ref())
            .map_err(|_| "proof_sign".to_owned())?;
        request.signature_from_signed_event(event)
    }
}

fn private_directory(parent: &Path) -> tempfile::TempDir {
    tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)
        .unwrap()
}

#[derive(Debug, PartialEq, Eq)]
enum ProbeRefusal {
    OpenCopy,
    Key,
    KeyedSchema,
    JournalMode,
    NonDeleteJournalMode(String),
}

struct Stage {
    dir: tempfile::TempDir,
    key: SqlCipherKey,
    signer: Arc<Keys>,
}

impl Stage {
    fn new(parent: &Path, signer: Arc<Keys>) -> Self {
        let mut key = zeroize::Zeroizing::new([0; 32]);
        getrandom::fill(&mut *key).expect("random stage key");
        Self {
            dir: private_directory(parent),
            key: SqlCipherKey::raw(*key),
            signer,
        }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("stage.sqlite")
    }

    fn account(&self) -> MemberId {
        MemberId::new(self.signer.public_key().to_bytes().to_vec())
    }

    fn generation(&self) -> &Path {
        self.dir.path()
    }

    fn peeler(&self) -> NostrMlsPeeler {
        NostrMlsPeeler::new().with_welcome_signer_arc(self.signer.clone())
    }

    fn open(
        &self,
        at: Timestamp,
        peeler: impl TransportPeeler + 'static,
    ) -> (SqliteAccountStorage, AccountDeviceSession) {
        let storage = SqliteAccountStorage::open_encrypted_with_options(
            self.path(),
            &self.key,
            SqliteStorageOptions {
                journal_mode: SqliteJournalMode::Delete,
                synchronous: SqliteSynchronous::Full,
                ..Default::default()
            },
        )
        .expect("DELETE/FULL stage open");
        let config = SessionConfig::with_storage(
            storage.clone(),
            Duration::ZERO,
            self.account().as_slice().to_vec(),
            Box::new(peeler),
        )
        .protocol_profile(ProtocolProfile::Current)
        .account_identity_proof_signer(Arc::new(ProofSigner(self.signer.clone())))
        .supported_app_components(
            default_group_components()
                .into_iter()
                .chain([NOSTR_ROUTING_COMPONENT_ID]),
        )
        .maintenance_sources(Arc::new(FixedClock(at)), Arc::new(FixedJitter));
        let session = AccountDeviceSession::open(config).expect("Current session open");
        (storage, session)
    }

    fn close(&self, storage: SqliteAccountStorage, session: AccountDeviceSession) -> FileWitness {
        drop(session);
        storage.close().expect("explicit native close");
        drop(storage);
        FileWitness::closed(&self.path())
    }

    fn inspect_copy(
        &self,
        expected: &FileWitness,
        key: &SqlCipherKey,
    ) -> Result<String, ProbeRefusal> {
        expected.check(&self.path());
        let probe = private_directory(self.dir.path());
        let copy = probe.path().join("copy.sqlite");
        fs::copy(self.path(), &copy).unwrap();
        let copy_witness = FileWitness::closed(&copy);
        assert_eq!(
            copy_witness.hash, expected.hash,
            "probe must use exact bytes"
        );
        let result = (|| {
            let connection = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|_| ProbeRefusal::OpenCopy)?;
            open_hardened_sqlcipher(&connection, key, SqlCipherHardening::cipher_only())
                .map_err(|_| ProbeRefusal::Key)?;
            let _: u32 = connection
                .query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))
                .map_err(|_| ProbeRefusal::KeyedSchema)?;
            connection
                .pragma_query_value(None, "journal_mode", |r| r.get(0))
                .map_err(|_| ProbeRefusal::JournalMode)
        })();
        if matches!(result.as_deref(), Ok("wal")) {
            // A read-only opening of a WAL database can leave sidecars beside
            // the copy. This directory and every transient file here belong
            // only to the probe. The original is never opened.
            let descriptors = descriptor_targets();
            assert!(!descriptors.contains(&copy));
            for sidecar in sidecar_paths(&copy) {
                assert!(!descriptors.contains(&sidecar));
                match fs::remove_file(sidecar) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => panic!("probe sidecar cleanup: {}", error.kind()),
                }
            }
        }
        copy_witness.check(&copy);
        probe.close().expect("remove private read-only probe");
        expected.check(&self.path());
        result
    }

    fn require_delete(&self, witness: &FileWitness) -> Result<(), ProbeRefusal> {
        let mode = self.inspect_copy(witness, &self.key)?;
        match mode.as_str() {
            "delete" => Ok(()),
            _ => Err(ProbeRefusal::NonDeleteJournalMode(mode)),
        }
    }
}

#[derive(PartialEq, Eq)]
struct FileWitness {
    dev: u64,
    ino: u64,
    size: u64,
    hash: [u8; 32],
}

impl FileWitness {
    fn closed(path: &Path) -> Self {
        for sidecar in sidecar_paths(path) {
            assert!(!sidecar.exists(), "closed database sidecar");
        }
        assert!(
            !descriptor_targets().contains(path),
            "closed database descriptor"
        );
        Self::read(path).expect("bounded regular closed database")
    }

    fn read(path: &Path) -> Option<Self> {
        let metadata = fs::symlink_metadata(path).ok()?;
        let size = metadata.len();
        if !metadata.is_file() || size == 0 || size > MAX_CLOSED_BYTES {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        (bytes.len() as u64 == size).then(|| Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
            size,
            hash: digest(&bytes),
        })
    }

    fn check(&self, path: &Path) {
        assert!(&Self::closed(path) == self, "closed stage witness changed");
    }
}

fn sidecar_paths(path: &Path) -> [PathBuf; 3] {
    ["-wal", "-shm", "-journal"].map(|suffix| {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(suffix);
        PathBuf::from(sidecar)
    })
}

fn descriptor_targets() -> BTreeSet<PathBuf> {
    fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|fd| fs::read_link(fd.unwrap().path()).ok())
        .collect()
}

fn socket_targets() -> BTreeSet<PathBuf> {
    descriptor_targets()
        .into_iter()
        .filter(|p| p.as_os_str().as_encoded_bytes().starts_with(b"socket:["))
        .collect()
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn publication(stage: &Stage, package: &KeyPackage, at: Timestamp) -> SignedPublicationArtifact {
    let metadata =
        key_package_metadata(package).expect("Current package metadata and credential proof");
    assert_eq!(metadata.protocol_profile, ProtocolProfile::Current);
    assert_eq!(
        metadata.credential_identity_hex,
        hex::encode(stage.account().as_slice())
    );
    assert!(metadata.last_resort);
    assert!(
        (metadata.not_before..=metadata.not_after).contains(&at.0),
        "native package lifetime"
    );
    let dto = NostrKeyPackagePublication {
        client_name: None,
        account_id: stage.account(),
        key_package: package.clone(),
        key_package_slot_id: SLOT.into(),
        key_package_ref: metadata.key_package_ref_hex.clone(),
        mls_ciphersuite: format!("0x{:04x}", metadata.ciphersuite),
        mls_extensions: metadata
            .mls_extensions
            .iter()
            .map(|v| format!("0x{v:04x}"))
            .collect(),
        mls_proposals: metadata
            .mls_proposals
            .iter()
            .map(|v| format!("0x{v:04x}"))
            .collect(),
        app_components: metadata
            .app_components
            .iter()
            .filter(|v| **v >= PRIVATE_USE_APP_COMPONENT_ID_START)
            .map(|v| format!("0x{v:04x}"))
            .collect(),
        publish_endpoints: vec![TransportEndpoint(RELAY.into())],
    }
    .to_event_at(at.0)
    .expect("offline kind-30443 publication");
    let tags = dto
        .tags
        .into_iter()
        .map(Tag::parse)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let event = EventBuilder::new(Kind::Custom(30443), dto.content)
        .tags(tags)
        .custom_created_at(NostrTimestamp::from_secs(at.0))
        .finalize(stage.signer.as_ref())
        .unwrap();
    event
        .verify()
        .expect("signed package event ID and signature");
    assert_eq!(event.pubkey, stage.signer.public_key());
    assert_eq!(event.kind, Kind::Custom(30443));
    assert_eq!(event.created_at.as_secs(), at.0);
    assert!(
        event.created_at.as_secs() <= now().0 + FUTURE_SKEW_SECS,
        "native clock future skew"
    );
    for (tag, value) in [("d", SLOT), ("i", metadata.key_package_ref_hex.as_str())] {
        let values: Vec<_> = event
            .tags
            .iter()
            .filter(|t| t.as_slice()[0] == tag)
            .collect();
        assert_eq!(values.len(), 1, "fixture publication field");
        assert_eq!(values[0].as_slice(), [tag, value]);
    }
    assert!(STANDARD.decode(&event.content).unwrap() == package.bytes);
    let wire = NostrTransportEvent::from_nostr_event(&event).unwrap();
    SignedPublicationArtifact {
        id: MessageId::new(event.id.to_bytes().to_vec()),
        created_at: at,
        bytes: serde_json::to_vec(&wire).unwrap(),
    }
}

struct Provisioned {
    package: KeyPackage,
    lifecycle: KeyPackageLifecycleState,
    at: Timestamp,
}

impl Provisioned {
    fn new(stage: &Stage) -> Self {
        // Capture epoch seconds once for this case. Engine lifetime validation uses native time.
        let at = now();
        let (store, mut session) = stage.open(at, stage.peeler());
        let mut lifecycle = KeyPackageLifecycleState::slot_only(SLOT.into());
        let refresh = FixedJitter.sample_inclusive(MIN_REFRESH_SECS, MAX_REFRESH_SECS);
        let mut package = session
            .stage_key_package_replacement(
                &mut lifecycle,
                at,
                refresh,
                vec![TransportFanoutTarget {
                    endpoint: TransportEndpoint(RELAY.into()),
                    state: TransportFanoutAttemptState::Unattempted,
                    attempt_count: 0,
                    last_attempt_at: None,
                    failure_code: None,
                }],
            )
            .expect("stage exact nonhex slot and fanout");
        let artifact = publication(stage, &package, at);
        let pending = lifecycle.pending_replacement.as_mut().unwrap();
        pending.signed_event = Some(artifact.clone());
        session
            .put_key_package_lifecycle(&lifecycle)
            .expect("typed signed artifact write");
        package.source = Some(KeyPackageSource {
            event_id: artifact.id,
        });
        let proof = Self {
            package,
            lifecycle,
            at,
        };
        proof.verify(&session, None);
        let closed = stage.close(store, session);
        stage
            .require_delete(&closed)
            .expect("DELETE stage admission");
        let wrong_key = SqlCipherKey::raw([0; 32]);
        assert!(
            matches!(
                stage.inspect_copy(&closed, &wrong_key),
                Err(ProbeRefusal::Key | ProbeRefusal::KeyedSchema)
            ),
            "wrong key opened copy"
        );
        let (store, session) = stage.open(at, stage.peeler());
        proof.verify(&session, None);
        let reopened = stage.close(store, session);
        assert_eq!((reopened.dev, reopened.ino), (closed.dev, closed.ino));
        proof
    }

    fn verify(&self, session: &AccountDeviceSession, consumed_at: Option<Timestamp>) {
        let pending = self.lifecycle.pending_replacement.as_ref().unwrap();
        assert!(pending.key_package.bytes == self.package.bytes);
        assert!(
            pending.key_package_ref
                == hex::decode(
                    key_package_metadata(&self.package)
                        .unwrap()
                        .key_package_ref_hex
                )
                .unwrap()
        );
        let mut expected = self.lifecycle.clone();
        expected.pending_replacement.as_mut().unwrap().consumed_at = consumed_at;
        assert!(
            session.key_package_lifecycle().unwrap().as_ref() == Some(&expected),
            "exact typed lifecycle"
        );
        let bundles = session.durably_owned_key_packages().unwrap();
        assert_eq!(bundles.len(), 1, "sole last-resort private bundle");
        assert!(bundles[0].bytes == self.package.bytes);
        assert!(key_package_metadata(&bundles[0]).unwrap().last_resort);
        assert!(session.outbound_fanouts().unwrap().is_empty());
        assert!(session.tracked_outbound_welcome_ids().unwrap().is_empty());
    }

    fn event_id(&self) -> &MessageId {
        &self.package.source.as_ref().unwrap().event_id
    }
}

struct FoundingWelcome {
    group: GroupId,
    name: String,
    route: NostrRoutingV1,
    recipient: MemberId,
    founder: MemberId,
    package: KeyPackage,
    message: TransportMessage,
}

impl FoundingWelcome {
    async fn new(
        founder: &Stage,
        recipient: &Stage,
        provisioned: &Provisioned,
        coordinate: u8,
    ) -> Self {
        let (store, mut session) = founder.open(provisioned.at, founder.peeler());
        let name = format!("marmish/peer/1/{:032x}", coordinate);
        let route = NostrRoutingV1::new([coordinate; 32], vec![RELAY.into()]).unwrap();
        let package = provisioned.package.clone();
        let creation = session
            .create_group(CreateGroupRequest {
                name: name.clone(),
                description: DESCRIPTION.into(),
                members: vec![package.clone()],
                required_features: vec![],
                initial_admins: vec![founder.account()],
                app_components: vec![AppComponentData {
                    component_id: NOSTR_ROUTING_COMPONENT_ID,
                    data: encode_nostr_routing_v1(&route).unwrap(),
                }],
            })
            .await
            .expect("native Current founding");
        let [PublishWork::FoundingGroupCreated { welcomes }] = creation.effects.publish.as_slice()
        else {
            panic!("expected one native founding effect");
        };
        let [message] = welcomes.as_slice() else {
            panic!("expected one recipient Welcome");
        };
        assert!(
            matches!(&message.envelope, TransportEnvelope::Welcome { recipient: target } if target == &recipient.account())
        );
        founder.close(store, session);
        Self {
            group: creation.group_id,
            name,
            route,
            founder: founder.account(),
            recipient: recipient.account(),
            package,
            message: message.clone(),
        }
    }
}

#[derive(Clone)]
struct Candidate {
    envelope: TransportEnvelope,
    id: MessageId,
    hash: [u8; 32],
}

impl Candidate {
    fn new(message: &TransportMessage, recipient: &MemberId) -> Self {
        assert!(
            matches!(&message.envelope, TransportEnvelope::Welcome { recipient: target } if target == recipient)
        );
        Self {
            envelope: message.envelope.clone(),
            id: message.id.clone(),
            hash: digest(&message.payload),
        }
    }

    fn matches(&self, message: &TransportMessage) -> bool {
        self.envelope == message.envelope
            && self.id == message.id
            && self.hash == digest(&message.payload)
    }
}

struct ExactPeeler {
    candidate: Candidate,
    inner: NostrMlsPeeler,
}

#[async_trait]
impl TransportPeeler for ExactPeeler {
    async fn peel_welcome(&self, message: &TransportMessage) -> Result<PeeledMessage, PeelerError> {
        if self.candidate.envelope != message.envelope {
            return Err(PeelerError::WrongRecipient);
        }
        if !self.candidate.matches(message) {
            return Err(PeelerError::Malformed("unexpected candidate".into()));
        }
        self.inner.peel_welcome(message).await
    }

    async fn peel_group_message(
        &self,
        _: &TransportMessage,
        _: &GroupContextSnapshot,
    ) -> Result<PeeledMessage, PeelerError> {
        panic!("only exact Welcome peel allowed");
    }

    async fn wrap_group_message(
        &self,
        _: &EncryptedPayload,
        _: &GroupContextSnapshot,
    ) -> Result<TransportMessage, PeelerError> {
        panic!("no group egress allowed");
    }

    async fn wrap_welcome(
        &self,
        _: &EncryptedPayload,
        _: &MemberId,
    ) -> Result<TransportMessage, PeelerError> {
        panic!("no Welcome egress allowed");
    }
}

#[derive(PartialEq, Eq)]
enum StageTurn {
    Eligible,
    Started,
    RetirementIntent,
    Retired,
}

struct Owner {
    generation: PathBuf,
    package_ref: Vec<u8>,
    candidate: Candidate,
    turn: StageTurn,
    calls: u8,
}

impl Owner {
    fn new(stage: &Stage, provisioned: &Provisioned, candidate: Candidate) -> Self {
        Self {
            generation: stage.generation().to_owned(),
            package_ref: provisioned
                .lifecycle
                .pending_replacement
                .as_ref()
                .unwrap()
                .key_package_ref
                .clone(),
            candidate,
            turn: StageTurn::Eligible,
            calls: 0,
        }
    }

    fn begin(
        &mut self,
        stage: &Stage,
        provisioned: &Provisioned,
        message: &TransportMessage,
    ) -> bool {
        let package_ref = &provisioned
            .lifecycle
            .pending_replacement
            .as_ref()
            .unwrap()
            .key_package_ref;
        if self.turn != StageTurn::Eligible
            || self.generation != stage.generation()
            || self.package_ref != *package_ref
            || !self.candidate.matches(message)
        {
            return false;
        }
        self.turn = StageTurn::Started;
        self.calls += 1;
        true
    }

    async fn ingest(
        &mut self,
        stage: &Stage,
        provisioned: &Provisioned,
        message: &TransportMessage,
        session: &mut AccountDeviceSession,
    ) -> Option<IngestEffects> {
        if !self.begin(stage, provisioned, message) {
            return None;
        }
        let delivery = TransportDelivery {
            account_id: stage.account(),
            group_id_hint: None,
            received_at: provisioned.at,
            source: TransportDeliverySource {
                transport: message.source.clone(),
                plane: TransportDeliveryPlane::AccountInbox,
                endpoint: None,
                subscription_id: None,
                wire: None,
            },
            message: message.clone(),
        };
        Some(
            session
                .ingest_delivery(&delivery)
                .await
                .expect("sole native ingress"),
        )
    }

    fn observer(&self) -> Observer<'_> {
        assert!(self.turn == StageTurn::Started);
        Observer { owner: self }
    }

    fn retire(&mut self, stage: &Stage, witness: &FileWitness) -> bool {
        assert!(self.turn == StageTurn::Started || self.turn == StageTurn::Eligible);
        assert_eq!(self.generation, stage.generation());
        self.turn = StageTurn::RetirementIntent;
        let path = stage.path();
        if FileWitness::read(&path).as_ref() != Some(witness) {
            return false;
        }
        witness.check(&path);
        assert_eq!(path.parent(), Some(self.generation.as_path()));
        fs::remove_file(&path).expect("remove exact owned stage");
        fs::File::open(&self.generation)
            .unwrap()
            .sync_all()
            .expect("sync owned parent");
        assert!(!path.exists());
        self.turn = StageTurn::Retired;
        true
    }
}

struct Observer<'a> {
    owner: &'a Owner,
}

impl Observer<'_> {
    fn inspect(
        &self,
        stage: &Stage,
        provisioned: &Provisioned,
        founding: &FoundingWelcome,
        message: &TransportMessage,
        expected_founder: &MemberId,
    ) -> Result<JoinEvidence, &'static str> {
        assert_eq!(self.owner.generation, stage.generation());
        assert!(self.owner.candidate.matches(message));
        let closed = FileWitness::closed(&stage.path());
        stage
            .require_delete(&closed)
            .expect("DELETE stage admission");
        let (store, mut session) = stage.open(provisioned.at, stage.peeler());
        let observed = read_join(&store, &session, provisioned, founding, message);
        // On open the engine replays the already persisted, unacknowledged
        // application receipt. Allow that exact receipt and no new effects.
        let persisted = store.list_pending_application_events().unwrap();
        let replayed = session.drain();
        assert!(replayed.events == persisted, "exact pending receipt replay");
        assert!(
            replayed.publish.is_empty()
                && replayed.queued.is_empty()
                && replayed.pending_convergence.is_empty(),
            "cold inspection emitted new work"
        );
        assert!(
            session.drain().is_empty(),
            "cold inspection emitted further effects"
        );
        assert!(read_join(&store, &session, provisioned, founding, message) == observed);
        let reopened = stage.close(store, session);
        assert_eq!((reopened.dev, reopened.ino), (closed.dev, closed.ino));
        if &observed.welcomer != expected_founder {
            return Err("native_welcomer");
        }
        Ok(observed)
    }
}

#[derive(PartialEq, Eq)]
struct JoinEvidence {
    welcomer: MemberId,
    epoch: cgka_traits::engine::EpochPin,
    own_leaf_hash: Vec<u8>,
}

fn assert_join_event(
    events: &[GroupEvent],
    founding: &FoundingWelcome,
    id: &MessageId,
) -> MemberId {
    let [
        GroupEvent::GroupJoined {
            group_id,
            via_welcome,
            welcomer: Some(welcomer),
            explicitly_confirmed: false,
        },
    ] = events
    else {
        panic!("exact authenticated join receipt");
    };
    assert!(group_id == &founding.group && via_welcome == id && welcomer == &founding.founder);
    welcomer.clone()
}

fn read_join(
    store: &SqliteAccountStorage,
    session: &AccountDeviceSession,
    provisioned: &Provisioned,
    founding: &FoundingWelcome,
    message: &TransportMessage,
) -> JoinEvidence {
    let group = &founding.group;
    let record = store
        .get_message(&message.id)
        .expect("durable processed Welcome");
    assert!(
        record.state == MessageState::Processed
            && record.group_id == *group
            && record.id == message.id
    );
    let decoded = StoredMessagePayload::decode(&record.payload).unwrap();
    let raw = decoded.as_raw_transport().expect("raw persisted Welcome");
    assert!(raw == message && digest(&raw.payload) == digest(&message.payload));
    let welcomer = assert_join_event(
        &store.list_pending_application_events().unwrap(),
        founding,
        &message.id,
    );
    assert!(store.list_groups().unwrap().as_slice() == [group.clone()]);
    let group_record = session
        .group_record(group)
        .expect("sole Current Peer group");
    assert!(group_record.protocol_profile == ProtocolProfile::Current);
    assert_eq!(group_record.name, founding.name);
    assert_eq!(group_record.description, DESCRIPTION);
    assert!(!group_record.removed);
    let route = session
        .app_component(group, NOSTR_ROUTING_COMPONENT_ID)
        .unwrap()
        .unwrap();
    assert!(decode_nostr_routing_v1(&route).unwrap() == founding.route);
    let roster = session.canonical_group_membership(group).unwrap();
    assert!(roster.local_leaf_active);
    assert_eq!(roster.member_leaves.len(), 2);
    assert!(
        roster
            .member_leaves
            .iter()
            .map(|leaf| leaf.member.as_slice())
            .collect::<BTreeSet<_>>()
            == BTreeSet::from([founding.founder.as_slice(), founding.recipient.as_slice()])
    );
    let admins = session.admin_pubkeys(group).unwrap();
    assert_eq!(admins.len(), 1);
    assert!(admins[0].as_slice() == founding.founder.as_slice());
    assert!(!session.has_queued_outbound_intents(group).unwrap());
    let maintenance = session.group_maintenance(group).unwrap();
    assert_eq!(maintenance.unwrap().enrolled_at, Some(provisioned.at));
    provisioned.verify(session, Some(provisioned.at));
    JoinEvidence {
        welcomer,
        epoch: session.epoch_pin(group).unwrap(),
        own_leaf_hash: session.own_leaf_hash(group).unwrap(),
    }
}

async fn peel_content(
    stage: &Stage,
    message: &TransportMessage,
    package: &Provisioned,
    sealer: &MemberId,
) -> Vec<u8> {
    let (peeled, provenance) = stage
        .peeler()
        .peel_welcome_with_provenance(message)
        .await
        .unwrap();
    assert!(peeled.sender.as_ref() == Some(sealer));
    assert!(provenance.key_package_event_id.as_slice() == package.event_id().as_slice());
    let PeeledContent::Welcome {
        bytes,
        key_package_event_id,
        ..
    } = peeled.content
    else {
        panic!("expected native Welcome payload");
    };
    assert!(key_package_event_id.as_ref() == Some(package.event_id()));
    bytes
}

async fn rewrap(
    original: &TransportMessage,
    original_recipient: &Stage,
    new_sealer: &Stage,
    new_recipient: &Stage,
) -> TransportMessage {
    let wrapped = Event::from_json(&original.payload).unwrap();
    let mut rumor = nostr::nips::nip59::extract_rumor_async(
        &SdkSigner(original_recipient.signer.clone()),
        &wrapped,
    )
    .await
    .unwrap()
    .rumor;
    rumor.pubkey = new_sealer.signer.public_key();
    rumor.id = None;
    let wrapped = gift_wrap_rumor(
        new_sealer.signer.clone(),
        new_recipient.signer.public_key(),
        rumor,
    )
    .await
    .unwrap();
    NostrTransportEvent::from_nostr_event(&wrapped)
        .unwrap()
        .to_transport_message()
        .unwrap()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Expected,
    Resealed,
    WrongFounder,
    Mutated,
    WrongRecipient,
}

impl Case {
    fn label(self) -> &'static str {
        match self {
            Self::Expected => "expected-founder",
            Self::Resealed => "unrelated-sealer",
            Self::WrongFounder => "wrong-mls-founder",
            Self::Mutated => "mutated-payload",
            Self::WrongRecipient => "wrong-recipient",
        }
    }
}

fn assert_unjoined(
    store: &SqliteAccountStorage,
    session: &AccountDeviceSession,
    provisioned: &Provisioned,
    messages: &[&TransportMessage],
) {
    assert!(store.list_groups().unwrap().is_empty());
    assert!(store.list_pending_application_events().unwrap().is_empty());
    for message in messages {
        assert!(matches!(
            store.get_message(&message.id),
            Err(StorageError::NotFound)
        ));
    }
    provisioned.verify(session, None);
}

fn record_sizes(
    case: Case,
    disposition: &str,
    provisioned: &Provisioned,
    mls: &[u8],
    wire: &TransportMessage,
    closed: &FileWitness,
) {
    let package = provisioned.package.bytes.len();
    let event = provisioned
        .lifecycle
        .pending_replacement
        .as_ref()
        .unwrap()
        .signed_event
        .as_ref()
        .unwrap()
        .bytes
        .len();
    let transport = wire.payload.len();
    let combined = package + event + mls.len() + transport;
    assert!(
        combined <= MAX_ARTIFACT_BYTES
            && package > 0
            && event > 0
            && !mls.is_empty()
            && transport > 0
    );
    println!(
        "case={} disposition={} package_bytes={} event_bytes={} mls_welcome_bytes={} transport_bytes={} combined_bytes={} closed_stage_bytes={}",
        case.label(),
        disposition,
        package,
        event,
        mls.len(),
        transport,
        combined,
        closed.size
    );
}

async fn refused_message(
    case: Case,
    stage: &Stage,
    found: &FoundingWelcome,
    founder: &Stage,
    other: &Stage,
    provisioned: &Provisioned,
) -> (TransportMessage, PeelerError) {
    match case {
        Case::Mutated => {
            let mut mutated = found.message.clone();
            mutated.payload[0] ^= 1;
            (
                mutated,
                PeelerError::Malformed("unexpected candidate".into()),
            )
        }
        Case::WrongRecipient => {
            let wrapped = rewrap(&found.message, stage, founder, other).await;
            peel_content(other, &wrapped, provisioned, &found.founder).await;
            // The isolated original recipient cannot decrypt a valid gift addressed elsewhere.
            assert!(matches!(
                stage.peeler().peel_welcome(&wrapped).await,
                Err(PeelerError::DecryptFailed)
            ));
            (wrapped, PeelerError::WrongRecipient)
        }
        _ => panic!("expected refused case"),
    }
}

async fn run_case(root: &Path, case: Case, coordinate: u8) {
    let stage = Stage::new(root, Arc::new(Keys::generate()));
    let expected = Stage::new(root, Arc::new(Keys::generate()));
    let unrelated = Stage::new(root, Arc::new(Keys::generate()));
    let founder = if case == Case::WrongFounder {
        &unrelated
    } else {
        &expected
    };
    let provisioned = Provisioned::new(&stage);
    let found = FoundingWelcome::new(founder, &stage, &provisioned, coordinate).await;
    let original_mls = peel_content(&stage, &found.message, &provisioned, &found.founder).await;
    let message = if case == Case::Resealed {
        let resealed = rewrap(&found.message, &stage, &unrelated, &stage).await;
        assert!(
            peel_content(&stage, &resealed, &provisioned, &unrelated.account()).await
                == original_mls
        );
        assert!(digest(&resealed.payload) != digest(&found.message.payload));
        resealed
    } else {
        found.message.clone()
    };

    let candidate = Candidate::new(&message, &stage.account());
    let mut owner = Owner::new(&stage, &provisioned, candidate.clone());
    let (store, mut session) = stage.open(
        provisioned.at,
        ExactPeeler {
            candidate: candidate.clone(),
            inner: stage.peeler(),
        },
    );
    assert_unjoined(&store, &session, &provisioned, &[&message]);
    assert!(
        !owner.begin(&unrelated, &provisioned, &message),
        "cross-stage allowed"
    );
    assert_eq!(owner.calls, 0);
    let mut changed_id = message.clone();
    changed_id.id = MessageId::new(vec![0xff; 32]);
    assert!(
        !owner.begin(&stage, &provisioned, &changed_id),
        "changed ID allowed"
    );

    if matches!(case, Case::Mutated | Case::WrongRecipient) {
        let (refused, error) =
            refused_message(case, &stage, &found, founder, &unrelated, &provisioned).await;
        assert!(!owner.begin(&stage, &provisioned, &refused));
        assert_eq!(owner.calls, 0);
        let peeler = ExactPeeler {
            candidate,
            inner: stage.peeler(),
        };
        let actual_error = peeler.peel_welcome(&refused).await.unwrap_err();
        assert_eq!(
            std::mem::discriminant(&actual_error),
            std::mem::discriminant(&error)
        );
        assert_unjoined(
            &store,
            &session,
            &provisioned,
            &[&message, &refused, &changed_id],
        );
        let closed = stage.close(store, session);
        stage
            .require_delete(&closed)
            .expect("DELETE stage admission");
        record_sizes(
            case,
            "refused-before-native",
            &provisioned,
            &original_mls,
            &refused,
            &closed,
        );
        assert!(owner.retire(&stage, &closed));
        assert!(!owner.begin(&stage, &provisioned, &message));
        return;
    }

    {
        let effects = owner
            .ingest(&stage, &provisioned, &message, &mut session)
            .await
            .expect("approved native ingress");
        assert!(effects.outcome == IngestOutcome::Processed && !effects.left_object_unpersisted);
        assert!(effects.valid_proposal_groups.is_empty());
        assert!(
            effects.effects.publish.is_empty()
                && effects.effects.queued.is_empty()
                && effects.effects.pending_convergence.is_empty()
        );
        assert_join_event(&effects.effects.events, &found, &message.id);
        read_join(&store, &session, &provisioned, &found, &message);
        // The result is discarded here. A new observer has the independent surviving witness.
    }
    assert_eq!(owner.calls, 1);
    assert!(
        owner
            .ingest(&stage, &provisioned, &message, &mut session)
            .await
            .is_none()
    );
    assert!(!owner.begin(&stage, &provisioned, &changed_id));
    let closed = stage.close(store, session);
    let observation =
        owner
            .observer()
            .inspect(&stage, &provisioned, &found, &message, &expected.account());
    if case == Case::WrongFounder {
        assert!(matches!(observation, Err("native_welcomer")));
    } else {
        assert!(observation.is_ok());
    }
    let cold_closed = FileWitness::closed(&stage.path());
    assert_eq!((cold_closed.dev, cold_closed.ino), (closed.dev, closed.ino));

    if case == Case::Expected {
        let alternate_founder = Stage::new(root, expected.signer.clone());
        let alternate = FoundingWelcome::new(&alternate_founder, &stage, &provisioned, 64).await;
        assert!(alternate.group != found.group && alternate.route != found.route);
        assert!(alternate.package == found.package && alternate.package == provisioned.package);
        let alternate_mls =
            peel_content(&stage, &alternate.message, &provisioned, &found.founder).await;
        assert!(alternate_mls != original_mls);
        assert!(digest(&alternate.message.payload) != digest(&message.payload));
        assert!(
            !owner.begin(&stage, &provisioned, &alternate.message),
            "alternate native ingress prohibited"
        );
        assert_eq!(owner.calls, 1);
    }

    record_sizes(
        case,
        if observation.is_ok() {
            "cold-qualified"
        } else {
            "joined-local-qualification-refused"
        },
        &provisioned,
        &original_mls,
        &message,
        &cold_closed,
    );
    if case == Case::Resealed {
        let retained = stage.dir.path().join("original.sqlite");
        fs::rename(stage.path(), &retained).unwrap();
        fs::copy(&retained, stage.path()).unwrap();
        let replacement = FileWitness::closed(&stage.path());
        assert_ne!(replacement.ino, cold_closed.ino);
        assert!(!owner.retire(&stage, &cold_closed));
        assert!(owner.turn == StageTurn::RetirementIntent);
        replacement.check(&stage.path());
        cold_closed.check(&retained);
        println!("retirement=replaced-inode-refused");
    } else {
        assert!(owner.retire(&stage, &cold_closed));
        assert!(owner.turn == StageTurn::Retired);
    }
    assert!(!owner.begin(&stage, &provisioned, &message));
    assert_eq!(owner.calls, 1);
}

fn refuse_wal(root: &Path) {
    let stage = Stage::new(root, Arc::new(Keys::generate()));
    {
        // Deliberately form a WAL original without opening a native session.
        let connection = Connection::open(stage.path()).unwrap();
        open_hardened_sqlcipher(&connection, &stage.key, SqlCipherHardening::cipher_only())
            .unwrap();
        connection
            .execute_batch("CREATE TABLE wal_fixture (v INTEGER); PRAGMA journal_mode=WAL;")
            .unwrap();
    }
    let closed = FileWitness::closed(&stage.path());
    assert_eq!(
        stage.require_delete(&closed),
        Err(ProbeRefusal::NonDeleteJournalMode("wal".into()))
    );
    closed.check(&stage.path());
    println!("cold-admission=wal-refused");
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "serial offline Peer qualification"]
async fn peer_pending_native_retained_package() {
    let start = Instant::now();
    let sockets = socket_targets();
    // The runner sets TMPDIR to an owned root so it can clean up on timeout.
    // Procfs descriptor targets use resolved paths even when TMPDIR is a symlink.
    let parent = std::env::temp_dir()
        .canonicalize()
        .expect("resolve test temp directory");
    let root = private_directory(&parent);
    refuse_wal(root.path());
    for (case, coordinate) in [
        (Case::Expected, 1),
        (Case::Resealed, 2),
        (Case::WrongFounder, 3),
        (Case::Mutated, 4),
        (Case::WrongRecipient, 5),
    ] {
        run_case(root.path(), case, coordinate).await;
        assert_eq!(
            socket_targets(),
            sockets,
            "offline fixture socket set changed"
        );
    }
    root.close().expect("remove owned offline fixture root");
    println!("fixture_elapsed_ms={}", start.elapsed().as_millis());
}
