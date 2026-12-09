//! Independent fixture writer and cold MDK recipient witness.

mod stage_bound;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cgka_traits::app_components::{AppComponentData, NostrRoutingV1, encode_nostr_routing_v1};
use cgka_traits::engine::CreateGroupRequest;
use cgka_traits::maintenance::{
    KeyPackageLifecycleState, MaintenanceRandom, SignedPublicationArtifact,
    TransportFanoutAttemptState, TransportFanoutTarget, WallClock,
};
use cgka_traits::transport::{TransportEnvelope, TransportMessage};
use cgka_traits::{GroupId, Timestamp, peeler::TransportPeeler};
use marmot_session::{
    AccountDeviceSession, AccountIdentityProofRequest, AccountIdentityProofSigner, PublishWork,
    SessionConfig,
};
use nostr::event::{Event, EventBuilder, FinalizeEvent, Tag, Tags};
use nostr::nips::{nip44, nip59};
use nostr::types::Timestamp as NostrTimestamp;
use rusqlite::{Connection, OpenFlags};
use storage_sqlite::{
    SqlCipherHardening, SqlCipherKey, SqliteAccountStorage, SqliteJournalMode,
    SqliteStorageOptions, SqliteSynchronous, open_hardened_sqlcipher,
};
use transport_nostr_peeler::{SdkSigner, gift_wrap_rumor};

use super::super::{Error as OfferError, open_offer};
use super::*;

const OFFER_ID: &str = "12121212121212121212121212121212";
const ROOM_ID: &str = "28282828282828282828282828282828";
const ROUTING_ID: &str = "6363636363636363636363636363636363636363636363636363636363636363";
const SLOT: &str = "53535353535353535353535353535353";
const OTHER_SLOT: &str = "58585858585858585858585858585858";
const EXPECTED_SLOT: [u8; 16] = [0x53; 16];
const OTHER_ID: &str = "3737373737373737373737373737373737373737373737373737373737373737";
const RELAYS: [&str; 2] = [
    "wss://alpha.fixture.invalid/",
    "wss://beta.fixture.invalid/",
];
const MAX_CLOSED_BYTES: u64 = 16 * 1024 * 1024;

fn sign(
    keys: &Keys,
    kind: u16,
    content: String,
    tags: impl IntoIterator<Item = Tag>,
    at: u64,
) -> Event {
    EventBuilder::new(Kind::from(kind), content)
        .tags(tags)
        .custom_created_at(NostrTimestamp::from_secs(at))
        .finalize(keys)
        .unwrap()
}

fn serialize(value: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn fixture_digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn rumor(keys: &Keys, destination: &Keys, kind: u16, content: String, at: u64) -> UnsignedEvent {
    let mut rumor = UnsignedEvent {
        id: None,
        pubkey: keys.public_key(),
        created_at: NostrTimestamp::from_secs(at),
        kind: Kind::from(kind),
        tags: Tags::from_list(vec![Tag::public_key(destination.public_key())]),
        content,
    };
    rumor.ensure_id();
    rumor
}

#[derive(Debug)]
struct FrameSizes {
    outer_content: usize,
    seal: usize,
    seal_content: usize,
    rumor: usize,
}

struct Wrapped {
    bytes: Vec<u8>,
    id: EventId,
    sizes: FrameSizes,
}

fn wrap(author: &Keys, recipient: &Keys, rumor: &UnsignedEvent, expires: u64) -> Wrapped {
    let encrypt = |keys: &Keys, data: &[u8]| {
        nip44::encrypt(
            keys.secret_key(),
            &recipient.public_key(),
            data,
            nip44::Version::V2,
        )
        .unwrap()
    };
    let rumor_bytes = serialize(rumor);
    let time = rumor.created_at.as_secs();
    let seal = sign(
        author,
        13,
        encrypt(author, &rumor_bytes),
        [],
        time.saturating_sub(123),
    );
    let seal_bytes = serialize(&seal);
    let cover = Keys::generate();
    let bucket = (expires + 300).div_ceil(21_600) + 1;
    let outer = sign(
        &cover,
        7435,
        encrypt(&cover, &seal_bytes),
        [
            Tag::public_key(recipient.public_key()),
            Tag::parse(["expiration", &(bucket * 21_600).to_string()]).unwrap(),
        ],
        time.saturating_sub(987),
    );
    Wrapped {
        bytes: serialize(&outer),
        id: outer.id,
        sizes: FrameSizes {
            outer_content: outer.content.len(),
            seal: seal_bytes.len(),
            seal_content: seal.content.len(),
            rumor: rumor_bytes.len(),
        },
    }
}

#[derive(Clone)]
struct PackageClaim {
    offer_revision: String,
    package_event_id: String,
    package_ref: String,
    package_slot: String,
    package: String,
}

impl PackageClaim {
    fn consent(&self, expires: u64) -> String {
        let Self {
            offer_revision,
            package_event_id,
            package_ref,
            package_slot,
            package,
        } = self;
        format!(
            r#"{{"v":2,"expires_at":{expires},"offer_id":"{OFFER_ID}","offer_revision":"{offer_revision}","package_event_id":"{package_event_id}","package_ref":"{package_ref}","package_slot":"{package_slot}","package":"{package}"}}"#
        )
    }
}

#[derive(Clone)]
struct DeliveryClaim {
    package: PackageClaim,
    consent_revision: String,
    welcome_id: String,
    welcome_digest: String,
    welcome: String,
}

impl DeliveryClaim {
    fn with_welcome(mut self, message: &TransportMessage) -> Self {
        self.welcome_id = ::hex::encode(message.id.as_slice());
        self.welcome_digest = ::hex::encode(fixture_digest(&message.payload));
        self.welcome = STANDARD.encode(&message.payload);
        self
    }

    fn body(&self, expires: u64) -> String {
        let PackageClaim {
            offer_revision,
            package_event_id,
            package_ref,
            package_slot,
            ..
        } = &self.package;
        let Self {
            consent_revision,
            welcome_id,
            welcome_digest,
            welcome,
            ..
        } = self;
        format!(
            r#"{{"v":2,"expires_at":{expires},"offer_id":"{OFFER_ID}","offer_revision":"{offer_revision}","consent_revision":"{consent_revision}","package_event_id":"{package_event_id}","package_ref":"{package_ref}","package_slot":"{package_slot}","welcome_event_id":"{welcome_id}","welcome_sha256":"{welcome_digest}","welcome":"{welcome}"}}"#
        )
    }
}

struct FixtureClock(Timestamp);
impl WallClock for FixtureClock {
    fn now(&self) -> Timestamp {
        self.0
    }

    fn now_ms(&self) -> u64 {
        self.0.0 * 1000
    }
}

struct FixtureJitter;
impl MaintenanceRandom for FixtureJitter {
    fn next_u64(&self) -> u64 {
        17
    }
}

struct ProofSigner(Arc<Keys>);
impl AccountIdentityProofSigner for ProofSigner {
    fn sign_account_identity_proof(
        &self,
        request: &AccountIdentityProofRequest,
    ) -> std::result::Result<[u8; 64], String> {
        if request.account_identity.as_slice() != self.0.public_key().to_bytes() {
            return Err("fixture_account".into());
        }
        let signed = request
            .proof_event()?
            .finalize(self.0.as_ref())
            .map_err(|_| "fixture_sign".to_owned())?;
        request.signature_from_signed_event(signed)
    }
}

struct Stage {
    dir: tempfile::TempDir,
    key: SqlCipherKey,
    signer: Arc<Keys>,
}

fn private_child(parent: &Path) -> tempfile::TempDir {
    tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)
        .unwrap()
}

