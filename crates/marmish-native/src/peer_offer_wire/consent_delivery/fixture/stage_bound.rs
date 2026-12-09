//! Stage-bound retirement-free fixture. The controller and MDK commits are separate.

use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;

use async_trait::async_trait;
use cgka_traits::app_components::decode_nostr_routing_v1;
use cgka_traits::engine::{EpochPin, GroupEvent};
use cgka_traits::error::PeelerError;
use cgka_traits::group_context::GroupContextSnapshot;
use cgka_traits::ingest::{IngestOutcome, PeeledMessage};
use cgka_traits::message::{MessageState, StoredMessagePayload};
use cgka_traits::storage::{GroupStorage, MessageStorage};
use cgka_traits::transport::EncryptedPayload;
use cgka_traits::{TransportDelivery, TransportDeliveryPlane, TransportDeliverySource};
use fs2::FileExt;
use rusqlite::{OptionalExtension, TransactionBehavior, params};

use super::*;

type Id = [u8; 32];
type LocalResult<T> = std::result::Result<T, Refusal>;
const CLASS: &str = "FixtureNativeStageV1";
const DAY: u64 = 86_400;
const HOUR: u64 = 3600;
const SCHEMA: &str = "CREATE TABLE stage_bound (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    class TEXT NOT NULL CHECK (class = 'FixtureNativeStageV1'),
    context BLOB NOT NULL,
    generation BLOB,
    stage BLOB,
    candidate BLOB,
    high_water INTEGER NOT NULL,
    provisioned INTEGER,
    hold INTEGER,
    started INTEGER,
    cap INTEGER,
    cutoff INTEGER,
    state TEXT NOT NULL CHECK (state IN ('Empty','Provisioned','Held','JoinStarted')),
    charged INTEGER NOT NULL CHECK (charged IN (0,1)),
    CHECK ((state = 'Empty') = (charged = 0)),
    CHECK ((stage IS NULL) = (charged = 0)),
    CHECK ((generation IS NULL) = (charged = 0)),
    CHECK ((provisioned IS NULL) = (charged = 0)),
    CHECK ((cutoff IS NULL) = (charged = 0)),
    CHECK ((candidate IS NULL) = (state IN ('Empty','Provisioned'))),
    CHECK ((hold IS NULL) = (candidate IS NULL)),
    CHECK ((started IS NULL) = (state != 'JoinStarted')),
    CHECK ((cap IS NULL) = (started IS NULL))
) STRICT";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    Storage,
    Busy,
    Context,
    Binding,
    Deadline,
    Clock,
    State,
    Poisoned,
    CommitUnknown,
}

impl From<rusqlite::Error> for Refusal {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}

impl From<std::io::Error> for Refusal {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}

fn random_id() -> Id {
    let mut id = [0; 32];
    getrandom::fill(&mut id).unwrap();
    assert_ne!(id, [0; 32]);
    id
}

#[derive(Serialize, Clone, PartialEq, Eq)]
struct Context {
    profile: Id,
    namespace: Id,
    account: Id,
}

#[derive(Serialize, Clone, PartialEq, Eq)]
struct StageBinding {
    context: Context,
    generation: Id,
    device: u64,
    inode: u64,
    size: u64,
    stage_digest: Id,
    founder: Id,
    recipient: Id,
    purpose: &'static str,
    room: [u8; 16],
    group: Vec<u8>,
    transport_group: Id,
    relays: Vec<String>,
    offer_id: [u8; 16],
    offer_revision: Id,
    offer_times: [u64; 3],
    consent_revision: Id,
    consent_times: [u64; 3],
    package_event: Id,
    package_ref: Id,
    package_slot: [u8; 16],
    package_artifact_digest: Id,
    package_digest: Id,
    package_lifetime: [u64; 2],
}

#[derive(Serialize, Clone, PartialEq, Eq)]
struct Candidate {
    revision: Id,
    times: [u64; 3],
    carrier: Id,
    carrier_digest: Id,
    welcome: Id,
    welcome_digest: Id,
    native_rumor: Id,
    normalized_digest: Id,
    source: String,
    recipient: Id,
}

impl Candidate {
    fn matches_message(&self, message: &TransportMessage) -> bool {
        message.source.0 == self.source
            && message.id.as_slice() == self.welcome
            && matches!(&message.envelope, TransportEnvelope::Welcome { recipient }
                if recipient.as_slice() == self.recipient)
            && fixture_digest(&message.payload) == self.welcome_digest
    }
}

struct Admission {
    stage: StageBinding,
    candidate: Candidate,
    group: GroupId,
    route: NostrRoutingV1,
}

