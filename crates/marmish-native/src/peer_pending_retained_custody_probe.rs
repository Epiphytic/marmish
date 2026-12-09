//! Offline controller proof. The sole handoff counts a dummy call and opens no native stage.
use fs2::FileExt;
use hkdf::Hkdf;
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{
    fs::{self, File, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::Instant,
};
use storage_sqlite::{SqlCipherHardening, SqlCipherKey, open_hardened_sqlcipher};
use zeroize::Zeroizing;

type Id = [u8; 32];
type Time = i64;
type Result<T> = std::result::Result<T, Refused>;
const HOUR: Time = 3600;
const DAY: Time = 24 * HOUR;
const SKEW: Time = 300;
const REPLAY_GRACE: Time = 900;
const ANCHOR: Time = DAY * 100;
const ROUTE: &str = "wss://peer-custody.invalid/";

const SCHEMA: [(&str, &str); 3] = [
    (
        "controller",
        "CREATE TABLE controller (
            singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
            context BLOB NOT NULL,
            high_water INTEGER NOT NULL CHECK (high_water >= 0)
        ) STRICT",
    ),
    (
        "custody",
        "CREATE TABLE custody (
            generation BLOB PRIMARY KEY,
            inviter BLOB NOT NULL,
            offer_id BLOB NOT NULL,
            revision BLOB NOT NULL,
            package_ref BLOB NOT NULL UNIQUE,
            stage BLOB NOT NULL,
            reserved INTEGER NOT NULL,
            provisioned INTEGER NOT NULL,
            class TEXT NOT NULL CHECK (class = 'FixtureNoStage'),
            namespace BLOB NOT NULL,
            delivery_id BLOB UNIQUE,
            welcome_id BLOB UNIQUE,
            delivery BLOB,
            hold INTEGER,
            started INTEGER,
            cap INTEGER,
            cutoff INTEGER NOT NULL,
            state TEXT NOT NULL CHECK (state IN
                ('Provisioned','Held','JoinStarted','Expired','RetiredLocal')),
            released INTEGER NOT NULL CHECK (released IN (0,1)),
            UNIQUE(inviter, offer_id, revision),
            CHECK ((delivery IS NULL) = (delivery_id IS NULL)
               AND (delivery IS NULL) = (welcome_id IS NULL)
               AND (delivery IS NULL) = (hold IS NULL)),
            CHECK ((started IS NULL) = (cap IS NULL)),
            CHECK (state != 'JoinStarted' OR (delivery IS NOT NULL AND cap IS NOT NULL)),
            CHECK (state != 'Held' OR (delivery IS NOT NULL AND cap IS NULL)),
            CHECK (state != 'Provisioned' OR delivery IS NULL),
            CHECK (released = 0 OR state IN ('Expired','RetiredLocal'))
        ) STRICT",
    ),
    (
        "one_active_custody",
        "CREATE UNIQUE INDEX one_active_custody ON custody(released) WHERE released = 0",
    ),
];

#[derive(Debug, PartialEq, Eq)]
enum Refused {
    Storage,
    Busy,
    Context,
    Binding,
    Deadline,
    Clock,
    Capacity,
    State,
    Poisoned,
    Interrupted,
    CommitUnknown,
}

impl From<rusqlite::Error> for Refused {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
impl From<std::io::Error> for Refused {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}
impl From<serde_json::Error> for Refused {
    fn from(_: serde_json::Error) -> Self {
        Self::Storage
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Context {
    namespace: Id,
    profile: Id,
    account: Id,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stage {
    context: Context,
    generation: Id,
    inviter: Id,
    offer_id: Id,
    revision: Id,
    room: Id,
    transport_group: Id,
    purpose: String,
    fixture_route: String,
    package_ref: Id,
    package_event: Id,
    package_slot: String,
    package_digest: Id,
    offer_created: Time,
    offer_expiry: Time,
    offer_replay: Time,
    package_start: Time,
    package_end: Time,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Candidate {
    delivery_id: Id,
    welcome_id: Id,
    carrier_digest: Id,
    welcome_digest: Id,
    payload_digest: Id,
    recipient: Id,
    envelope: String,
    expiry: Time,
    replay: Time,
}

#[derive(PartialEq, Eq)]
struct Row {
    generation: Id,
    stage: Vec<u8>,
    provisioned: Time,
    reserved: Time,
    class: String,
    namespace: Id,
    delivery: Option<Vec<u8>>,
    hold: Option<Time>,
    started: Option<Time>,
    cap: Option<Time>,
    cutoff: Time,
    state: String,
    released: bool,
}

const ROW_COLUMNS: &str = "generation,stage,provisioned,class,namespace,delivery,hold,started,cap,cutoff,state,released,reserved";

impl Row {
    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            generation: row.get(0)?,
            stage: row.get(1)?,
            provisioned: row.get(2)?,
            class: row.get(3)?,
            namespace: row.get(4)?,
            delivery: row.get(5)?,
            hold: row.get(6)?,
            started: row.get(7)?,
            cap: row.get(8)?,
            cutoff: row.get(9)?,
            state: row.get(10)?,
            released: row.get(11)?,
            reserved: row.get(12)?,
        })
    }
}

struct Factory {
    context: Context,
}

// Only this fixture factory can create seeds. It has no stage path or native handle.
struct Seed(Stage);
struct NoStageWitness {
    context: Context,
    generation: Id,
    class: String,
}

impl Factory {
    fn new() -> Self {
        Self {
            context: Context {
                namespace: random(),
                profile: random(),
                account: random(),
            },
        }
    }

    fn seed(&self, inviter: Id, now: Time) -> Seed {
        Seed(Stage {
            context: self.context.clone(),
            generation: random(),
            inviter,
            offer_id: random(),
            revision: random(),
            room: random(),
            transport_group: random(),
            purpose: "marmish/peer/1".into(),
            fixture_route: ROUTE.into(),
            package_ref: random(),
            package_event: random(),
            package_slot: "fixture-custody-slot".into(),
            package_digest: random(),
            offer_created: now,
            offer_expiry: now + DAY,
            offer_replay: now + DAY + REPLAY_GRACE,
            package_start: now - 1,
            package_end: now + 2 * DAY,
        })
    }