impl Stage {
    fn new(parent: &Path) -> Self {
        let mut key = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *key).unwrap();
        Self {
            dir: private_child(parent),
            signer: Arc::new(Keys::generate()),
            key: SqlCipherKey::raw(*key),
        }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("stage.sqlite")
    }

    fn account(&self) -> MemberId {
        MemberId::new(self.signer.public_key().to_bytes().to_vec())
    }

    fn open(&self, at: Timestamp) -> (SqliteAccountStorage, AccountDeviceSession) {
        self.open_with_peeler(
            at,
            Box::new(NostrMlsPeeler::new().with_welcome_signer_arc(self.signer.clone())),
        )
    }

    fn open_with_peeler(
        &self,
        at: Timestamp,
        peeler: Box<dyn TransportPeeler>,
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
        .unwrap();
        let config = SessionConfig::with_storage(
            storage.clone(),
            Duration::ZERO,
            self.account().as_slice().to_vec(),
            peeler,
        )
        .protocol_profile(ProtocolProfile::Current)
        .account_identity_proof_signer(Arc::new(ProofSigner(self.signer.clone())))
        .supported_app_components(
            default_group_components()
                .into_iter()
                .chain([NOSTR_ROUTING_COMPONENT_ID]),
        )
        .maintenance_sources(Arc::new(FixtureClock(at)), Arc::new(FixtureJitter));
        (storage, AccountDeviceSession::open(config).unwrap())
    }

    fn inspect_copy(&self, witness: &ClosedStage, copy_parent: &Path) -> Zeroizing<Vec<u8>> {
        witness.check(&self.path());
        let scratch = private_child(copy_parent);
        let copy = scratch.path().join("copy.sqlite");
        fs::copy(self.path(), &copy).unwrap();
        let copied = ClosedStage::read(&copy);
        assert_eq!(copied.hash, witness.hash, "exact encrypted snapshot");
        let connection =
            Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        open_hardened_sqlcipher(&connection, &self.key, SqlCipherHardening::cipher_only()).unwrap();
        let schema: u32 = connection
            .query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))
            .unwrap();
        assert!(schema > 0);
        let journal: String = connection
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .unwrap();
        assert_eq!(journal, "delete");
        for table in [
            "cgka_groups",
            "cgka_messages",
            "cgka_welcomes",
            "cgka_processed_transport_ids",
            "pending_application_events",
        ] {
            let count: u32 = connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(count, 0, "{table}");
        }
        let mut rows = connection
            .prepare("SELECT singleton, record FROM cgka_key_package_lifecycle")
            .unwrap();
        let mut rows_query = rows.query([]).unwrap();
        let row = rows_query.next().unwrap().unwrap();
        assert_eq!(row.get::<_, i64>(0).unwrap(), 1);
        let record = Zeroizing::new(row.get(1).unwrap());
        assert!(rows_query.next().unwrap().is_none());
        drop(rows_query);
        drop(rows);
        connection.close().unwrap();
        copied.check(&copy);
        scratch.close().unwrap();
        witness.check(&self.path());
        record
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ClosedStage {
    device: u64,
    inode: u64,
    size: u64,
    hash: [u8; 32],
}

impl ClosedStage {
    fn read(path: &Path) -> Self {
        let dir = path.parent().unwrap();
        let mut files = fs::read_dir(dir).unwrap();
        assert_eq!(files.next().unwrap().unwrap().path(), path);
        assert!(files.next().is_none(), "unexpected file or SQLite sidecar");
        drop(files);
        for fd in fs::read_dir("/proc/self/fd").unwrap() {
            if let Ok(target) = fs::read_link(fd.unwrap().path()) {
                assert!(
                    !target.starts_with(dir),
                    "stage still has an open descriptor"
                );
            }
        }
        let stat = fs::symlink_metadata(path).unwrap();
        assert!(stat.is_file() && stat.len() > 0 && stat.len() <= MAX_CLOSED_BYTES);
        Self {
            device: stat.dev(),
            inode: stat.ino(),
            size: stat.len(),
            hash: fixture_digest(&fs::read(path).unwrap()),
        }
    }