impl Admission {
    fn checked(
        context: &Context,
        closed: &ClosedStage,
        prepared: &Prepared,
        consent: &Consent<'_>,
        delivery: &Delivery,
        group: GroupId,
        message: &TransportMessage,
    ) -> Self {
        let offer = consent.offer;
        let recipient = offer.recipient.to_bytes();
        assert_eq!(context.account, recipient);
        assert_ne!(group.as_slice(), offer.transport_group_id.as_slice());
        assert_eq!(delivery.consent_revision, consent.flight.revision);
        assert_eq!(delivery.package, consent.binding);
        let candidate = Candidate {
            revision: delivery.flight.revision.to_bytes(),
            times: [
                delivery.flight.created_at,
                delivery.flight.expires_at,
                delivery.flight.replay_safe_until,
            ],
            carrier: delivery.carrier.to_bytes(),
            carrier_digest: delivery.carrier_digest,
            welcome: delivery.welcome_event_id.to_bytes(),
            welcome_digest: delivery.welcome_digest,
            native_rumor: delivery.welcome_rumor_id,
            normalized_digest: delivery.normalized_welcome_digest,
            source: message.source.0.clone(),
            recipient,
        };
        assert!(candidate.matches_message(message));
        let event: Event = serde_json::from_slice(&message.payload).unwrap();
        assert!(
            NostrTransportEvent::from_nostr_event(&event)
                .unwrap()
                .to_transport_message()
                .unwrap()
                == *message
        );
        assert_eq!(consent.package.bytes, prepared.package.bytes);
        assert_eq!(prepared.public.id, ::hex::encode(consent.binding.event_id));
        assert_eq!(prepared.slot, ::hex::encode(consent.binding.slot));
        let route = NostrRoutingV1::new(offer.transport_group_id, offer.relays.clone()).unwrap();
        let stage = StageBinding {
            context: context.clone(),
            generation: random_id(),
            device: closed.device,
            inode: closed.inode,
            size: closed.size,
            stage_digest: closed.hash,
            founder: offer.author.to_bytes(),
            recipient,
            purpose: "marmish/peer/1",
            room: offer.room_id,
            group: group.as_slice().to_vec(),
            transport_group: offer.transport_group_id,
            relays: offer.relays.clone(),
            offer_id: offer.offer_id,
            offer_revision: offer.revision.to_bytes(),
            offer_times: [offer.created_at, offer.expires_at, offer.replay_safe_until],
            consent_revision: consent.flight.revision.to_bytes(),
            consent_times: [
                consent.flight.created_at,
                consent.flight.expires_at,
                consent.flight.replay_safe_until,
            ],
            package_event: consent.binding.event_id,
            package_ref: consent.binding.reference,
            package_slot: consent.binding.slot,
            package_artifact_digest: fixture_digest(&serialize(&prepared.public)),
            package_digest: fixture_digest(&consent.package.bytes),
            package_lifetime: [consent.package_lifetime.start, consent.package_lifetime.end],
        };
        Self {
            stage,
            candidate,
            group,
            route,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Row {
    generation: Option<Vec<u8>>,
    stage: Option<Vec<u8>>,
    candidate: Option<Vec<u8>>,
    high_water: u64,
    provisioned: Option<u64>,
    hold: Option<u64>,
    started: Option<u64>,
    cap: Option<u64>,
    cutoff: Option<u64>,
    state: String,
    charged: bool,
}

struct Journal {
    db: Connection,
    _lease: File,
}

struct FreshOwner<'a> {
    journal: Journal,
    context: &'a Context,
    poisoned: bool,
}

struct Inspection(Journal);

fn open_journal(
    root: &Path,
    key: &SqlCipherKey,
    context: &Context,
    create: bool,
) -> LocalResult<Journal> {
    let lease = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(create)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(root.join("stage-bound.lock"))?;
    FileExt::try_lock_exclusive(&lease).map_err(|_| Refusal::Busy)?;
    let path = root.join("stage-bound.sqlite");
    if create {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
    }
    let meta = path.symlink_metadata()?;
    if !meta.is_file()
        || meta.mode() & 0o7777 != 0o600
        || meta.nlink() != 1
        || (!create && meta.len() == 0)
    {
        return Err(Refusal::Storage);
    }
    marmish_engine::initialize_storage().map_err(|_| Refusal::Storage)?;
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    open_hardened_sqlcipher(&db, key, SqlCipherHardening::cipher_only())
        .map_err(|_| Refusal::Storage)?;
    let mode: String = db.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if mode != "delete" {
        return Err(Refusal::Storage);
    }
    db.pragma_update(None, "synchronous", "FULL")?;
    let synchronous: u8 = db.pragma_query_value(None, "synchronous", |row| row.get(0))?;
    if synchronous != 2 {
        return Err(Refusal::Storage);
    }
    let encoded = serialize(context);
    if create {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(SCHEMA, [])?;
        tx.execute(
            "INSERT INTO stage_bound(singleton,class,context,high_water,state,charged)
             VALUES(1,?1,?2,0,'Empty',0)",
            params![CLASS, encoded],
        )?;
        tx.commit()?;
    }
    let schema: Vec<String> = db
        .prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if schema.as_slice() != [SCHEMA] {
        return Err(Refusal::Storage);
    }
    let identity: (String, Vec<u8>) = db.query_row(
        "SELECT class,context FROM stage_bound WHERE singleton=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if identity.0 != CLASS || identity.1 != encoded {
        return Err(Refusal::Context);
    }
    Ok(Journal { db, _lease: lease })
}

fn read_row(db: &Connection) -> LocalResult<Row> {
    Ok(db.query_row(
        "SELECT generation,stage,candidate,high_water,provisioned,hold,started,cap,cutoff,state,charged
         FROM stage_bound WHERE singleton=1",
        [],
        |row| {
            let from_sql_time = |index, value| {
                u64::try_from(value)
                    .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, value))
            };
            let optional_time = |index| {
                row.get::<_, Option<i64>>(index)?
                    .map(|value| from_sql_time(index, value))
                    .transpose()
            };
            Ok(Row {
                generation: row.get(0)?,
                stage: row.get(1)?,
                candidate: row.get(2)?,
                high_water: from_sql_time(3, row.get::<_, i64>(3)?)?,
                provisioned: optional_time(4)?,
                hold: optional_time(5)?,
                started: optional_time(6)?,
                cap: optional_time(7)?,
                cutoff: optional_time(8)?,
                state: row.get(9)?,
                charged: row.get(10)?,
            })
        },
    )?)
}