    fn witness(&self, owner: &Owner, generation: Id) -> Result<NoStageWitness> {
        owner.ready()?;
        let row = read_row(&owner.db, generation)?.ok_or(Refused::Binding)?;
        let stage: Stage = serde_json::from_slice(&row.stage)?;
        if self.context != owner.context
            || self.context != stage.context
            || row.namespace != self.context.namespace
            || row.class != "FixtureNoStage"
            || stage.generation != row.generation
        {
            return Err(Refused::Binding);
        }
        Ok(NoStageWitness {
            context: self.context.clone(),
            generation,
            class: row.class,
        })
    }
}

fn random() -> Id {
    let mut result = [0; 32];
    getrandom::fill(&mut result).expect("fixture random");
    result
}

fn plus(time: Time, delta: Time) -> Result<Time> {
    time.checked_add(delta)
        .filter(|&v| v >= 0)
        .ok_or(Refused::Deadline)
}

fn skewed(time: Time) -> Result<Time> {
    plus(time, -SKEW)
}

fn within_bound(value: Time, start: Time, bound: Time) -> Result<()> {
    if value >= 0 && value <= plus(start, bound)? {
        Ok(())
    } else {
        Err(Refused::Deadline)
    }
}

fn seed_times(stage: &Stage, now: Time) -> Result<(Time, Time)> {
    let provisioned = stage
        .offer_expiry
        .min(plus(now, HOUR)?)
        .min(skewed(stage.package_end)?);
    let cutoff = stage.offer_replay.max(plus(stage.package_end, SKEW)?);
    within_bound(stage.package_end, now, 30 * DAY)?;
    within_bound(cutoff, now, 31 * DAY + REPLAY_GRACE)?;
    within_bound(stage.offer_created, now, SKEW)?;
    if stage.offer_expiry != plus(stage.offer_created, DAY)?
        || stage.offer_replay != plus(stage.offer_expiry, REPLAY_GRACE)?
        || stage.offer_created < 0
        || stage.package_start < 0
        || stage.package_start > now
        || now >= provisioned
    {
        return Err(Refused::Deadline);
    }
    Ok((provisioned, cutoff))
}

fn hold_deadline(provisioned: Time, delivery: Time, package: Time, now: Time) -> Result<Time> {
    Ok(provisioned
        .min(skewed(delivery)?)
        .min(skewed(package)?)
        .min(plus(now, HOUR)?))
}

fn pending_cap(delivery: Time, package: Time, now: Time) -> Result<Time> {
    Ok(skewed(delivery)?.min(skewed(package)?).min(plus(now, DAY)?))
}

struct Owner {
    // The connection drops before the lock.
    db: Connection,
    _lock: File,
    context: Context,
    poisoned: bool,
}

fn checked_file(path: &Path) -> Result<()> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file()
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.mode() & 0o7777 != 0o600
        || metadata.nlink() != 1
    {
        return Err(Refused::Storage);
    }
    Ok(())
}

fn controller_key(root: &Id, label: &[u8]) -> Zeroizing<Id> {
    let mut result = Zeroizing::new([0; 32]);
    Hkdf::<Sha256>::new(Some(b"marmish/peer/custody-fixture/v1"), root)
        .expand(label, result.as_mut())
        .expect("fixed HKDF length");
    result
}

fn open_controller(root: &Path, create: bool, secret: &Id, context: &Context) -> Result<Owner> {
    let lock_path = root.join("custody.lock");
    checked_file(&lock_path)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(lock_path)?;
    FileExt::try_lock_exclusive(&lock).map_err(|_| Refused::Busy)?;
    let path = root.join("custody.sqlite");
    if create {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
    }
    checked_file(&path)?;
    if !create && path.metadata()?.len() == 0 {
        return Err(Refused::Storage);
    }
    marmish_engine::initialize_storage().map_err(|_| Refused::Storage)?;
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    let key = controller_key(secret, b"controller");
    open_hardened_sqlcipher(
        &db,
        &SqlCipherKey::raw(*key),
        SqlCipherHardening::cipher_only(),
    )
    .map_err(|_| Refused::Storage)?;
    let _: u32 = db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
    let expected = serde_json::to_vec(context)?;
    if !create {
        verify_schema(&db, &expected)?;
    }
    let mode: String = db.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    db.pragma_update(None, "synchronous", "FULL")?;
    let synchronous: u32 = db.pragma_query_value(None, "synchronous", |r| r.get(0))?;
    let checked_mode: String = db.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
    if mode != "delete" || checked_mode != "delete" || synchronous != 2 {
        return Err(Refused::Storage);
    }
    if create {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (_, sql) in SCHEMA {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", 1)?;
        tx.execute("INSERT INTO controller VALUES(1,?1,0)", params![&expected])?;
        tx.commit()?;
        verify_schema(&db, &expected)?;
    }
    Ok(Owner {
        db,
        _lock: lock,
        context: context.clone(),
        poisoned: false,
    })
}

fn verify_schema(db: &Connection, context: &[u8]) -> Result<()> {
    let version: u32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let count: u32 = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    if version != 1 || count as usize != SCHEMA.len() {
        return Err(Refused::Storage);
    }
    for (expected_name, expected_sql) in SCHEMA {
        let sql: String = db.query_row(
            "SELECT sql FROM sqlite_schema WHERE name=?1",
            [expected_name],
            |r| r.get(0),
        )?;
        if sql != expected_sql {
            return Err(Refused::Storage);
        }
    }
    let actual: Vec<u8> = db.query_row(
        "SELECT context FROM controller WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    if actual != context {
        return Err(Refused::Context);
    }
    Ok(())
}

fn read_row(db: &Connection, generation: Id) -> Result<Option<Row>> {
    Ok(db
        .query_row(
            &format!("SELECT {ROW_COLUMNS} FROM custody WHERE generation=?1"),
            [generation.as_slice()],
            Row::read,
        )
        .optional()?)
}

fn high_water(db: &Connection) -> Result<Time> {
    Ok(db.query_row(
        "SELECT high_water FROM controller WHERE singleton=1",
        [],
        |r| r.get(0),
    )?)
}

fn check_clock(db: &Connection, now: Time) -> Result<()> {
    if now < high_water(db)? {
        return Err(Refused::Clock);
    }
    Ok(())
}

fn set_clock(tx: &Transaction<'_>, now: Time) -> Result<()> {
    changed_one(tx.execute(
        "UPDATE controller SET high_water=?1 WHERE singleton=1",
        [now],
    )?)
}

fn changed_one(rows: usize) -> Result<()> {
    match rows {
        1 => Ok(()),
        0 => Err(Refused::State),
        _ => Err(Refused::Storage),
    }
}

fn commit(tx: Transaction<'_>, poisoned: &mut bool) -> Result<()> {
    tx.commit().map_err(|_| {
        *poisoned = true;
        Refused::CommitUnknown
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Write {
    Applied,
    Repeat,
}

#[derive(Clone, Copy)]
enum StartFault {
    None,
    BeforeCommit,
    CommitUnknownRolledBack,
    CommitUnknownApplied,
}

struct Permit<'a> {
    _owner: &'a mut Owner,
    generation: Id,
    candidate: Candidate,
}

impl Permit<'_> {
    fn handoff(self, expected_generation: Id, expected: &Candidate, calls: &mut usize) {
        assert_eq!(self.generation, expected_generation);
        assert!(&self.candidate == expected, "permit candidate mismatch");
        *calls += 1;
    }
}

impl Owner {
    fn ready(&self) -> Result<()> {
        if self.poisoned {
            Err(Refused::Poisoned)
        } else {
            Ok(())
        }
    }

    fn reserve(&mut self, seed: &Seed, now: Time) -> Result<Write> {
        self.ready()?;
        let stage = &seed.0;
        if stage.context != self.context
            || stage.generation == [0; 32]
            || stage.inviter == stage.context.account
            || stage.fixture_route != ROUTE
            || stage.purpose != "marmish/peer/1"
        {
            return Err(Refused::Binding);
        }
        let encoded = serde_json::to_vec(stage)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut query = tx.prepare(
            "SELECT stage FROM custody WHERE generation=?1 OR package_ref=?2 OR
             (inviter=?3 AND offer_id=?4 AND revision=?5) LIMIT 2",
        )?;
        let previous = query
            .query_map(
                params![
                    stage.generation.as_slice(),
                    stage.package_ref.as_slice(),
                    stage.inviter.as_slice(),
                    stage.offer_id.as_slice(),
                    stage.revision.as_slice(),
                ],
                |r| r.get::<_, Vec<u8>>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(query);
        if !previous.is_empty() {
            return if previous.as_slice() == [encoded.as_slice()] {
                Ok(Write::Repeat)
            } else {
                Err(Refused::Binding)
            };
        }
        check_clock(&tx, now)?;
        let (provisioned, cutoff) = seed_times(stage, now)?;
        let (history, active, per_inviter): (u32, u32, u32) = tx.query_row(
            "SELECT count(*),count(*) FILTER (WHERE released=0),
             count(*) FILTER (WHERE inviter=?1) FROM custody",
            [stage.inviter.as_slice()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if history >= 256 || active >= 1 || per_inviter >= 4 {
            return Err(Refused::Capacity);
        }
        tx.execute(
            "INSERT INTO custody(generation,inviter,offer_id,revision,package_ref,stage,provisioned,class,namespace,cutoff,state,released,reserved)
             VALUES(?1,?2,?3,?4,?5,?6,?7,'FixtureNoStage',?8,?9,'Provisioned',0,?10)",
            params![stage.generation.as_slice(), stage.inviter.as_slice(), stage.offer_id.as_slice(),
                    stage.revision.as_slice(), stage.package_ref.as_slice(), encoded, provisioned,
                    stage.context.namespace.as_slice(), cutoff, now],
        )?;
        set_clock(&tx, now)?;
        commit(tx, &mut self.poisoned)?;
        Ok(Write::Applied)
    }
}

fn admission_times(
    row: &Row,
    stage: &Stage,
    candidate: &Candidate,
    now: Time,
) -> Result<(Time, Time)> {
    within_bound(candidate.expiry, row.reserved, 30 * DAY)?;
    within_bound(candidate.replay, candidate.expiry, REPLAY_GRACE)?;
    let cutoff = row.cutoff.max(candidate.replay);
    within_bound(cutoff, row.reserved, 31 * DAY + REPLAY_GRACE)?;
    let hold = hold_deadline(row.provisioned, candidate.expiry, stage.package_end, now)?;
    if now >= hold || candidate.replay < candidate.expiry {
        return Err(Refused::Deadline);
    }
    Ok((hold, cutoff))
}

impl Owner {
    fn admit(&mut self, stage: &Stage, candidate: &Candidate, now: Time) -> Result<Write> {
        self.ready()?;
        if stage.context != self.context
            || candidate.recipient != self.context.account
            || candidate.envelope != "Welcome"
        {
            return Err(Refused::Binding);
        }
        let stage_bytes = serde_json::to_vec(stage)?;
        let candidate_bytes = serde_json::to_vec(candidate)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = read_row(&tx, stage.generation)?.ok_or(Refused::Binding)?;
        if row.stage != stage_bytes {
            return Err(Refused::Binding);
        }
        if let Some(frozen) = &row.delivery {
            return if *frozen == candidate_bytes {
                Ok(Write::Repeat)
            } else {
                Err(Refused::Binding)
            };
        }
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM custody WHERE delivery_id=?1 OR welcome_id=?2)",
            params![
                candidate.delivery_id.as_slice(),
                candidate.welcome_id.as_slice()
            ],
            |r| r.get(0),
        )?;
        if duplicate {
            return Err(Refused::Binding);
        }
        check_clock(&tx, now)?;
        let (hold, cutoff) = admission_times(&row, stage, candidate, now)?;
        changed_one(tx.execute(
            "UPDATE custody SET state='Held',delivery=?1,delivery_id=?2,welcome_id=?3,
             hold=?4,cutoff=?5 WHERE generation=?6 AND stage=?7 AND state='Provisioned'
             AND released=0 AND delivery IS NULL AND ?8 < provisioned",
            params![
                candidate_bytes,
                candidate.delivery_id.as_slice(),
                candidate.welcome_id.as_slice(),
                hold,
                cutoff,
                stage.generation.as_slice(),
                stage_bytes,
                now
            ],
        )?)?;
        set_clock(&tx, now)?;
        commit(tx, &mut self.poisoned)?;
        Ok(Write::Applied)
    }

    fn start(
        &mut self,
        stage: &Stage,
        candidate: &Candidate,
        held_deadline: Time,
        now: Time,
        fault: StartFault,
    ) -> Result<Permit<'_>> {
        self.ready()?;
        if stage.context != self.context {
            return Err(Refused::Binding);
        }
        let stage_bytes = serde_json::to_vec(stage)?;
        let candidate_bytes = serde_json::to_vec(candidate)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_clock(&tx, now)?;
        let cap = pending_cap(candidate.expiry, stage.package_end, now)?;
        if now >= held_deadline || now >= cap {
            return Err(Refused::Deadline);
        }
        // Both canonical BLOBs participate in the CAS, binding every frozen field.
        changed_one(tx.execute(
            "UPDATE custody SET state='JoinStarted',started=?1,cap=?2
             WHERE state='Held' AND generation=?3 AND namespace=?4 AND class='FixtureNoStage'
             AND stage=?5 AND delivery=?6 AND delivery_id=?7 AND welcome_id=?8
             AND hold=?9 AND released=0 AND ?1 < hold",
            params![
                now,
                cap,
                stage.generation.as_slice(),
                self.context.namespace.as_slice(),
                stage_bytes,
                candidate_bytes,
                candidate.delivery_id.as_slice(),
                candidate.welcome_id.as_slice(),
                held_deadline
            ],
        )?)?;
        set_clock(&tx, now)?;
        // A lost acknowledgement can hide either durable outcome. No fault
        // branch constructs a permit. Only the reopened controller can inspect it.
        match fault {
            StartFault::None => commit(tx, &mut self.poisoned)?,
            StartFault::BeforeCommit => return Err(Refused::Interrupted),
            StartFault::CommitUnknownRolledBack => {
                self.poisoned = true;
                tx.rollback()?;
                return Err(Refused::CommitUnknown);
            }
            StartFault::CommitUnknownApplied => {
                commit(tx, &mut self.poisoned)?;
                self.poisoned = true;
                return Err(Refused::CommitUnknown);
            }
        }
        Ok(Permit {
            _owner: self,
            generation: stage.generation,
            candidate: candidate.clone(),
        })
    }

    fn expire(&mut self, generation: Id, now: Time) -> Result<()> {
        self.ready()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_clock(&tx, now)?;
        changed_one(tx.execute(
            "UPDATE custody SET state='Expired' WHERE generation=?1 AND released=0 AND
             ((state='Provisioned' AND ?2 >= provisioned) OR (state='Held' AND ?2 >= hold))",
            params![generation.as_slice(), now],
        )?)?;
        set_clock(&tx, now)?;
        commit(tx, &mut self.poisoned)
    }

    fn dispose(&mut self, generation: Id, witness: NoStageWitness, now: Time) -> Result<()> {
        self.ready()?;
        if witness.context != self.context || witness.generation != generation {
            return Err(Refused::Binding);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_clock(&tx, now)?;
        let row = read_row(&tx, generation)?.ok_or(Refused::Binding)?;
        let stage: Stage = serde_json::from_slice(&row.stage)?;
        if stage.context != witness.context || stage.generation != witness.generation {
            return Err(Refused::Binding);
        }
        let next = match (row.state.as_str(), row.cap) {
            ("JoinStarted", Some(cap)) if now < cap => "RetiredLocal",
            ("JoinStarted", Some(_)) | ("Expired", _) => "Expired",
            _ => return Err(Refused::State),
        };
        // Never release a merely reserved row or re-release a terminal row.
        changed_one(tx.execute(
            "UPDATE custody SET state=?1,released=1 WHERE generation=?2 AND released=0
             AND namespace=?3 AND class=?4 AND stage=?5 AND state=?6
             AND delivery IS ?7 AND hold IS ?8 AND started IS ?9 AND cap IS ?10 AND cutoff=?11
             AND reserved=?12 AND provisioned=?13",
            params![
                next,
                witness.generation.as_slice(),
                witness.context.namespace.as_slice(),
                witness.class,
                row.stage,
                row.state,
                row.delivery,
                row.hold,
                row.started,
                row.cap,
                row.cutoff,
                row.reserved,
                row.provisioned
            ],
        )?)?;
        set_clock(&tx, now)?;
        commit(tx, &mut self.poisoned)
    }

    fn reclaim(&mut self, now: Time) -> Result<usize> {
        self.ready()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_clock(&tx, now)?;
        let count = tx.execute(
            "DELETE FROM custody WHERE generation IN (
                 SELECT generation FROM custody WHERE released=1 AND cutoff < ?1
                 ORDER BY cutoff,generation LIMIT 64
             ) AND released=1 AND cutoff < ?1",
            [now],
        )?;
        set_clock(&tx, now)?;
        commit(tx, &mut self.poisoned)?;
        Ok(count)
    }

    fn snapshot(&self) -> Result<(Time, Vec<Row>)> {
        self.ready()?;
        let mut query = self.db.prepare(&format!(
            "SELECT {ROW_COLUMNS} FROM custody ORDER BY generation"
        ))?;
        let rows = query
            .query_map([], Row::read)?
            .collect::<rusqlite::Result<_>>()?;
        Ok((high_water(&self.db)?, rows))
    }
}

struct Fixture {
    root: tempfile::TempDir,
    secret: Zeroizing<Id>,
    factory: Factory,
}

impl Fixture {
    fn new() -> Self {
        let parent = std::env::temp_dir()
            .canonicalize()
            .expect("fixture temp base");
        let root = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(parent)
            .expect("private controller root");
        assert_eq!(
            root.path().metadata().unwrap().permissions().mode() & 0o777,
            0o700
        );
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(root.path().join("custody.lock"))
            .unwrap();
        Self {
            root,
            secret: Zeroizing::new(random()),
            factory: Factory::new(),
        }
    }

    fn open(&self, create: bool) -> Result<Owner> {
        open_controller(
            self.root.path(),
            create,
            &self.secret,
            &self.factory.context,
        )
    }

    fn seed(&self) -> Seed {
        self.factory.seed(random(), ANCHOR)
    }

    fn candidate(&self, expiry: Time) -> Candidate {
        Candidate {
            delivery_id: random(),
            welcome_id: random(),
            carrier_digest: random(),
            welcome_digest: random(),
            payload_digest: random(),
            recipient: self.factory.context.account,
            envelope: "Welcome".into(),
            expiry,
            replay: expiry + REPLAY_GRACE,
        }
    }
}

fn row(owner: &Owner, seed: &Seed) -> Row {
    read_row(&owner.db, seed.0.generation)
        .unwrap()
        .expect("fixture row")
}

fn assert_state(owner: &Owner, seed: &Seed, state: &str, released: bool) {
    let row = row(owner, seed);
    assert_eq!(row.state, state);
    assert_eq!(row.released, released);
}

fn assert_unchanged(owner: &Owner, before: &(Time, Vec<Row>)) {
    assert!(
        owner.snapshot().unwrap() == *before,
        "durable snapshot changed"
    );
}

fn controller_opens() {
    let fixture = Fixture::new();
    let path = fixture.root.path().join("custody.sqlite");
    assert_eq!(fixture.open(false).err(), Some(Refused::Storage));
    assert!(!path.exists());
    let owner = fixture.open(true).unwrap();
    assert_eq!(
        owner
            .db
            .pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))
            .unwrap(),
        "delete"
    );
    assert_eq!(
        owner
            .db
            .pragma_query_value(None, "synchronous", |r| r.get::<_, u32>(0))
            .unwrap(),
        2
    );
    assert_eq!(fixture.open(false).err(), Some(Refused::Busy));
    drop(owner);
    let before = fs::read(&path).unwrap();
    assert!(!before.starts_with(b"SQLite format 3\0"));
    let other = controller_key(&fixture.secret, b"stage");
    assert!(*other != *controller_key(&fixture.secret, b"controller"));
    let open_with = |key: &Id, context: &Context| {
        open_controller(fixture.root.path(), false, key, context).err()
    };
    let context = &fixture.factory.context;
    assert_eq!(open_with(&other, context), Some(Refused::Storage));
    for alternate in [
        Context {
            profile: random(),
            ..context.clone()
        },
        Context {
            account: random(),
            ..context.clone()
        },
        Context {
            namespace: random(),
            ..context.clone()
        },
    ] {
        assert_eq!(
            open_with(&fixture.secret, &alternate),
            Some(Refused::Context)
        );
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    let owner = fixture.open(false).unwrap();
    owner
        .db
        .execute_batch("DROP INDEX one_active_custody")
        .unwrap();
    drop(owner);
    let partial = fs::read(&path).unwrap();
    assert_eq!(fixture.open(false).err(), Some(Refused::Storage));
    assert_eq!(fs::read(&path).unwrap(), partial);
    fs::remove_file(&path).unwrap();
    let owner = fixture.open(true).unwrap();
    owner
        .db
        .execute_batch("DROP TABLE custody; DROP TABLE controller; PRAGMA user_version=0")
        .unwrap();
    drop(owner);
    let missing_schema = fs::read(&path).unwrap();
    assert_eq!(fixture.open(false).err(), Some(Refused::Storage));
    assert_eq!(fs::read(&path).unwrap(), missing_schema);
    fs::remove_file(&path).unwrap();
    assert_eq!(fixture.open(false).err(), Some(Refused::Storage));
    assert!(!path.exists());
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .unwrap();
    assert_eq!(fixture.open(false).err(), Some(Refused::Storage));
    assert_eq!(path.metadata().unwrap().len(), 0);
}

fn start_and_reopen() {
    let fixture = Fixture::new();
    let seed = fixture.seed();
    let delivery = fixture.candidate(ANCHOR + 2 * HOUR);
    let mut owner = fixture.open(true).unwrap();
    assert_eq!(owner.reserve(&seed, ANCHOR), Ok(Write::Applied));
    let provisioned = owner.snapshot().unwrap();
    drop(owner);
    let mut owner = fixture.open(false).unwrap();
    assert_state(&owner, &seed, "Provisioned", false);
    assert_unchanged(&owner, &provisioned);
    assert_eq!(
        owner.admit(&seed.0, &delivery, ANCHOR + 1),
        Ok(Write::Applied)
    );
    let held = owner.snapshot().unwrap();
    let hold = row(&owner, &seed).hold.unwrap();
    drop(owner);
    let mut owner = fixture.open(false).unwrap();
    assert_state(&owner, &seed, "Held", false);
    assert_unchanged(&owner, &held);
    assert_eq!(hold, ANCHOR + HOUR);
    let mut bad_stage = seed.0.clone();
    bad_stage.room = random();
    let mut bad_delivery = delivery.clone();
    bad_delivery.payload_digest = random();
    for (stage, candidate, deadline) in [
        (&bad_stage, &delivery, hold),
        (&seed.0, &bad_delivery, hold),
        (&seed.0, &delivery, hold + 1),
    ] {
        assert_eq!(
            owner
                .start(stage, candidate, deadline, ANCHOR + 2, StartFault::None)
                .err(),
            Some(Refused::State)
        );
    }
    assert_unchanged(&owner, &held);
    let permit = owner
        .start(&seed.0, &delivery, hold, ANCHOR + 2, StartFault::None)
        .unwrap();
    assert_eq!(fixture.open(false).err(), Some(Refused::Busy));
    let mut calls = 0;
    permit.handoff(seed.0.generation, &delivery, &mut calls);
    drop(owner);
    let mut owner = fixture.open(false).unwrap();
    assert_state(&owner, &seed, "JoinStarted", false);
    let started = row(&owner, &seed);
    assert_eq!(started.started, Some(ANCHOR + 2));
    assert_eq!(started.cap, Some(ANCHOR + 2 * HOUR - SKEW));
    assert_eq!(
        owner
            .start(&seed.0, &delivery, hold, ANCHOR + 3, StartFault::None)
            .err(),
        Some(Refused::State)
    );
    assert_eq!(calls, 1);
    let witness = fixture.factory.witness(&owner, seed.0.generation).unwrap();
    owner
        .dispose(seed.0.generation, witness, started.cap.unwrap())
        .unwrap();
    assert_state(&owner, &seed, "Expired", true);
    drop(owner);
    let mut entries: Vec<_> = fixture
        .root
        .path()
        .read_dir()
        .unwrap()
        .map(|r| r.unwrap().file_name())
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        ["custody.lock", "custody.sqlite"].map(std::ffi::OsString::from)
    );
}

fn start_faults() {
    for (fault, disposition, committed) in [
        (StartFault::BeforeCommit, Refused::Interrupted, false),
        (
            StartFault::CommitUnknownRolledBack,
            Refused::CommitUnknown,
            false,
        ),
        (
            StartFault::CommitUnknownApplied,
            Refused::CommitUnknown,
            true,
        ),
    ] {
        let fixture = Fixture::new();
        let seed = fixture.seed();
        let delivery = fixture.candidate(ANCHOR + 2 * HOUR);
        let mut owner = fixture.open(true).unwrap();
        owner.reserve(&seed, ANCHOR).unwrap();
        owner.admit(&seed.0, &delivery, ANCHOR).unwrap();
        let hold = row(&owner, &seed).hold.unwrap();
        let held = owner.snapshot().unwrap();
        let now = ANCHOR + 1;
        assert_eq!(
            owner.start(&seed.0, &delivery, hold, now, fault).err(),
            Some(disposition)
        );
        if matches!(fault, StartFault::BeforeCommit) {
            assert_unchanged(&owner, &held);
        } else {
            assert_eq!(owner.snapshot().err(), Some(Refused::Poisoned));
            assert_eq!(
                owner
                    .start(&seed.0, &delivery, hold, now, StartFault::None)
                    .err(),
                Some(Refused::Poisoned)
            );
            assert_eq!(owner.expire(seed.0.generation, now), Err(Refused::Poisoned));
        }
        drop(owner);
        let mut owner = fixture.open(false).unwrap();
        let mut calls = 0;
        if committed {
            assert_state(&owner, &seed, "JoinStarted", false);
            assert_eq!(high_water(&owner.db).unwrap(), now);
        } else {
            assert_unchanged(&owner, &held);
            owner
                .start(&seed.0, &delivery, hold, now, StartFault::None)
                .unwrap()
                .handoff(seed.0.generation, &delivery, &mut calls);
        }
        assert_eq!(
            owner
                .start(&seed.0, &delivery, hold, now, StartFault::None)
                .err(),
            Some(Refused::State)
        );
        assert_eq!(calls, usize::from(!committed));
    }

    let fixture = Fixture::new();
    let seed = fixture.seed();
    let delivery = fixture.candidate(ANCHOR + 2 * HOUR);
    let mut owner = fixture.open(true).unwrap();
    owner.reserve(&seed, ANCHOR).unwrap();
    owner.admit(&seed.0, &delivery, ANCHOR).unwrap();
    let hold = row(&owner, &seed).hold.unwrap();
    // Simulate interruption after commit and before the dummy handoff.
    let _unused_permit = owner
        .start(&seed.0, &delivery, hold, ANCHOR, StartFault::None)
        .unwrap();
    drop(owner);
    let mut owner = fixture.open(false).unwrap();
    assert_state(&owner, &seed, "JoinStarted", false);
    assert_eq!(
        owner
            .start(&seed.0, &delivery, hold, ANCHOR, StartFault::None)
            .err(),
        Some(Refused::State)
    );
}

fn bindings_and_disposal() {
    let fixture = Fixture::new();
    let seed = fixture.seed();
    let delivery = fixture.candidate(ANCHOR + SKEW + 10);
    let mut owner = fixture.open(true).unwrap();
    owner.reserve(&seed, ANCHOR).unwrap();
    let snapshot = owner.snapshot().unwrap();
    assert_eq!(owner.reserve(&seed, ANCHOR - 1), Ok(Write::Repeat));
    assert_eq!(owner.reserve(&seed, ANCHOR + DAY + 1), Ok(Write::Repeat));

    let mut offer_conflict = fixture.seed();
    offer_conflict.0.inviter = seed.0.inviter;
    offer_conflict.0.offer_id = seed.0.offer_id;
    offer_conflict.0.revision = seed.0.revision;
    let mut package_conflict = fixture.seed();
    package_conflict.0.package_ref = seed.0.package_ref;
    let mut generation_conflict = fixture.seed();
    generation_conflict.0.generation = seed.0.generation;
    let mut route_conflict = Seed(seed.0.clone());
    route_conflict.0.fixture_route.push_str("other");
    let mut account_conflict = Seed(seed.0.clone());
    account_conflict.0.context.account = random();
    for conflicting in [
        offer_conflict,
        package_conflict,
        generation_conflict,
        route_conflict,
        account_conflict,
    ] {
        assert_eq!(owner.reserve(&conflicting, ANCHOR), Err(Refused::Binding));
    }
    let mut wrong_recipient = delivery.clone();
    wrong_recipient.recipient = random();
    assert_eq!(
        owner.admit(&seed.0, &wrong_recipient, ANCHOR),
        Err(Refused::Binding)
    );
    assert_eq!(
        owner.admit(&fixture.seed().0, &delivery, ANCHOR),
        Err(Refused::Binding)
    );
    assert_eq!(
        owner.admit(&seed.0, &delivery, ANCHOR - 1),
        Err(Refused::Clock)
    );
    assert_unchanged(&owner, &snapshot);
    owner.admit(&seed.0, &delivery, ANCHOR).unwrap();
    let held = owner.snapshot().unwrap();
    assert_eq!(
        owner.admit(&seed.0, &delivery, ANCHOR + 1),
        Ok(Write::Repeat)
    );
    let hold = row(&owner, &seed).hold.unwrap();
    assert_eq!(hold, ANCHOR + 10);
    let mut bad_delivery = delivery.clone();
    bad_delivery.payload_digest = random();
    assert_eq!(
        owner.admit(&seed.0, &bad_delivery, ANCHOR + 1),
        Err(Refused::Binding)
    );
    assert_eq!(
        owner
            .start(&seed.0, &delivery, hold, hold, StartFault::None)
            .err(),
        Some(Refused::Deadline)
    );
    assert_eq!(
        owner.expire(seed.0.generation, hold - 1),
        Err(Refused::State)
    );
    assert_unchanged(&owner, &held);
    owner.expire(seed.0.generation, hold).unwrap();
    assert_state(&owner, &seed, "Expired", false);
    let before = owner.snapshot().unwrap();
    assert_eq!(
        fixture.factory.witness(&owner, random()).err(),
        Some(Refused::Binding)
    );
    assert_eq!(
        Factory::new().witness(&owner, seed.0.generation).err(),
        Some(Refused::Binding)
    );
    let witness = fixture.factory.witness(&owner, seed.0.generation).unwrap();
    assert_eq!(
        owner.dispose(random(), witness, hold),
        Err(Refused::Binding)
    );
    assert_unchanged(&owner, &before);

    owner
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_release BEFORE UPDATE OF released ON custody
                              BEGIN SELECT RAISE(ABORT,'fixture rollback'); END",
        )
        .unwrap();
    let witness = fixture.factory.witness(&owner, seed.0.generation).unwrap();
    assert_eq!(
        owner.dispose(seed.0.generation, witness, hold + 1),
        Err(Refused::Storage)
    );
    assert_unchanged(&owner, &before);
    owner.db.execute_batch("DROP TRIGGER fail_release").unwrap();
    let witness = fixture.factory.witness(&owner, seed.0.generation).unwrap();
    owner.dispose(seed.0.generation, witness, hold).unwrap();
    let witness = fixture.factory.witness(&owner, seed.0.generation).unwrap();
    assert_eq!(
        owner.dispose(seed.0.generation, witness, hold),
        Err(Refused::State)
    );
    drop(owner);
    let mut owner = fixture.open(false).unwrap();
    assert_state(&owner, &seed, "Expired", true);
    let before = owner.snapshot().unwrap();
    assert_eq!(owner.reserve(&seed, hold + 1), Ok(Write::Repeat));
    assert_eq!(owner.admit(&seed.0, &delivery, hold + 1), Ok(Write::Repeat));
    assert_unchanged(&owner, &before);
    let new = fixture.seed();
    assert_eq!(owner.reserve(&new, hold), Ok(Write::Applied));
    let mut duplicate_delivery = fixture.candidate(hold + HOUR);
    duplicate_delivery.delivery_id = delivery.delivery_id;
    let mut duplicate_welcome = fixture.candidate(hold + HOUR);
    duplicate_welcome.welcome_id = delivery.welcome_id;
    let before = owner.snapshot().unwrap();
    for duplicate in [duplicate_delivery, duplicate_welcome] {
        assert_eq!(owner.admit(&new.0, &duplicate, hold), Err(Refused::Binding));
    }
    assert_unchanged(&owner, &before);
}