    fn check(&self, path: &Path) {
        assert_eq!(&Self::read(path), self, "closed recipient stage changed");
    }
}

struct Prepared {
    package: KeyPackage,
    public: NostrTransportEvent,
    slot: &'static str,
}

impl Prepared {
    fn claim(&self, offer_revision: EventId) -> PackageClaim {
        PackageClaim {
            offer_revision: offer_revision.to_hex(),
            package_event_id: self.public.id.clone(),
            package_ref: key_package_metadata(&self.package)
                .unwrap()
                .key_package_ref_hex,
            package_slot: self.slot.into(),
            package: STANDARD.encode(serialize(&self.public)),
        }
    }
}

fn sign_package(
    stage: &Stage,
    package: &KeyPackage,
    at: Timestamp,
    slot: &str,
) -> NostrTransportEvent {
    let meta = key_package_metadata(package).expect("native package metadata");
    let identifiers = |items: &[u16]| items.iter().map(|item| format!("0x{item:04x}")).collect();
    let prepared = NostrKeyPackagePublication {
        client_name: None,
        account_id: stage.account(),
        key_package: package.clone(),
        key_package_slot_id: slot.into(),
        key_package_ref: meta.key_package_ref_hex,
        mls_ciphersuite: format!("0x{:04x}", meta.ciphersuite),
        mls_extensions: identifiers(&meta.mls_extensions),
        mls_proposals: identifiers(&meta.mls_proposals),
        app_components: meta
            .app_components
            .iter()
            .copied()
            .filter(|&id| id >= PRIVATE_USE_APP_COMPONENT_ID_START)
            .map(|id| format!("0x{id:04x}"))
            .collect(),
        publish_endpoints: RELAYS
            .into_iter()
            .map(|url| TransportEndpoint(url.into()))
            .collect(),
    }
    .to_event_at(at.0)
    .unwrap();
    let tags = prepared
        .tags
        .into_iter()
        .map(|tag| Tag::parse(tag).unwrap());
    let event = sign(&stage.signer, 30443, prepared.content, tags, at.0);
    event.verify().unwrap();
    NostrTransportEvent::from_nostr_event(&event).unwrap()
}

fn stage_package(stage: &Stage, at: Timestamp, slot: &'static str) -> (Prepared, ClosedStage) {
    let (storage, mut session) = stage.open(at);
    let mut lifecycle = KeyPackageLifecycleState::slot_only(slot.into());
    let fanout = RELAYS
        .into_iter()
        .map(|url| TransportFanoutTarget {
            endpoint: TransportEndpoint(url.into()),
            state: TransportFanoutAttemptState::Unattempted,
            attempt_count: 0,
            last_attempt_at: None,
            failure_code: None,
        })
        .collect::<Vec<_>>();
    let refresh = FixtureJitter.sample_inclusive(518_400, 604_800);
    let mut package = session
        .stage_key_package_replacement(&mut lifecycle, at, refresh, fanout.clone())
        .unwrap();
    let public = sign_package(stage, &package, at, slot);
    let artifact = SignedPublicationArtifact {
        id: MessageId::new(::hex::decode(&public.id).unwrap()),
        created_at: at,
        bytes: serialize(&public),
    };
    let metadata = key_package_metadata(&package).unwrap();
    let pending = lifecycle.pending_replacement.as_mut().unwrap();
    assert!(pending.consumed_at.is_none());
    assert!(lifecycle.last_consumed_key_package_ref.is_none());
    assert_eq!(
        pending.key_package_ref,
        ::hex::decode(&metadata.key_package_ref_hex).unwrap()
    );
    assert_eq!(pending.key_package.bytes, package.bytes);
    assert_eq!(pending.targets, fanout);
    pending.signed_event = Some(artifact.clone());
    session.put_key_package_lifecycle(&lifecycle).unwrap();
    assert!(session.key_package_lifecycle().unwrap().as_ref() == Some(&lifecycle));
    let bundles = session.durably_owned_key_packages().unwrap();
    let [owned] = bundles.as_slice() else {
        panic!("expected one owned package");
    };
    assert_eq!(owned.bytes, package.bytes);
    let owned_meta = key_package_metadata(owned).unwrap();
    assert!(owned_meta.last_resort);
    assert_eq!(owned_meta.key_package_ref_hex, metadata.key_package_ref_hex);
    package.source = Some(KeyPackageSource {
        event_id: artifact.id,
    });
    drop(session);
    storage.close().unwrap();
    drop(storage);
    (
        Prepared {
            package,
            public,
            slot,
        },
        ClosedStage::read(&stage.path()),
    )
}