fn sql_time(value: u64) -> LocalResult<i64> {
    i64::try_from(value).map_err(|_| Refusal::Deadline)
}

fn checked_add(value: u64, amount: u64) -> LocalResult<u64> {
    value
        .checked_add(amount)
        .filter(|v| i64::try_from(*v).is_ok())
        .ok_or(Refusal::Deadline)
}

fn skewed(value: u64) -> LocalResult<u64> {
    value.checked_sub(300).ok_or(Refusal::Deadline)
}

fn qualify_stage_time(stage: &StageBinding, now: u64) -> LocalResult<(u64, u64)> {
    let [created, expiry, replay] = stage.offer_times;
    let [begin, end] = stage.package_lifetime;
    let provisioned = expiry.min(checked_add(now, HOUR)?).min(skewed(end)?);
    let cutoff = replay
        .max(stage.consent_times[2])
        .max(checked_add(end, 300)?);
    if created > checked_add(now, 300)?
        || checked_add(created, DAY)? != expiry
        || checked_add(expiry, 900)? != replay
        || now < begin
        || now >= provisioned
        || end > checked_add(now, 30 * DAY)?
        || cutoff > checked_add(now, 31 * DAY + 900)?
    {
        return Err(Refusal::Deadline);
    }
    Ok((provisioned, cutoff))
}

fn live_sample(row: &Row, stage: &StageBinding, now: u64) -> LocalResult<()> {
    if now < row.high_water {
        return Err(Refusal::Clock);
    }
    let [begin, end] = stage.package_lifetime;
    if !(begin..end).contains(&now) {
        return Err(Refusal::Deadline);
    }
    Ok(())
}

fn exactly_one(count: usize) -> LocalResult<()> {
    if count != 1 {
        return Err(Refusal::State);
    }
    Ok(())
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Ack {
    Deliver,
    Lose,
}

struct Permit<'a> {
    _owner: &'a mut Journal,
    admission: &'a Admission,
}

impl<'context> FreshOwner<'context> {
    fn create(root: &Path, key: &SqlCipherKey, context: &'context Context) -> LocalResult<Self> {
        Ok(Self {
            journal: open_journal(root, key, context, true)?,
            context,
            poisoned: false,
        })
    }

    fn ready(&self) -> LocalResult<()> {
        if self.poisoned {
            return Err(Refusal::Poisoned);
        }
        Ok(())
    }

    fn row(&self) -> LocalResult<Row> {
        self.ready()?;
        read_row(&self.journal.db)
    }

    fn reserve(&mut self, admission: &Admission, now: u64) -> LocalResult<()> {
        self.ready()?;
        let stage = &admission.stage;
        if &stage.context != self.context {
            return Err(Refusal::Context);
        }
        let (provisioned, cutoff) = qualify_stage_time(stage, now)?;
        let tx = self
            .journal
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        exactly_one(tx.execute(
            "UPDATE stage_bound SET generation=?1,stage=?2,high_water=?3,provisioned=?4,
                 cutoff=?5,state='Provisioned',charged=1
             WHERE singleton=1 AND class=?6 AND context=?7 AND state='Empty' AND charged=0",
            params![
                stage.generation.as_slice(),
                serialize(stage),
                sql_time(now)?,
                sql_time(provisioned)?,
                sql_time(cutoff)?,
                CLASS,
                serialize(self.context)
            ],
        )?)?;
        tx.commit()?;
        Ok(())
    }

