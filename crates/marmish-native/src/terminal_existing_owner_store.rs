//! Private registry for the existing-session owner. Only native witnesses and scope are durable.
use crate::identity::{self, IdentityMaterial, ProfileLease};
use crate::{Error, Result};
use hkdf::Hkdf;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::fs::{self, File};
use std::path::Path;
use std::time::Duration;
use zeroize::Zeroizing;

const STORAGE: Error = Error::Storage("terminal_owner_registry");
const FORMAT: Error = Error::Storage("terminal_owner_format");
const BINDING: Error = Error::Storage("terminal_owner_binding");
const CAPACITY: Error = Error::Invalid("terminal_owner_capacity");
const MAX_SLOTS: i64 = 16;
const MAX_ACCOUNT_SLOTS: i64 = 4;

pub(super) type Account = [u8; 32];
pub(super) type SlotId = [u8; 16];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i64)]
pub(super) enum State {
    Prepared = 0,
    Provisioned = 1,
    Ready = 2,
    Retiring = 3,
    Quarantined = 4,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Process {
    pub pid: i32,
    pub started: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Witness {
    pub boot: [u8; 16],
    pub namespace: (u64, u64),
    pub directory: (u64, u64),
    pub socket: (u64, u64),
    pub server: Process,
    pub pane: Process,
    pub session: u32,
    pub created: u64,
    pub window: u32,
    pub pane_id: u32,
}

impl Witness {
    fn valid(self) -> bool {
        self.namespace.1 != 0
            && self.directory.1 != 0
            && self.socket.1 != 0
            && self.created != 0
            && self.server.pid != self.pane.pid
            && [self.server, self.pane]
                .iter()
                .all(|process| process.pid > 0 && process.started != 0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Slot {
    pub id: SlotId,
    pub account: Account,
    pub marker: [u8; 16],
    pub state: State,
    pub witness: Option<Witness>,
}

pub(super) struct Registry(Connection);

impl Registry {
    // A failed SQLCipher close returns the still-open connection to the keeper.
    pub(super) fn try_close(self) -> Option<Self> {
        self.0.close().err().map(|(connection, _)| Self(connection))
    }

    pub fn open(
        profile: &ProfileLease,
        material: &IdentityMaterial,
        uid: libc::uid_t,
    ) -> Result<Self> {
        let public = material.public_key();
        if !profile.setup_snapshot().ready || profile.public_key() != Some(public) {
            return Err(BINDING);
        }
        Self::open_at(
            profile.root(),
            profile.profile_id(),
            public.to_bytes(),
            material.sqlcipher_root(),
            uid,
        )
    }

    pub(super) fn open_at(
        root: &Path,
        profile: &str,
        server: Account,
        root_key: &[u8; 32],
        uid: libc::uid_t,
    ) -> Result<Self> {
        identity::check_dir(root)?;
        let path = root.join("terminal.sqlite3");
        for suffix in [
            "terminal.sqlite3-journal",
            "terminal.sqlite3-wal",
            "terminal.sqlite3-shm",
        ] {
            let sidecar = root.join(suffix);
            match fs::symlink_metadata(&sidecar) {
                Ok(_) => {
                    drop(identity::open_private(&sidecar, false)?);
                    if suffix != "terminal.sqlite3-journal" {
                        return Err(FORMAT);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        let file = identity::open_private(&path, true)?;
        file.sync_all()?;
        File::open(root)?.sync_all()?;
        marmish_engine::initialize_storage().map_err(|_| STORAGE)?;
        let mut connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(db)?;
        connection
            .busy_timeout(Duration::from_millis(250))
            .map_err(db)?;
        set_key(&connection, profile, server, root_key)?;
        let tables: i64 = connection
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
            .map_err(db)?;
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(db)?;
        match (version, tables) {
            (0, 0) => {}
            (1, _) => {
                let actual = connection
                    .query_row(
                        "SELECT profile,server,uid FROM binding WHERE id=1",
                        [],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, Account>(1)?,
                                row.get::<_, u32>(2)?,
                            ))
                        },
                    )
                    .map_err(db)?;
                if (actual.0.as_str(), actual.1, actual.2) != (profile, server, uid) {
                    return Err(BINDING);
                }
            }
            _ => return Err(FORMAT),
        }
        connection
            .execute_batch(
                "PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON; PRAGMA synchronous=FULL;",
            )
            .map_err(db)?;
        let journal: String = connection
            .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
            .map_err(db)?;
        if journal != "delete" {
            return Err(FORMAT);
        }
        if version == 0 {
            initialize(&mut connection, profile, server, uid)?;
        }
        Ok(Self(connection))
    }

    pub(super) fn set_fixture_version(&self, version: i64) -> Result<()> {
        self.0
            .pragma_update(None, "user_version", version)
            .map_err(db)
    }

    pub(super) fn slots(&self) -> Result<Vec<Slot>> {
        let mut statement = self
            .0
            .prepare("SELECT slot,account,marker,state,witness FROM slots ORDER BY slot LIMIT 17")
            .map_err(db)?;
        let mut raw = statement.query([]).map_err(db)?;
        let mut slots = Vec::new();
        while let Some(row) = raw.next().map_err(db)? {
            slots.push(decode(row)?);
        }
        if slots.len() > MAX_SLOTS as usize {
            return Err(FORMAT);
        }
        Ok(slots)
    }

    pub(super) fn ready(
        &self,
        account: Account,
        selection: Option<SlotId>,
    ) -> Result<Option<Slot>> {
        let query = match selection {
            Some(_) => {
                "SELECT slot,account,marker,state,witness FROM slots WHERE account=?1 AND state=2 AND slot=?2"
            }
            None => {
                "SELECT slot,account,marker,state,witness FROM slots WHERE account=?1 AND state=2 AND is_default=1 AND ?2 IS NULL"
            }
        };
        let mut statement = self.0.prepare_cached(query).map_err(db)?;
        let mut rows = statement.query(params![account, selection]).map_err(db)?;
        rows.next().map_err(db)?.map(decode).transpose()
    }

    pub(super) fn prepare(
        &mut self,
        id: SlotId,
        account: Account,
        marker: [u8; 16],
        default: bool,
    ) -> Result<Slot> {
        let transaction = self.0.transaction().map_err(db)?;
        let (total, scoped): (i64, i64) = transaction
            .query_row(
                "SELECT count(*),count(CASE WHEN account=?1 THEN 1 END) FROM slots",
                [account],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(db)?;
        if total >= MAX_SLOTS || scoped >= MAX_ACCOUNT_SLOTS {
            return Err(CAPACITY);
        }
        transaction.execute(
            "INSERT INTO slots(slot,account,marker,state,witness,is_default) VALUES(?1,?2,?3,0,NULL,?4)",
            params![id, account, marker, default],
        ).map_err(db)?;
        transaction.commit().map_err(db)?;
        Ok(Slot {
            id,
            account,
            marker,
            state: State::Prepared,
            witness: None,
        })
    }

    pub(super) fn transition(
        &self,
        slot: Slot,
        state: State,
        witness: Option<Witness>,
    ) -> Result<Slot> {
        match (slot.state, state, witness) {
            (State::Prepared, State::Provisioned, Some(proof)) if proof.valid() => {}
            (State::Provisioned, State::Ready, Some(proof)) if slot.witness == Some(proof) => {}
            (State::Ready, State::Retiring, Some(proof)) if slot.witness == Some(proof) => {}
            (_, State::Quarantined, proof) if slot.witness == proof => {}
            _ => return Err(FORMAT),
        }
        let encoded = witness
            .map(|item| serde_json::to_vec(&item))
            .transpose()
            .map_err(|_| FORMAT)?;
        let changed = self.0.execute(
            "UPDATE slots SET state=?5,witness=?6 WHERE slot=?1 AND account=?2 AND marker=?3 AND state=?4",
            params![slot.id, slot.account, slot.marker, slot.state as i64, state as i64, encoded],
        ).map_err(db)?;
        if changed != 1 {
            return Err(FORMAT);
        }
        Ok(Slot {
            state,
            witness,
            ..slot
        })
    }

    pub(super) fn retire(&self, slot: Slot) -> Result<()> {
        if slot.state != State::Retiring {
            return Err(FORMAT);
        }
        let changed = self
            .0
            .execute(
                "DELETE FROM slots WHERE slot=?1 AND account=?2 AND marker=?3 AND state=3",
                params![slot.id, slot.account, slot.marker],
            )
            .map_err(db)?;
        if changed != 1 {
            return Err(FORMAT);
        }
        Ok(())
    }
}

fn decode(row: &rusqlite::Row<'_>) -> Result<Slot> {
    let state = match row.get::<_, i64>(3).map_err(db)? {
        0 => State::Prepared,
        1 => State::Provisioned,
        2 => State::Ready,
        3 => State::Retiring,
        4 => State::Quarantined,
        _ => return Err(FORMAT),
    };
    let witness: Option<Witness> = row
        .get::<_, Option<Vec<u8>>>(4)
        .map_err(db)?
        .map(|data| serde_json::from_slice(&data).map_err(|_| FORMAT))
        .transpose()?;
    let valid = match (state, witness) {
        (State::Prepared | State::Quarantined, None) => true,
        (State::Provisioned | State::Ready | State::Retiring | State::Quarantined, Some(proof)) => {
            proof.valid()
        }
        _ => false,
    };
    if !valid {
        return Err(FORMAT);
    }
    Ok(Slot {
        id: row.get(0).map_err(db)?,
        account: row.get(1).map_err(db)?,
        marker: row.get(2).map_err(db)?,
        state,
        witness,
    })
}

fn initialize(connection: &mut Connection, profile: &str, server: Account, uid: u32) -> Result<()> {
    let transaction = connection.transaction().map_err(db)?;
    transaction.execute_batch(
        "CREATE TABLE binding(id INTEGER PRIMARY KEY CHECK(id=1),profile TEXT NOT NULL,server BLOB NOT NULL CHECK(length(server)=32),uid INTEGER NOT NULL CHECK(uid>0)) STRICT;
         CREATE TABLE slots(slot BLOB PRIMARY KEY CHECK(length(slot)=16),account BLOB NOT NULL CHECK(length(account)=32),
              marker BLOB NOT NULL CHECK(length(marker)=16),state INTEGER NOT NULL CHECK(state BETWEEN 0 AND 4),
              witness BLOB CHECK(length(witness)<=512),is_default INTEGER NOT NULL CHECK(is_default IN (0,1))) STRICT;
         CREATE UNIQUE INDEX slots_default ON slots(account) WHERE is_default=1;
         CREATE INDEX slots_account_slot ON slots(account,slot,state);
         PRAGMA user_version=1;",
    ).map_err(db)?;
    transaction
        .execute(
            "INSERT INTO binding VALUES(1,?1,?2,?3)",
            params![profile, server, uid],
        )
        .map_err(db)?;
    transaction.commit().map_err(db)
}

fn set_key(connection: &Connection, profile: &str, server: Account, root: &[u8; 32]) -> Result<()> {
    let kdf = Hkdf::<Sha256>::new(Some(b"marmish/terminal-owner/v1"), root);
    let mut key = Zeroizing::new([0_u8; 32]);
    kdf.expand_multi_info(
        &[
            &(profile.len() as u64).to_be_bytes(),
            profile.as_bytes(),
            &32_u64.to_be_bytes(),
            &server,
        ],
        key.as_mut(),
    )
    .map_err(|_| STORAGE)?;
    let mut raw = Zeroizing::new([0_u8; 67]);
    raw[..2].copy_from_slice(b"x'");
    hex::encode_to_slice(key.as_ref(), &mut raw[2..66]).map_err(|_| STORAGE)?;
    raw[66] = b'\'';
    // SAFETY: the connection is live and the raw key is readable for the stated length.
    if unsafe {
        rusqlite::ffi::sqlite3_key(connection.handle(), raw.as_ptr().cast(), raw.len() as i32)
    } != rusqlite::ffi::SQLITE_OK
    {
        return Err(STORAGE);
    }
    connection.execute_batch(
        "PRAGMA cipher_compatibility=4; PRAGMA cipher_memory_security=ON; PRAGMA cipher_page_size=4096;",
    ).map_err(db)?;
    let version: Option<String> = connection
        .query_row("PRAGMA cipher_version", [], |row| row.get(0))
        .optional()
        .map_err(db)?;
    if !version.is_some_and(|value| value.starts_with("4.")) {
        return Err(FORMAT);
    }
    Ok(())
}

fn db(_: rusqlite::Error) -> Error {
    STORAGE
}