async fn create_welcome(
    founder: &Stage,
    invitee: &Stage,
    consent: &Consent<'_>,
    prepared: &Prepared,
    at: Timestamp,
) -> (GroupId, TransportMessage) {
    let (storage, mut session) = founder.open(at);
    let offer = consent.offer;
    let route = NostrRoutingV1::new(offer.transport_group_id, offer.relays.clone()).unwrap();
    assert_eq!(
        route.nostr_group_id,
        ::hex::decode(ROUTING_ID).unwrap().as_slice()
    );
    assert_eq!(route.relays, RELAYS);
    assert_eq!(founder.account().as_slice(), offer.author.to_bytes());
    let package = &consent.package;
    let meta = key_package_metadata(package).unwrap();
    assert_eq!(
        meta.credential_identity_hex,
        invitee.signer.public_key().to_hex()
    );
    assert_eq!(package.bytes, prepared.package.bytes);
    assert_eq!(package.protocol_profile, ProtocolProfile::Current);
    assert_eq!(package.source, prepared.package.source);
    assert_eq!(
        package.source.as_ref().unwrap().event_id.as_slice(),
        consent.binding.event_id
    );
    assert_eq!(
        ::hex::decode(meta.key_package_ref_hex).unwrap(),
        consent.binding.reference
    );
    let request = CreateGroupRequest {
        name: format!("marmish/peer/1/{ROOM_ID}"),
        description: "offline V2 custody fixture".into(),
        members: vec![package.clone()],
        required_features: vec![],
        initial_admins: vec![founder.account()],
        app_components: vec![AppComponentData {
            component_id: NOSTR_ROUTING_COMPONENT_ID,
            data: encode_nostr_routing_v1(&route).unwrap(),
        }],
    };
    let creation = session.create_group(request).await.unwrap();
    assert_ne!(creation.group_id.as_slice(), route.nostr_group_id);
    let [PublishWork::FoundingGroupCreated { welcomes }] = creation.effects.publish.as_slice()
    else {
        panic!("expected single founding effect");
    };
    let [welcome] = welcomes.as_slice() else {
        panic!("expected one native Welcome");
    };
    assert_eq!(
        welcome.envelope,
        TransportEnvelope::Welcome {
            recipient: invitee.account()
        }
    );
    let event: Event = serde_json::from_slice(&welcome.payload).unwrap();
    event.verify().unwrap();
    assert_eq!(welcome.id.as_slice(), event.id.to_bytes());
    drop(session);
    storage.close().unwrap();
    (creation.group_id, welcome.clone())
}

struct Fixture<'a> {
    founder: &'a Stage,
    invitee: &'a Stage,
    closed: &'a ClosedStage,
    at: Timestamp,
    count: std::cell::Cell<usize>,
}