    fn admit(&mut self, admission: &Admission, now: u64) -> LocalResult<()> {
        self.ready()?;
        let stage = &admission.stage;
        let candidate = &admission.candidate;
        let stage_bytes = serialize(stage);
        let tx = self
            .journal
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = read_row(&tx)?;
        if &stage.context != self.context
            || row.stage.as_ref() != Some(&stage_bytes)
            || candidate.recipient != stage.recipient
        {
            return Err(Refusal::Binding);
        }
        live_sample(&row, stage, now)?;
        let [_, expiry, replay] = candidate.times;
        let cutoff = row.cutoff.ok_or(Refusal::State)?.max(replay);
        let provisioned = row.provisioned.ok_or(Refusal::State)?;
        let hold = provisioned
            .min(skewed(expiry)?)
            .min(skewed(stage.package_lifetime[1])?)
            .min(checked_add(now, HOUR)?);
        if now >= hold || checked_add(expiry, 900)? != replay {
            return Err(Refusal::Deadline);
        }
        exactly_one(tx.execute(
            "UPDATE stage_bound SET candidate=?1,high_water=?2,hold=?3,cutoff=?4,state='Held'
             WHERE singleton=1 AND class=?5 AND context=?6 AND generation=?7 AND stage=?8
             AND state='Provisioned' AND charged=1 AND candidate IS NULL AND provisioned=?9",
            params![
                serialize(candidate),
                sql_time(now)?,
                sql_time(hold)?,
                sql_time(cutoff)?,
                CLASS,
                serialize(self.context),
                stage.generation.as_slice(),
                stage_bytes,
                sql_time(provisioned)?
            ],
        )?)?;
        tx.commit()?;
        Ok(())
    }

    fn start<'a>(
        &'a mut self,
        admission: &'a Admission,
        now: u64,
        ack: Ack,
    ) -> LocalResult<Permit<'a>> {
        self.ready()?;
        let stage = &admission.stage;
        let stage_bytes = serialize(stage);
        let candidate_bytes = serialize(&admission.candidate);
        let tx = self
            .journal
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = read_row(&tx)?;
        if &stage.context != self.context
            || row.stage.as_ref() != Some(&stage_bytes)
            || row.candidate.as_ref() != Some(&candidate_bytes)
        {
            return Err(Refusal::Binding);
        }
        live_sample(&row, stage, now)?;
        let hold = row.hold.ok_or(Refusal::State)?;
        let cap = skewed(admission.candidate.times[1])?
            .min(skewed(stage.package_lifetime[1])?)
            .min(checked_add(now, DAY)?);
        if now >= hold || now >= cap {
            return Err(Refusal::Deadline);
        }
        exactly_one(tx.execute(
            "UPDATE stage_bound SET state='JoinStarted',started=?1,cap=?2,high_water=?1
             WHERE singleton=1 AND class=?3 AND context=?4 AND generation=?5 AND stage=?6
             AND candidate=?7 AND hold=?8 AND state='Held' AND charged=1 AND ?1 < hold",
            params![
                sql_time(now)?,
                sql_time(cap)?,
                CLASS,
                serialize(self.context),
                stage.generation.as_slice(),
                stage_bytes,
                candidate_bytes,
                sql_time(hold)?
            ],
        )?)?;
        if tx.commit().is_err() || ack == Ack::Lose {
            self.poisoned = true;
            return Err(Refusal::CommitUnknown);
        }
        Ok(Permit {
            _owner: &mut self.journal,
            admission,
        })
    }
}

impl Inspection {
    fn open(root: &Path, key: &SqlCipherKey, context: &Context) -> LocalResult<Self> {
        open_journal(root, key, context, false).map(Self)
    }

    fn replay(&self, admission: &Admission, candidate: &Candidate) -> LocalResult<Row> {
        let row = read_row(&self.0.db)?;
        if row.stage.as_ref() != Some(&serialize(&admission.stage))
            || row.candidate.as_ref() != Some(&serialize(candidate))
        {
            return Err(Refusal::Binding);
        }
        if row.state != "JoinStarted" || !row.charged {
            return Err(Refusal::State);
        }
        Ok(row)
    }
}

struct ProvenanceWelcome {
    candidate: Candidate,
    founder: Id,
    package_event: Id,
    inner: NostrMlsPeeler,
}

struct WelcomeOnly(Option<ProvenanceWelcome>);

fn unexpected() -> PeelerError {
    PeelerError::Malformed("stage-bound fixture transport mismatch".into())
}