fn deadline_arithmetic() {
    let fixture = Fixture::new();
    let now = ANCHOR;
    let default_seed = fixture.seed();
    assert_eq!(seed_times(&default_seed.0, now).unwrap().0, now + HOUR);
    let mut offer = fixture.seed();
    offer.0.offer_created = now - DAY + 1;
    offer.0.offer_expiry = now + 1;
    offer.0.offer_replay = offer.0.offer_expiry + REPLAY_GRACE;
    assert_eq!(seed_times(&offer.0, now).unwrap().0, now + 1);
    offer.0.offer_expiry += 1;
    assert_eq!(seed_times(&offer.0, now), Err(Refused::Deadline));
    let mut package = fixture.seed();
    package.0.package_end = now + SKEW + 1;
    assert_eq!(seed_times(&package.0, now).unwrap().0, now + 1);
    package.0.package_end = now + 30 * DAY;
    assert!(seed_times(&package.0, now).is_ok());
    package.0.package_end += 1;
    assert_eq!(seed_times(&package.0, now), Err(Refused::Deadline));

    let later = now + 2 * DAY + SKEW;
    assert_eq!(hold_deadline(now + 1, later, later, now), Ok(now + 1));
    assert_eq!(
        hold_deadline(later, now + 1 + SKEW, later, now),
        Ok(now + 1)
    );
    assert_eq!(
        hold_deadline(later, later, now + 1 + SKEW, now),
        Ok(now + 1)
    );
    assert_eq!(hold_deadline(later, later, later, now), Ok(now + HOUR));
    assert_eq!(pending_cap(now + 1 + SKEW, later, now), Ok(now + 1));
    assert_eq!(pending_cap(later, now + 1 + SKEW, now), Ok(now + 1));
    assert_eq!(pending_cap(later, later, now), Ok(now + DAY));
    let horizon = 31 * DAY + REPLAY_GRACE;
    assert_eq!(within_bound(now + horizon, now, horizon), Ok(()));
    assert_eq!(
        within_bound(now + horizon + 1, now, horizon),
        Err(Refused::Deadline)
    );
    assert_eq!(plus(i64::MAX, 1), Err(Refused::Deadline));
    assert_eq!(skewed(0), Err(Refused::Deadline));

    let mut owner = fixture.open(true).unwrap();
    owner.reserve(&default_seed, now).unwrap();
    let before = owner.snapshot().unwrap();
    let mut delivery = fixture.candidate(now + 30 * DAY + 1);
    assert_eq!(
        owner.admit(&default_seed.0, &delivery, now),
        Err(Refused::Deadline)
    );
    assert_eq!(owner.reclaim(-1), Err(Refused::Clock));
    assert_unchanged(&owner, &before);
    delivery.expiry -= 1;
    delivery.replay -= 1;
    owner.admit(&default_seed.0, &delivery, now).unwrap();
    let held = row(&owner, &default_seed);
    assert_eq!(held.hold, Some(now + HOUR));
    assert_eq!(held.cutoff, delivery.replay);
}