impl Fixture<'_> {
    fn unchanged(&self) {
        self.closed.check(&self.invitee.path());
        self.count.set(self.count.get() + 1);
    }

    fn offer(&self, created: u64, now: u64) -> (Offer, EventId) {
        let expires = created + 86_400;
        let relays = serialize(&RELAYS);
        let relays = std::str::from_utf8(&relays).unwrap();
        let text = format!(
            r#"{{"v":2,"expires_at":{expires},"offer_id":"{OFFER_ID}","room_id":"{ROOM_ID}","transport_group_id":"{ROUTING_ID}","relays":{relays}}}"#
        );
        let authored = rumor(
            &self.founder.signer,
            &self.invitee.signer,
            24865,
            text,
            created,
        );
        let wrapped = wrap(
            &self.founder.signer,
            &self.invitee.signer,
            &authored,
            expires,
        );
        let routes = RELAYS.map(String::from);
        assert_eq!(
            open_offer(
                &self.invitee.signer,
                &wrapped.bytes,
                65_536,
                Some(self.founder.signer.public_key()),
                &routes[..1],
                now
            )
            .err(),
            Some(OfferError::Route)
        );
        self.unchanged();
        let checked = open_offer(
            &self.invitee.signer,
            &wrapped.bytes,
            65_536,
            Some(self.founder.signer.public_key()),
            &routes,
            now,
        )
        .unwrap();
        assert_eq!(checked.room_id.as_slice(), ::hex::decode(ROOM_ID).unwrap());
        assert_eq!(checked.revision, authored.id.unwrap());
        (checked, authored.id.unwrap())
    }

    fn consent_rumor(&self, signer: &Keys, body: String, created: u64) -> UnsignedEvent {
        rumor(signer, &self.founder.signer, 24866, body, created)
    }

    fn check_consent<'o>(
        &self,
        signed: &UnsignedEvent,
        author: &Keys,
        expires: u64,
        offer: &'o Offer,
        now: u64,
    ) -> Result<Consent<'o>> {
        let wrapped = wrap(author, &self.founder.signer, signed, expires);
        let result = open_consent(
            &wrapped.bytes,
            &self.founder.signer,
            offer,
            EXPECTED_SLOT,
            now,
        );
        if let Ok(checked) = &result {
            assert_eq!(checked.carrier, wrapped.id);
            assert_eq!(checked.flight.revision, signed.id.unwrap());
        }
        self.unchanged();
        result
    }

    fn refuse_consent(&self, offer: &Offer, text: String, expires: u64, error: Error, label: &str) {
        let signed = self.consent_rumor(&self.invitee.signer, text, self.at.0);
        let result = self.check_consent(&signed, &self.invitee.signer, expires, offer, self.at.0);
        assert_eq!(result.err(), Some(error), "{label}");
    }

    fn consent_negatives(
        &self,
        offer: &Offer,
        prepared: &Prepared,
        claim: &PackageClaim,
        alternate_owner: &Stage,
        alternate: &Prepared,
        expires: u64,
    ) {
        let outsider =
            self.consent_rumor(&alternate_owner.signer, claim.consent(expires), self.at.0);
        assert_eq!(
            self.check_consent(
                &outsider,
                &alternate_owner.signer,
                expires,
                offer,
                self.at.0
            )
            .err(),
            Some(Error::Envelope(OfferError::Seal)),
            "Consent authored and sealed by a different invitee"
        );
        let revision = offer.revision;
        self.refuse_consent(
            offer,
            alternate.claim(revision).consent(expires),
            expires,
            Error::Package,
            "native package belongs to a different account",
        );
        for (field, value) in [
            ("offer_revision", OTHER_ID),
            ("package_event_id", OTHER_ID),
            ("package_ref", OTHER_ID),
            ("package_slot", OTHER_SLOT),
        ] {
            let mut wrong = claim.clone();
            match field {
                "offer_revision" => wrong.offer_revision = value.into(),
                "package_event_id" => wrong.package_event_id = value.into(),
                "package_ref" => wrong.package_ref = value.into(),
                _ => wrong.package_slot = value.into(),
            }
            self.refuse_consent(
                offer,
                wrong.consent(expires),
                expires,
                Error::Binding,
                field,
            );
        }

        let other_slot = Prepared {
            package: prepared.package.clone(),
            public: sign_package(self.invitee, &prepared.package, self.at, OTHER_SLOT),
            slot: OTHER_SLOT,
        };
        self.refuse_consent(
            offer,
            other_slot.claim(revision).consent(expires),
            expires,
            Error::Package,
            "different genuine slot even with matching claim",
        );

        let signed_extra = sign(
            &self.invitee.signer,
            30443,
            prepared.public.content.clone(),
            prepared
                .public
                .tags
                .iter()
                .cloned()
                .map(|tag| Tag::parse(tag).unwrap())
                .chain([Tag::parse(["relays", RELAYS[0]]).unwrap()]),
            self.at.0,
        );
        let mut extra = claim.clone();
        extra.package_event_id = signed_extra.id.to_hex();
        extra.package = STANDARD.encode(serialize(
            &NostrTransportEvent::from_nostr_event(&signed_extra).unwrap(),
        ));
        self.refuse_consent(
            offer,
            extra.consent(expires),
            expires,
            Error::Package,
            "extra signed package route tag",
        );

        let canonical = claim.consent(expires);
        for (label, invalid) in [
            (
                "unknown body field",
                format!("{{\"unknown\":0,{}", &canonical[1..]),
            ),
            (
                "duplicate body field",
                format!("{{\"v\":2,{}", &canonical[1..]),
            ),
            ("missing body field", canonical.replacen("\"v\":2,", "", 1)),
            ("noncompact body", format!(" {canonical}")),
            (
                "reordered body",
                format!(
                    "{{\"expires_at\":{expires},\"v\":2,{}",
                    canonical.splitn(3, ',').nth(2).unwrap()
                ),
            ),
            ("wrong version", canonical.replacen("\"v\":2", "\"v\":1", 1)),
            (
                "uppercase event ID",
                canonical.replace(
                    &claim.package_event_id,
                    &claim.package_event_id.to_uppercase(),
                ),
            ),
        ] {
            self.refuse_consent(offer, invalid, expires, Error::Body, label);
        }
        let mut noncanonical = claim.clone();
        noncanonical.package =
            STANDARD.encode([b" ".as_slice(), &serialize(&prepared.public)].concat());
        self.refuse_consent(
            offer,
            noncanonical.consent(expires),
            expires,
            Error::Package,
            "noncompact signed package JSON",
        );
        let mut invalid_base64 = claim.clone();
        invalid_base64.package.push(' ');
        self.refuse_consent(
            offer,
            invalid_base64.consent(expires),
            expires,
            Error::Package,
            "noncanonical artifact encoding",
        );
    }

    fn signed_package_boundary(&self, prepared: &Prepared, claim: &PackageClaim) {
        // Native-lifetime metadata still uses the real wall clock, while the
        // invitation verifier can exercise the future boundary without sleeping.
        let end = key_package_metadata(&prepared.package).unwrap().not_after;
        let (offer, revision) = self.offer(end - 60, end - 30);
        let mut tail = claim.clone();
        tail.offer_revision = revision.to_hex();
        let expires = end;
        let signed = self.consent_rumor(&self.invitee.signer, tail.consent(expires), end - 30);
        assert!(
            self.check_consent(&signed, &self.invitee.signer, expires, &offer, end - 1)
                .is_ok()
        );
        assert_eq!(
            self.check_consent(&signed, &self.invitee.signer, expires, &offer, end)
                .err(),
            Some(Error::PackageLifetime),
            "native package expiry is exclusive even within wire skew"
        );
    }

    async fn check_delivery(
        &self,
        signed: &UnsignedEvent,
        author: &Keys,
        expires: u64,
        consent: &Consent<'_>,
    ) -> (Wrapped, Result<Delivery>) {
        let wrapped = wrap(author, &self.invitee.signer, signed, expires);
        let result = open_delivery(&wrapped.bytes, &self.invitee.signer, consent, self.at.0).await;
        self.unchanged();
        (wrapped, result)
    }

    async fn refuse_delivery(
        &self,
        claim: &DeliveryClaim,
        consent: &Consent<'_>,
        founder: &Keys,
        expires: u64,
        expected: Error,
        label: &str,
    ) {
        let signed = rumor(
            founder,
            &self.invitee.signer,
            24867,
            claim.body(expires),
            self.at.0,
        );
        let (_, result) = self
            .check_delivery(&signed, founder, expires, consent)
            .await;
        assert_eq!(result.err(), Some(expected), "{label}");
    }

    async fn delivery_binding_negatives(
        &self,
        claim: &DeliveryClaim,
        consent: &Consent<'_>,
        expires: u64,
    ) {
        let canonical = claim.body(expires);
        for (label, body, expected) in [
            (
                "Offer ID",
                canonical.replacen(OFFER_ID, OTHER_SLOT, 1),
                Error::Binding,
            ),
            (
                "Offer revision",
                canonical.replacen(&claim.package.offer_revision, OTHER_ID, 1),
                Error::Binding,
            ),
            (
                "package event ID",
                canonical.replacen(&claim.package.package_event_id, OTHER_ID, 1),
                Error::Binding,
            ),
            (
                "package reference",
                canonical.replacen(&claim.package.package_ref, OTHER_ID, 1),
                Error::Binding,
            ),
            (
                "package slot",
                canonical.replacen(SLOT, OTHER_SLOT, 1),
                Error::Binding,
            ),
            (
                "noncompact Delivery body",
                format!(" {canonical}"),
                Error::Body,
            ),
            (
                "wrong Delivery version",
                canonical.replacen("\"v\":2", "\"v\":1", 1),
                Error::Body,
            ),
            (
                "noncanonical Welcome Base64",
                canonical.replacen(&claim.welcome, &format!("{} ", claim.welcome), 1),
                Error::Welcome,
            ),
            (
                "oversized Welcome artifact",
                canonical.replacen(&claim.welcome, &STANDARD.encode(vec![0; 20 * 1024 + 1]), 1),
                Error::Size,
            ),
        ] {
            let founder = &self.founder.signer;
            let signed = rumor(founder, &self.invitee.signer, 24867, body, self.at.0);
            let (wrapped, result) = self
                .check_delivery(&signed, founder, expires, consent)
                .await;
            if expected == Error::Size {
                open_flight(
                    &wrapped.bytes,
                    &self.invitee.signer,
                    founder.public_key(),
                    DELIVERY,
                )
                .expect("oversized Welcome still fits the signed envelope");
            }
            assert_eq!(result.err(), Some(expected), "{label}");
            tokio::task::yield_now().await;
        }
    }

    async fn delivery_time_negatives(
        &self,
        claim: &DeliveryClaim,
        consent: &Consent<'_>,
        expires: u64,
    ) {
        let founder = &self.founder.signer;
        for (created, expires, label) in [
            (
                consent.flight.created_at - 1,
                expires,
                "Delivery before Consent",
            ),
            (
                consent.flight.expires_at,
                consent.flight.expires_at + 1,
                "Delivery at the exclusive Consent limit",
            ),
            (
                consent.flight.created_at,
                consent.flight.expires_at + 1,
                "Delivery expiration past the Consent",
            ),
        ] {
            let signed = rumor(
                founder,
                &self.invitee.signer,
                24867,
                claim.body(expires),
                created,
            );
            let (_, result) = self
                .check_delivery(&signed, founder, expires, consent)
                .await;
            assert_eq!(result.err(), Some(Error::Time), "{label}");
        }
        // Freshly opened Consent already expires no later than not_after.
        // Shorten only the checked package interval to isolate the Delivery
        // expiration check from the earlier signed Consent expiration gate.
        let shortened_package = Consent {
            offer: consent.offer,
            carrier: consent.carrier,
            flight: consent.flight,
            binding: consent.binding,
            package: consent.package.clone(),
            package_lifetime: consent.package_lifetime.start..expires - 1,
        };
        self.refuse_delivery(
            claim,
            &shortened_package,
            founder,
            expires,
            Error::PackageLifetime,
            "Delivery expiration past package not_after",
        )
        .await;
    }

    async fn delivery_negatives(
        &self,
        welcome: &TransportMessage,
        claim: &DeliveryClaim,
        consent: &Consent<'_>,
        other: &Stage,
        other_revision: EventId,
        expires: u64,
    ) {
        let founder = &self.founder.signer;
        let mut wrong_revision = claim.clone();
        wrong_revision.consent_revision = other_revision.to_hex();
        self.refuse_delivery(
            &wrong_revision,
            consent,
            founder,
            expires,
            Error::Binding,
            "separately valid Consent revision",
        )
        .await;
        self.refuse_delivery(
            claim,
            consent,
            &other.signer,
            expires,
            Error::Envelope(OfferError::Seal),
            "Delivery authored and sealed by a non-founder",
        )
        .await;

        let mut wrong_id = claim.clone();
        wrong_id.welcome_id = OTHER_ID.into();
        self.refuse_delivery(
            &wrong_id,
            consent,
            founder,
            expires,
            Error::Welcome,
            "claimed Welcome ID",
        )
        .await;
        let mut wrong_digest = claim.clone();
        wrong_digest.welcome_digest = OTHER_ID.into();
        self.refuse_delivery(
            &wrong_digest,
            consent,
            founder,
            expires,
            Error::Welcome,
            "claimed Welcome digest",
        )
        .await;

        let event: Event = serde_json::from_slice(&welcome.payload).unwrap();
        let native = nip59::extract_rumor_async(&SdkSigner(self.invitee.signer.clone()), &event)
            .await
            .unwrap();
        let wrong_recipient = native_wrap(native.rumor.clone(), self.founder, other).await;
        assert_eq!(
            wrong_recipient.envelope,
            TransportEnvelope::Welcome {
                recipient: other.account()
            }
        );
        self.refuse_delivery(
            &claim.clone().with_welcome(&wrong_recipient),
            consent,
            founder,
            expires,
            Error::Welcome,
            "genuine nested wrap for a different recipient",
        )
        .await;
        let wrong_sealer = native_wrap(native.rumor.clone(), other, self.invitee).await;
        self.refuse_delivery(
            &claim.clone().with_welcome(&wrong_sealer),
            consent,
            founder,
            expires,
            Error::Provenance,
            "native wrap with different authenticated sealer",
        )
        .await;
        let mut wrong_source = native.rumor;
        wrong_source.tags = Tags::from_list(
            wrong_source
                .tags
                .iter()
                .map(|tag| {
                    if tag.as_slice().first().is_some_and(|value| value == "e") {
                        Tag::parse(["e", OTHER_ID]).unwrap()
                    } else {
                        tag.clone()
                    }
                })
                .collect::<Vec<_>>(),
        );
        let wrong_package = native_wrap(wrong_source, self.founder, self.invitee).await;
        self.refuse_delivery(
            &claim.clone().with_welcome(&wrong_package),
            consent,
            founder,
            expires,
            Error::Provenance,
            "native rumor names a different package event",
        )
        .await;
    }
}