#[async_trait]
impl TransportPeeler for WelcomeOnly {
    async fn peel_welcome(
        &self,
        message: &TransportMessage,
    ) -> std::result::Result<PeeledMessage, PeelerError> {
        let gate = self.0.as_ref().ok_or_else(unexpected)?;
        if !gate.candidate.matches_message(message) {
            return Err(unexpected());
        }
        let (message, provenance) = gate.inner.peel_welcome_with_provenance(message).await?;
        let PeeledContent::Welcome {
            bytes,
            key_package_event_id,
            ..
        } = &message.content
        else {
            return Err(unexpected());
        };
        if message.sender.as_ref().map(MemberId::as_slice) != Some(gate.founder.as_slice())
            || provenance.key_package_event_id != gate.package_event
            || key_package_event_id.as_ref().map(MessageId::as_slice)
                != Some(gate.package_event.as_slice())
            || provenance.rumor_event_id != gate.candidate.native_rumor
            || fixture_digest(bytes) != gate.candidate.normalized_digest
        {
            return Err(unexpected());
        }
        Ok(message)
    }

    async fn peel_group_message(
        &self,
        _: &TransportMessage,
        _: &GroupContextSnapshot,
    ) -> std::result::Result<PeeledMessage, PeelerError> {
        Err(unexpected())
    }

    async fn wrap_group_message(
        &self,
        _: &EncryptedPayload,
        _: &GroupContextSnapshot,
    ) -> std::result::Result<TransportMessage, PeelerError> {
        Err(unexpected())
    }

    async fn wrap_welcome(
        &self,
        _: &EncryptedPayload,
        _: &MemberId,
    ) -> std::result::Result<TransportMessage, PeelerError> {
        Err(unexpected())
    }
    // The locked trait's metadata-aware wrap defaults call these refusing methods.
}

struct Joined<'a> {
    stage: &'a Stage,
    admission: &'a Admission,
    welcome: &'a TransportMessage,
    closed: ClosedStage,
    epoch: EpochPin,
    own_leaf_hash: Vec<u8>,
    at: Timestamp,
}

struct PendingReceipt {
    closed: ClosedStage,
    welcome: MessageId,
}

fn expected_event(admission: &Admission, event: &GroupEvent) {
    assert!(matches!(
        event,
        GroupEvent::GroupJoined {
            group_id,
            via_welcome,
            welcomer: Some(welcomer),
            explicitly_confirmed: false,
        } if group_id == &admission.group
            && via_welcome.as_slice() == admission.candidate.welcome
            && welcomer.as_slice() == admission.stage.founder
    ));
}

impl<'a> Permit<'a> {
    async fn ingest(
        self,
        stage: &'a Stage,
        welcome: &'a TransportMessage,
        at: Timestamp,
        calls: &mut u8,
    ) -> Joined<'a> {
        let admission = self.admission;
        let binding = &admission.stage;
        let closed = ClosedStage {
            device: binding.device,
            inode: binding.inode,
            size: binding.size,
            hash: binding.stage_digest,
        };
        assert!(stage.account().as_slice() == binding.recipient);
        closed.check(&stage.path());
        assert!(admission.candidate.matches_message(welcome));

        let peeler = WelcomeOnly(Some(ProvenanceWelcome {
            candidate: admission.candidate.clone(),
            founder: binding.founder,
            package_event: binding.package_event,
            inner: NostrMlsPeeler::new().with_welcome_signer_arc(stage.signer.clone()),
        }));
        let (storage, mut session) = stage.open_with_peeler(at, Box::new(peeler));
        let delivery = TransportDelivery {
            account_id: stage.account(),
            group_id_hint: None,
            received_at: at,
            source: TransportDeliverySource {
                transport: welcome.source.clone(),
                plane: TransportDeliveryPlane::AccountInbox,
                endpoint: None,
                subscription_id: None,
                wire: None,
            },
            message: welcome.clone(),
        };
        *calls += 1;
        let result = session
            .ingest_delivery(&delivery)
            .await
            .expect("sole proven native ingress");
        assert!(matches!(result.outcome, IngestOutcome::Processed));
        assert!(!result.left_object_unpersisted && result.valid_proposal_groups.is_empty());
        let effects = result.effects;
        assert!(
            effects.publish.is_empty()
                && effects.queued.is_empty()
                && effects.pending_convergence.is_empty()
        );
        let [event] = effects.events.as_slice() else {
            panic!("single writer join receipt")
        };
        expected_event(admission, event);
        let epoch = session.epoch_pin(&admission.group).unwrap();
        let own_leaf_hash = session.own_leaf_hash(&admission.group).unwrap();
        drop(session);
        storage.close().unwrap();
        let after = ClosedStage::read(&stage.path());
        assert_eq!((after.device, after.inode), (closed.device, closed.inode));
        Joined {
            stage,
            admission,
            welcome,
            closed: after,
            epoch,
            own_leaf_hash,
            at,
        }
    }
}