fn capacity_and_reclaim() {
    let fixture = Fixture::new();
    let mut owner = fixture.open(true).unwrap();
    let mut seeds = Vec::new();
    let mut inviter = random();
    for index in 0..67 {
        if index % 4 == 0 && index != 0 {
            if index == 4 {
                let before = owner.snapshot().unwrap();
                assert_eq!(
                    owner.reserve(&fixture.factory.seed(inviter, ANCHOR), ANCHOR),
                    Err(Refused::Capacity)
                );
                assert_unchanged(&owner, &before);
            }
            inviter = random();
        }
        let mut seed = fixture.factory.seed(inviter, ANCHOR);
        if index == 66 {
            seed.0.package_end += 1;
        }
        owner.reserve(&seed, ANCHOR).unwrap();
        if index == 0 {
            let before = owner.snapshot().unwrap();
            assert_eq!(
                owner.reserve(&fixture.seed(), ANCHOR),
                Err(Refused::Capacity)
            );
            assert_eq!(owner.reserve(&seed, ANCHOR), Ok(Write::Repeat));
            assert_unchanged(&owner, &before);
        }
        let delivery = fixture.candidate(ANCHOR + 2 * HOUR);
        owner.admit(&seed.0, &delivery, ANCHOR).unwrap();
        let hold = row(&owner, &seed).hold.unwrap();
        let _unused_permit = owner
            .start(&seed.0, &delivery, hold, ANCHOR, StartFault::None)
            .unwrap();
        let witness = fixture.factory.witness(&owner, seed.0.generation).unwrap();
        owner.dispose(seed.0.generation, witness, ANCHOR).unwrap();
        assert_state(&owner, &seed, "RetiredLocal", true);
        seeds.push(seed);
    }
    let active = fixture.seed();
    owner.reserve(&active, ANCHOR).unwrap();
    let before = owner.snapshot().unwrap();
    assert_eq!(before.1.len(), 68);
    let cutoff = row(&owner, &active).cutoff;
    assert_eq!(owner.reclaim(cutoff), Ok(0));
    assert!(owner.snapshot().unwrap().1 == before.1);
    let mut expected_removed: Vec<_> = before
        .1
        .iter()
        .filter(|row| row.released && row.cutoff < cutoff + 1)
        .map(|row| (row.cutoff, row.generation))
        .collect();
    expected_removed.sort_unstable();
    expected_removed.truncate(64);
    assert_eq!(owner.reclaim(cutoff + 1), Ok(64));
    let remaining = owner.snapshot().unwrap();
    let expected: Vec<_> = before
        .1
        .iter()
        .filter(|old| !expected_removed.contains(&(old.cutoff, old.generation)))
        .collect();
    assert!(remaining.1.iter().eq(expected));
    assert_state(&owner, &active, "Provisioned", false);
    let old = seeds
        .iter()
        .find(|old| old.0.generation == expected_removed[0].1)
        .unwrap();
    assert!(read_row(&owner.db, old.0.generation).unwrap().is_none());
    assert_eq!(owner.reserve(old, cutoff + 1), Err(Refused::Deadline));
    assert_unchanged(&owner, &remaining);

    // Test the history bound with no active charge, independently of the active-slot bound.
    let full = Fixture::new();
    let mut owner = full.open(true).unwrap();
    let mut now = ANCHOR;
    for index in 0..256u16 {
        let mut inviter = [1; 32];
        inviter[..2].copy_from_slice(&(index / 4).to_le_bytes());
        let seed = full.factory.seed(inviter, now);
        owner.reserve(&seed, now).unwrap();
        now += HOUR;
        owner.expire(seed.0.generation, now).unwrap();
        let witness = full.factory.witness(&owner, seed.0.generation).unwrap();
        owner.dispose(seed.0.generation, witness, now).unwrap();
    }
    let before = owner.snapshot().unwrap();
    assert_eq!(before.1.len(), 256);
    assert!(before.1.iter().all(|row| row.released));
    assert_eq!(
        owner.reserve(&full.factory.seed(random(), now), now),
        Err(Refused::Capacity)
    );
    assert_unchanged(&owner, &before);
}

#[test]
#[ignore = "serial offline Peer custody qualification"]
fn peer_pending_retained_custody() {
    let start = Instant::now();
    let sockets = || {
        fs::read_dir("/proc/self/fd")
            .unwrap()
            .filter_map(|fd| fs::read_link(fd.unwrap().path()).ok())
            .filter(|path| path.as_os_str().as_encoded_bytes().starts_with(b"socket:["))
            .collect::<std::collections::BTreeSet<_>>()
    };
    let inherited_sockets = sockets();
    controller_opens();
    start_and_reopen();
    start_faults();
    bindings_and_disposal();
    deadline_arithmetic();
    capacity_and_reclaim();
    assert_eq!(sockets(), inherited_sockets);
    println!(
        "peer_custody_fixture=passed reopen_states=3 start_fault_outcomes=4          dummy_calls_after_committed_reopen=0 active_limit=1 inviter_limit=4          history_limit=256 reclaim_limit=64 native_calls=0 duration_ms={}",
        start.elapsed().as_millis(),
    );
}