async fn native_wrap(
    mut rumor: UnsignedEvent,
    author: &Stage,
    recipient: &Stage,
) -> TransportMessage {
    rumor.pubkey = author.signer.public_key();
    rumor.id = None;
    let gift = gift_wrap_rumor(author.signer.clone(), recipient.signer.public_key(), rumor)
        .await
        .unwrap();
    gift.verify().unwrap();
    NostrTransportEvent::from_nostr_event(&gift)
        .unwrap()
        .to_transport_message()
        .unwrap()
}

fn check_time_and_caps(fixture: &Fixture<'_>, consent: &Consent<'_>) {
    assert_eq!(
        verify_time(1300, 1700, 1000),
        Ok(2600),
        "future skew inclusive"
    );
    assert_eq!(verify_time(1301, 1700, 1000), Err(Error::Time));
    assert_eq!(verify_time(1300, 1700, 1999), Ok(2600));
    assert_eq!(
        verify_time(1300, 1700, 2000),
        Err(Error::Time),
        "expiry skew exclusive"
    );
    assert_eq!(verify_time(1700, 1700, 1700), Err(Error::Time));
    assert_eq!(verify_time(1, 2, u64::MAX), Err(Error::Time));
    assert_eq!(verify_time(1, u64::MAX, 1), Err(Error::Time));
    assert_eq!(
        verify_time(1, u64::MAX - 300, 1),
        Err(Error::Time),
        "replay cutoff overflow"
    );

    let at = |created_at, expires_at| Flight {
        created_at,
        expires_at,
        ..consent.flight
    };
    assert_eq!(parent_time(at(20, 40), 20..40, Some(40)), Ok(()));
    assert_eq!(
        parent_time(at(39, 50), 20..40, None),
        Ok(()),
        "Consent can outlive Offer"
    );
    assert_eq!(
        parent_time(at(49, 50), 39..50, Some(50)),
        Ok(()),
        "Delivery can start after Offer expiry"
    );
    assert_eq!(parent_time(at(19, 40), 20..40, None), Err(Error::Time));
    assert_eq!(parent_time(at(40, 50), 20..40, None), Err(Error::Time));
    assert_eq!(parent_time(at(21, 41), 20..40, Some(40)), Err(Error::Time));
    assert_eq!(parent_time(at(20, 86_420), 20..40, None), Ok(()));
    assert_eq!(parent_time(at(20, 86_421), 20..40, None), Err(Error::Time));
    assert_eq!(
        parent_time(at(u64::MAX - 1, u64::MAX), 20..u64::MAX, None),
        Err(Error::Time)
    );

    assert_eq!(package_time(at(20, 40), &(20..40), 20), Ok(()));
    assert_eq!(package_time(at(39, 40), &(20..40), 39), Ok(()));
    assert_eq!(
        package_time(at(19, 40), &(20..40), 20),
        Err(Error::PackageLifetime)
    );
    assert_eq!(
        package_time(at(20, 40), &(20..40), 19),
        Err(Error::PackageLifetime)
    );
    assert_eq!(
        package_time(at(20, 40), &(20..40), 40),
        Err(Error::PackageLifetime)
    );
    assert_eq!(
        package_time(at(20, 41), &(20..40), 20),
        Err(Error::PackageLifetime)
    );
    fixture.unchanged();

    let founder = &fixture.founder.signer;
    assert_eq!(
        open_consent(
            &vec![b' '; 65_537],
            founder,
            consent.offer,
            EXPECTED_SLOT,
            fixture.at.0
        )
        .err(),
        Some(Error::Size)
    );
    fixture.unchanged();
    let signed = fixture.consent_rumor(
        &fixture.invitee.signer,
        "a".repeat(28 * 1024 + 1),
        fixture.at.0,
    );
    let framed = wrap(
        &fixture.invitee.signer,
        founder,
        &signed,
        consent.flight.expires_at,
    );
    assert_eq!(
        open_consent(
            &framed.bytes,
            founder,
            consent.offer,
            EXPECTED_SLOT,
            fixture.at.0
        )
        .err(),
        Some(Error::Size)
    );
    fixture.unchanged();
    assert!(artifact(&STANDARD.encode(vec![0; 20 * 1024]), Error::Package).is_ok());
    assert_eq!(
        artifact(&STANDARD.encode(vec![0; 20 * 1024 + 1]), Error::Package).err(),
        Some(Error::Size)
    );
    assert_eq!(
        artifact(&"A".repeat(27_309), Error::Package).err(),
        Some(Error::Size)
    );
    fixture.unchanged();
}