impl Joined<'_> {
    fn observe(self, prepared: &Prepared) -> PendingReceipt {
        self.closed.check(&self.stage.path());
        let (storage, mut session) = self
            .stage
            .open_with_peeler(self.at, Box::new(WelcomeOnly(None)));
        let group = &self.admission.group;
        let binding = &self.admission.stage;
        let message = storage
            .get_message(&self.welcome.id)
            .expect("cold stored Welcome");
        assert!(
            message.state == MessageState::Processed
                && message.group_id == *group
                && message.id == self.welcome.id
        );
        let stored = StoredMessagePayload::decode(&message.payload).unwrap();
        let raw = stored.as_raw_transport().unwrap();
        assert!(raw == self.welcome);
        assert_eq!(
            fixture_digest(&raw.payload),
            self.admission.candidate.welcome_digest
        );
        assert!(storage.has_ingress_dedup_marker(&self.welcome.id).unwrap());
        let events = storage.list_pending_application_events().unwrap();
        let [event] = events.as_slice() else {
            panic!("single durable pending receipt")
        };
        expected_event(self.admission, event);

        assert!(storage.list_groups().unwrap().as_slice() == [group.clone()]);
        let record = session.group_record(group).unwrap();
        assert!(record.protocol_profile == ProtocolProfile::Current && !record.removed);
        assert_eq!(
            record.name,
            format!("{}/{}", binding.purpose, ::hex::encode(binding.room))
        );
        assert_eq!(record.description, "offline V2 custody fixture");
        let route = session
            .app_component(group, NOSTR_ROUTING_COMPONENT_ID)
            .unwrap()
            .unwrap();
        assert!(decode_nostr_routing_v1(&route).unwrap() == self.admission.route);
        let roster = session.canonical_group_membership(group).unwrap();
        assert!(roster.local_leaf_active);
        assert_eq!(roster.member_leaves.len(), 2);
        let mut members = roster
            .member_leaves
            .iter()
            .map(|leaf| leaf.member.as_slice())
            .collect::<Vec<_>>();
        members.sort_unstable();
        let mut expected = [binding.founder.as_slice(), binding.recipient.as_slice()];
        expected.sort_unstable();
        assert!(members == expected);
        let admins = session.admin_pubkeys(group).unwrap();
        assert_eq!(admins.len(), 1);
        assert!(admins[0].as_slice() == binding.founder);
        assert!(session.epoch_pin(group).unwrap() == self.epoch);
        assert!(session.own_leaf_hash(group).unwrap() == self.own_leaf_hash);
        assert!(!session.has_queued_outbound_intents(group).unwrap());

        let lifecycle = session.key_package_lifecycle().unwrap().unwrap();
        let pending = lifecycle.pending_replacement.as_ref().unwrap();
        assert_eq!(pending.key_package_ref, binding.package_ref);
        assert_eq!(pending.consumed_at, Some(self.at));
        assert!(lifecycle.last_consumed_key_package_ref.is_none());
        assert_eq!(pending.key_package.bytes, prepared.package.bytes);
        let signed = pending.signed_event.as_ref().unwrap();
        assert!(signed.id.as_slice() == binding.package_event);
        assert_eq!(
            fixture_digest(&signed.bytes),
            binding.package_artifact_digest
        );
        assert!(
            pending
                .targets
                .iter()
                .all(|target| target.attempt_count == 0
                    && target.state == TransportFanoutAttemptState::Unattempted)
        );
        let bundles = session.durably_owned_key_packages().unwrap();
        assert_eq!(bundles.len(), 1);
        assert_eq!(bundles[0].bytes, prepared.package.bytes);
        assert!(key_package_metadata(&bundles[0]).unwrap().last_resort);
        assert!(session.outbound_fanouts().unwrap().is_empty());
        assert!(session.tracked_outbound_welcome_ids().unwrap().is_empty());

        let replay = session.drain();
        assert!(
            replay.events == events
                && replay.publish.is_empty()
                && replay.queued.is_empty()
                && replay.pending_convergence.is_empty()
        );
        assert!(session.drain().is_empty());
        assert!(storage.list_pending_application_events().unwrap() == events);
        drop(session);
        storage.close().unwrap();
        let closed = ClosedStage::read(&self.stage.path());
        assert_eq!(
            (closed.device, closed.inode),
            (self.closed.device, self.closed.inode)
        );
        PendingReceipt {
            closed,
            welcome: self.welcome.id.clone(),
        }
    }
}