async fn verify_positive_replay(
    fixture: &Fixture<'_>,
    welcome: &TransportMessage,
    claim: &DeliveryClaim,
    consent: &Consent<'_>,
    expires: u64,
) {
    let founder = &fixture.founder.signer;
    let invitee = &fixture.invitee.signer;
    let text = claim.body(expires);
    let signed = rumor(founder, invitee, 24867, text.clone(), fixture.at.0);
    let (wrapped, result) = fixture
        .check_delivery(&signed, founder, expires, consent)
        .await;
    let checked = result.unwrap();
    assert_eq!(checked.carrier, wrapped.id);
    assert_eq!(checked.carrier_digest, fixture_digest(&wrapped.bytes));
    assert_eq!(checked.flight.revision, signed.id.unwrap());
    assert_eq!(checked.flight.created_at, fixture.at.0);
    assert_eq!(checked.flight.expires_at, expires);
    assert_eq!(checked.flight.replay_safe_until, expires + 900);
    assert_eq!(checked.consent_revision, consent.flight.revision);
    assert_eq!(checked.package, consent.binding);
    assert_eq!(
        checked.welcome_event_id.to_bytes().as_slice(),
        welcome.id.as_slice()
    );
    assert_eq!(checked.welcome_digest, fixture_digest(&welcome.payload));
    let native_event: Event = serde_json::from_slice(&welcome.payload).unwrap();
    let unwrapped = nip59::extract_rumor_async(&SdkSigner(invitee.clone()), &native_event)
        .await
        .unwrap();
    assert_eq!(
        checked.welcome_rumor_id,
        unwrapped.rumor.compute_id().to_bytes()
    );
    let native_payload = STANDARD.decode(unwrapped.rumor.content).unwrap();
    assert_eq!(
        checked.normalized_welcome_digest,
        fixture_digest(&native_payload)
    );
    assert_ne!(checked.welcome_digest, checked.normalized_welcome_digest);
    assert_ne!(checked.carrier_digest, checked.welcome_digest);
    assert_ne!(checked.carrier_digest, checked.normalized_welcome_digest);

    let replay = open_delivery(&wrapped.bytes, invitee, consent, fixture.at.0)
        .await
        .unwrap();
    assert_eq!(replay, checked);
    fixture.unchanged();
    let (changed, result) = fixture
        .check_delivery(&signed, founder, expires, consent)
        .await;
    let rewrapped = result.unwrap();
    assert_ne!(rewrapped.carrier, checked.carrier);
    assert_ne!(rewrapped.carrier_digest, checked.carrier_digest);
    assert_eq!(
        rewrapped,
        Delivery {
            carrier: changed.id,
            carrier_digest: fixture_digest(&changed.bytes),
            ..checked
        },
    );

    let sizes = wrapped.sizes;
    eprintln!(
        "peer_v2 Delivery bytes frame={} outer_content={} seal={} seal_content={} rumor={} body={} welcome={} normalized_welcome={}",
        wrapped.bytes.len(),
        sizes.outer_content,
        sizes.seal,
        sizes.seal_content,
        sizes.rumor,
        text.len(),
        welcome.payload.len(),
        native_payload.len(),
    );
}

async fn run_transcript() {
    let at = Timestamp(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    );
    let root = private_child(&std::env::temp_dir());
    let invitee = Stage::new(root.path());
    let founder = Stage::new(root.path());
    let outsider = Stage::new(root.path());
    // SQLite and the descriptor checks are synchronous. Yield between the
    // bounded stages so the enclosing timeout observes its deadline.
    let (prepared, closed) = stage_package(&invitee, at, SLOT);
    tokio::task::yield_now().await;
    let (alternate, _) = stage_package(&outsider, at, SLOT);
    tokio::task::yield_now().await;
    let before = invitee.inspect_copy(&closed, root.path());
    tokio::task::yield_now().await;
    let fixture = Fixture {
        founder: &founder,
        invitee: &invitee,
        closed: &closed,
        at,
        count: 0.into(),
    };

    let (offer, offer_revision) = fixture.offer(at.0, at.0);
    let consent_expiry = at.0 + 120;
    let delivery_expiry = at.0 + 60;
    let claim = prepared.claim(offer_revision);
    let signed = fixture.consent_rumor(&invitee.signer, claim.consent(consent_expiry), at.0);
    let consent = fixture
        .check_consent(&signed, &invitee.signer, consent_expiry, &offer, at.0)
        .unwrap();
    assert_eq!(consent.flight.replay_safe_until, consent_expiry + 900);
    assert_eq!(consent.binding.slot, EXPECTED_SLOT);
    let second_expiry = consent_expiry - 1;
    let alternate_signed =
        fixture.consent_rumor(&invitee.signer, claim.consent(second_expiry), at.0);
    let second = fixture
        .check_consent(
            &alternate_signed,
            &invitee.signer,
            second_expiry,
            &offer,
            at.0,
        )
        .unwrap();
    assert_ne!(second.flight.revision, consent.flight.revision);
    assert_eq!(second.binding, consent.binding);
    fixture.consent_negatives(
        &offer,
        &prepared,
        &claim,
        &outsider,
        &alternate,
        consent_expiry,
    );
    fixture.signed_package_boundary(&prepared, &claim);
    check_time_and_caps(&fixture, &consent);
    tokio::task::yield_now().await;

    let (_, welcome) = create_welcome(&founder, &invitee, &consent, &prepared, at).await;
    tokio::task::yield_now().await;
    let delivery = DeliveryClaim {
        package: claim,
        consent_revision: signed.id.unwrap().to_hex(),
        welcome_id: String::new(),
        welcome_digest: String::new(),
        welcome: String::new(),
    }
    .with_welcome(&welcome);
    verify_positive_replay(&fixture, &welcome, &delivery, &consent, delivery_expiry).await;
    tokio::task::yield_now().await;
    fixture
        .delivery_binding_negatives(&delivery, &consent, delivery_expiry)
        .await;
    fixture
        .delivery_time_negatives(&delivery, &consent, delivery_expiry)
        .await;
    tokio::task::yield_now().await;
    fixture
        .delivery_negatives(
            &welcome,
            &delivery,
            &consent,
            &outsider,
            alternate_signed.id.unwrap(),
            delivery_expiry,
        )
        .await;

    tokio::task::yield_now().await;
    let after = invitee.inspect_copy(&closed, root.path());
    tokio::task::yield_now().await;
    assert!(
        before.as_slice() == after.as_slice(),
        "typed lifecycle record changed on disk"
    );
    eprintln!(
        "peer_v2 unchanged original checks={} keyed read-only snapshots=2",
        fixture.count.get()
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "offline Linux proof with real MDK and disposable SQLCipher state"]
async fn peer_v2_exact_consent_delivery_native() {
    let limit = Duration::from_secs(90);
    let started = Instant::now();
    tokio::time::timeout(limit, run_transcript())
        .await
        .expect("offline transcript exceeded its cooperative deadline");
    assert!(
        started.elapsed() <= limit,
        "offline transcript exceeded its elapsed-time budget"
    );
}