fn read_joined_copy(
    stage: &Stage,
    pending: &PendingReceipt,
    group: &GroupId,
    root: &Path,
) -> [Id; 4] {
    pending.closed.check(&stage.path());
    let scratch = private_child(root);
    let copy = scratch.path().join("joined.sqlite");
    fs::copy(stage.path(), &copy).unwrap();
    let witness = ClosedStage::read(&copy);
    assert_eq!(witness.hash, pending.closed.hash);
    let db = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    open_hardened_sqlcipher(&db, &stage.key, SqlCipherHardening::cipher_only()).unwrap();
    let journal: String = db
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_eq!(journal, "delete");
    for table in [
        "cgka_groups",
        "cgka_messages",
        "pending_application_events",
        "cgka_key_package_lifecycle",
    ] {
        let count: u32 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1, "{table}");
    }
    let marker: Option<u8> = db
        .query_row(
            "SELECT 1 FROM cgka_ingress_dedup WHERE id=?1",
            [pending.welcome.as_slice()],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    assert_eq!(marker, Some(1));
    let group_id = group.as_slice();
    let group_parameter = params![group_id];
    let ids = params![group_id, pending.welcome.as_slice()];
    let coords = [
        (
            "SELECT record FROM cgka_groups WHERE id=?1",
            group_parameter,
        ),
        (
            "SELECT payload FROM cgka_messages WHERE group_id=?1 AND id=?2",
            ids,
        ),
        (
            "SELECT record FROM pending_application_events WHERE group_id=?1 AND message_id=?2",
            ids,
        ),
        (
            "SELECT record FROM cgka_key_package_lifecycle WHERE singleton=1",
            &[][..],
        ),
    ];
    let records = coords.map(|(sql, parameters)| {
        let bytes = Zeroizing::new(
            db.query_row(sql, parameters, |r| r.get::<_, Vec<u8>>(0))
                .unwrap(),
        );
        fixture_digest(&bytes)
    });
    db.close().unwrap();
    witness.check(&copy);
    scratch.close().unwrap();
    pending.closed.check(&stage.path());
    records
}

fn sample_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

async fn run_case(ack: Ack) {
    let root = private_child(&std::env::temp_dir());
    let founder = Stage::new(root.path());
    let invitee = Stage::new(root.path());
    let controller = private_child(root.path());
    let mut secret = Zeroizing::new([0; 32]);
    getrandom::fill(&mut *secret).unwrap();
    let key = SqlCipherKey::raw(*secret);
    let context = Context {
        profile: random_id(),
        namespace: random_id(),
        account: invitee.signer.public_key().to_bytes(),
    };
    let at = Timestamp(sample_epoch());
    let (prepared, closed) = stage_package(&invitee, at, SLOT);
    tokio::task::yield_now().await;
    let cold_unjoined = invitee.inspect_copy(&closed, root.path());
    tokio::task::yield_now().await;
    let fixture = Fixture {
        founder: &founder,
        invitee: &invitee,
        closed: &closed,
        at,
        count: 0.into(),
    };
    let (offer, revision) = fixture.offer(at.0, at.0);
    let claim = prepared.claim(revision);
    let consent_expiry = checked_add(at.0, 1800).unwrap();
    let consent_rumor = fixture.consent_rumor(&invitee.signer, claim.consent(consent_expiry), at.0);
    let consent = fixture
        .check_consent(
            &consent_rumor,
            &invitee.signer,
            consent_expiry,
            &offer,
            at.0,
        )
        .unwrap();
    let (group, welcome) = create_welcome(&founder, &invitee, &consent, &prepared, at).await;
    tokio::task::yield_now().await;
    let claim = DeliveryClaim {
        package: claim,
        consent_revision: consent.flight.revision.to_hex(),
        welcome_id: String::new(),
        welcome_digest: String::new(),
        welcome: String::new(),
    }
    .with_welcome(&welcome);
    let expiry = checked_add(at.0, 900).unwrap();
    let signed = rumor(
        &founder.signer,
        &invitee.signer,
        24867,
        claim.body(expiry),
        at.0,
    );
    let frame = wrap(&founder.signer, &invitee.signer, &signed, expiry);
    let rewrapped_frame = wrap(&founder.signer, &invitee.signer, &signed, expiry);
    let now = sample_epoch();
    let delivery = open_delivery(&frame.bytes, &invitee.signer, &consent, now)
        .await
        .unwrap();
    assert_eq!(delivery.carrier_digest, fixture_digest(&frame.bytes));
    closed.check(&invitee.path());
    let mut admission = Admission::checked(
        &context, &closed, &prepared, &consent, &delivery, group, &welcome,
    );
    let mut owner = FreshOwner::create(controller.path(), &key, &context).unwrap();
    owner.reserve(&admission, now).unwrap();
    owner.admit(&admission, now).unwrap();
    let held = owner.row().unwrap();
    assert!(held.charged && held.state == "Held");
    let mut calls = 0;
    let path = controller.path().join("stage-bound.sqlite");
    tokio::task::yield_now().await;

    if ack == Ack::Deliver {
        let original_stage = admission.stage.clone();
        admission.stage.inode ^= 1;
        assert_eq!(
            owner.start(&admission, now, ack).err(),
            Some(Refusal::Binding)
        );
        admission.stage = original_stage;
        assert!(owner.row().unwrap() == held && calls == 0);
        closed.check(&invitee.path());

        admission.candidate.welcome_digest[0] ^= 1;
        assert_eq!(
            owner.start(&admission, now, ack).err(),
            Some(Refusal::Binding)
        );
        admission.candidate.welcome_digest[0] ^= 1;
        assert!(owner.row().unwrap() == held && calls == 0);
        closed.check(&invitee.path());

        for (sample, refusal) in [
            (held.hold.unwrap(), Refusal::Deadline),
            (now - 1, Refusal::Clock),
        ] {
            assert_eq!(owner.start(&admission, sample, ack).err(), Some(refusal));
            assert!(owner.row().unwrap() == held && calls == 0);
            closed.check(&invitee.path());
        }
    }

    let pending = match ack {
        Ack::Deliver => {
            let permit = owner.start(&admission, now, ack).unwrap();
            let joined = permit.ingest(&invitee, &welcome, at, &mut calls).await;
            tokio::task::yield_now().await;
            let receipt = joined.observe(&prepared);
            let charged = owner.row().unwrap();
            assert_eq!(
                owner.start(&admission, now, ack).err(),
                Some(Refusal::State)
            );
            assert!(owner.row().unwrap() == charged && calls == 1);
            Some(receipt)
        }
        Ack::Lose => {
            assert_eq!(
                owner.start(&admission, now, ack).err(),
                Some(Refusal::CommitUnknown)
            );
            let committed = fixture_digest(&fs::read(&path).unwrap());
            assert_eq!(owner.row().err(), Some(Refusal::Poisoned));
            assert_eq!(owner.admit(&admission, now).err(), Some(Refusal::Poisoned));
            assert_eq!(
                owner.start(&admission, now, Ack::Deliver).err(),
                Some(Refusal::Poisoned)
            );
            assert_eq!(fixture_digest(&fs::read(&path).unwrap()), committed);
            None
        }
    };
    drop(owner);
    tokio::task::yield_now().await;
    let saved = fixture_digest(&fs::read(&path).unwrap());
    let mut wrong = context.clone();
    wrong.namespace[0] ^= 1;
    assert_eq!(
        Inspection::open(controller.path(), &key, &wrong).err(),
        Some(Refusal::Context)
    );
    assert_eq!(fixture_digest(&fs::read(&path).unwrap()), saved);
    let inspection = Inspection::open(controller.path(), &key, &context).unwrap();
    assert_eq!(
        Inspection::open(controller.path(), &key, &context).err(),
        Some(Refusal::Busy)
    );
    let before = pending
        .as_ref()
        .map(|receipt| read_joined_copy(&invitee, receipt, &admission.group, root.path()));
    tokio::task::yield_now().await;

    let replay = open_delivery(&frame.bytes, &invitee.signer, &consent, now)
        .await
        .unwrap();
    assert_eq!(replay, delivery);
    let charged = inspection.replay(&admission, &admission.candidate).unwrap();
    assert_eq!(charged.high_water, now);
    assert_eq!(charged.started, Some(now));
    assert!(charged.cap.unwrap() > now);
    let rewrapped = open_delivery(&rewrapped_frame.bytes, &invitee.signer, &consent, now)
        .await
        .unwrap();
    assert_ne!(rewrapped.carrier, delivery.carrier);
    assert_ne!(rewrapped.carrier_digest, delivery.carrier_digest);
    assert_eq!(
        rewrapped,
        Delivery {
            carrier: rewrapped.carrier,
            carrier_digest: rewrapped.carrier_digest,
            ..delivery
        }
    );
    let mut collision = admission.candidate.clone();
    collision.carrier = rewrapped.carrier.to_bytes();
    collision.carrier_digest = rewrapped.carrier_digest;
    assert_eq!(
        inspection.replay(&admission, &collision).err(),
        Some(Refusal::Binding)
    );
    assert!(inspection.replay(&admission, &admission.candidate).unwrap() == charged);

    if let Some(receipt) = pending {
        assert_eq!(calls, 1);
        assert_eq!(
            read_joined_copy(&invitee, &receipt, &admission.group, root.path()),
            before.unwrap()
        );
    } else {
        assert_eq!(calls, 0);
        let observed = invitee.inspect_copy(&closed, root.path());
        assert!(observed.as_slice() == cold_unjoined.as_slice());
    }
    drop(inspection);
    assert_eq!(fixture_digest(&fs::read(path).unwrap()), saved);
    eprintln!("stage-bound Pending fixture native_calls={calls} charged=true");
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "offline Linux stage-bound Pending with real MDK and disposable SQLCipher"]
async fn peer_v2_stage_bound_pending_native() {
    let elapsed = Instant::now();
    let limit = Duration::from_secs(180);
    tokio::time::timeout(limit, async {
        run_case(Ack::Deliver).await;
        tokio::task::yield_now().await;
        run_case(Ack::Lose).await;
    })
    .await
    .expect("stage-bound fixture cooperative deadline");
    assert!(elapsed.elapsed() <= limit);
}
