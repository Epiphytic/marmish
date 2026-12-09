//! Durable audit records for uncertain stream publications.

use super::stream_store::{STREAM_KIND, STREAM_TAG, response_is_cancel};
use super::{JOURNAL_FORMAT, Journal, db, sql_optional_u64};
use crate::stream_hold_inspection::{
    HoldBinding, HoldCategory, HoldEntry, HoldEvidence, HoldOwnership, HoldState, ObservedHold,
    valid_handle,
};
use crate::stream_service::StreamRecord;
use crate::{Error, Result};
use cgka_traits::app_event::MarmotAppEvent;
use marmish_stream::wire as sw;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

const LIVE_HOLD_LIMIT: i64 = 1024;
const ACK_HISTORY_LIMIT: i64 = 1024;
const HOLD_INDEX_LIMIT: usize = 6144;

impl Journal {
    #[cfg(test)]
    pub(crate) fn stream_test_fill_ack_history(&self) -> Result<()> {
        self.conn.execute(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
             INSERT INTO stream_publication_holds(group_id,event_id,handle,revision,category,outcome,k,evidence,ack_order)
             SELECT X'06',printf('%d',n),printf('%032x',n),2,'unknown','transport_acked','legacy','native_ack_observed',n FROM seq",
            [ACK_HISTORY_LIMIT],
        ).map_err(db)?;
        Ok(())
    }

    pub(crate) fn stream_resolution_key(
        &self,
        group: &[u8],
        event: &str,
    ) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT k FROM stream_publication_holds
                 WHERE group_id=?1 AND event_id=?2 AND outcome='operator_resolved'",
                params![group, event],
                |row| row.get(0),
            )
            .optional()
            .map_err(db)
    }

    pub(crate) fn stream_resolution_has_digest(
        &self,
        key: &str,
        digest: &sw::Digest,
    ) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM stream_publication_holds
                 WHERE k=?1 AND logical_digest=?2 AND outcome='operator_resolved')",
                params![key, digest.as_slice()],
                |row| row.get(0),
            )
            .map_err(db)
    }

    pub(crate) fn stream_owns_application(&self, group: &[u8], event: &str) -> Result<bool> {
        if self.stream_publication_owned(group, event)? {
            return Ok(true);
        }
        Ok(self.stream_resolution_key(group, event)?.is_some())
    }

    pub(crate) fn inspect_stream_holds(
        &mut self,
        observed: &mut Vec<ObservedHold>,
    ) -> Result<bool> {
        if !self.stream_holds_dirty {
            return Ok(false);
        }
        let mut query = self
            .conn
            .prepare(
                "SELECT h.handle,h.revision,h.outcome,h.category,h.hold_since_unix_s,h.evidence,
                    p.group_id,p.event_id,p.intent,p.native_id
             FROM stream_publication_holds h
             LEFT JOIN stream_publications p
                 ON h.outcome='uncertain' AND p.group_id=h.group_id AND p.event_id=h.event_id
                 AND p.k=h.k AND p.state='uncertain'
             ORDER BY h.handle LIMIT ?1",
            )
            .map_err(db)?;
        let mut rows = query.query([HOLD_INDEX_LIMIT as i64 + 1]).map_err(db)?;
        let mut replacement = Vec::new();
        while let Some(row) = rows.next().map_err(db)? {
            if replacement.len() == HOLD_INDEX_LIMIT {
                return Err(Error::Storage("stream_hold_integrity"));
            }
            replacement.push(observation(row)?);
        }
        *observed = replacement;
        self.stream_holds_dirty = false;
        Ok(true)
    }
}

#[cfg(test)]
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum ResolutionDisposition {
    Resolved,
    AlreadyResolved,
}

#[cfg(test)]
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Resolution {
    pub(crate) entry: HoldEntry,
    pub(crate) from_revision: i64,
    pub(crate) at_unix_s: i64,
    pub(crate) disposition: ResolutionDisposition,
}

#[cfg(test)]
struct HoldResolutionRow {
    group: Vec<u8>,
    event: String,
    key: String,
    digest: Option<Vec<u8>>,
    from_revision: Option<i64>,
    resolved_at: Option<i64>,
    entry: HoldEntry,
}

#[cfg(test)]
const INTEGRITY: Error = Error::Storage("stream_hold_integrity");
#[cfg(test)]
const STALE: Error = Error::Invalid("stream_hold_stale_revision");

#[cfg(test)]
fn validate_hold_request(handle: &str, revision: i64) -> Result<()> {
    if !valid_handle(handle) || revision <= 0 {
        return Err(Error::Invalid("invalid_request"));
    }
    Ok(())
}

#[cfg(test)]
fn read_hold(connection: &Connection, handle: &str) -> Result<HoldResolutionRow> {
    let mut query = connection
        .prepare(
            "SELECT handle,revision,outcome,category,hold_since_unix_s,evidence,NULL,NULL,NULL,NULL,
                    group_id,event_id,k,logical_digest,resolved_from_revision,resolved_at_unix_s
             FROM stream_publication_holds WHERE handle=?1",
        )
        .map_err(db)?;
    let mut rows = query.query([handle]).map_err(db)?;
    let row = rows
        .next()
        .map_err(db)?
        .ok_or(Error::Invalid("stream_hold_unknown"))?;
    Ok(HoldResolutionRow {
        entry: observation(row)?.entry,
        group: row.get(10).map_err(db)?,
        event: row.get(11).map_err(db)?,
        key: row.get(12).map_err(db)?,
        digest: row.get(13).map_err(db)?,
        from_revision: row.get(14).map_err(|_| INTEGRITY)?,
        resolved_at: row.get(15).map_err(|_| INTEGRITY)?,
    })
}

#[cfg(test)]
fn terminal_disposition(row: &HoldResolutionRow, revision: i64) -> Result<Option<Resolution>> {
    match row.entry.state {
        HoldState::OperatorResolved => {
            let original = row
                .from_revision
                .filter(|from| *from > 0 && *from < row.entry.observed_revision)
                .ok_or(INTEGRITY)?;
            let resolved_at = row.resolved_at.filter(|time| *time > 0).ok_or(INTEGRITY)?;
            if revision != original {
                return Err(STALE);
            }
            return Ok(Some(Resolution {
                entry: row.entry.clone(),
                from_revision: original,
                at_unix_s: resolved_at,
                disposition: ResolutionDisposition::AlreadyResolved,
            }));
        }
        HoldState::TransportAcked => return Err(Error::Invalid("stream_hold_already_acked")),
        HoldState::Uncertain => {}
    }
    Ok(None)
}

#[cfg(test)]
struct LiveHoldFrame {
    payload: Vec<u8>,
    record: Option<Vec<u8>>,
    account: String,
}

#[cfg(test)]
fn read_live_frame(
    connection: &Connection,
    row: &HoldResolutionRow,
    revision: i64,
) -> Result<LiveHoldFrame> {
    let (live_key, state, payload, record, account) = connection
        .query_row(
            "SELECT p.k,p.state,p.payload,s.record,(SELECT account FROM binding)
             FROM stream_publications p LEFT JOIN live_streams s ON s.k=p.k
             WHERE p.group_id=?1 AND p.event_id=?2",
            params![row.group, row.event],
            |entry| {
                Ok((
                    entry.get::<_, String>(0)?,
                    entry.get::<_, String>(1)?,
                    entry.get::<_, Vec<u8>>(2)?,
                    entry.get::<_, Option<Vec<u8>>>(3)?,
                    entry.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db)?
        .ok_or(INTEGRITY)?;
    if live_key != row.key {
        return Err(INTEGRITY);
    }
    if state != "uncertain" {
        return Err(Error::Invalid("stream_hold_not_uncertain"));
    }
    if row.entry.observed_revision != revision {
        return Err(STALE);
    }

    Ok(LiveHoldFrame {
        payload,
        record,
        account,
    })
}

#[cfg(test)]
fn validate_hold_frame(
    connection: &Connection,
    row: &HoldResolutionRow,
    LiveHoldFrame {
        payload,
        record,
        account,
    }: LiveHoldFrame,
) -> Result<(sw::Digest, i64, i64)> {
    let app = MarmotAppEvent::decode(&payload).map_err(|_| INTEGRITY)?;
    if app.id != row.event || app.pubkey != account {
        return Err(INTEGRITY);
    }
    let (category, digest) = validated_frame(
        &row.group,
        &row.key,
        &app,
        record.as_deref().ok_or(INTEGRITY)?,
    )
    .ok_or(INTEGRITY)?;
    if HoldCategory::from_journal(category) != Some(row.entry.category)
        || row.digest.as_deref() != Some(digest.as_slice())
    {
        return Err(INTEGRITY);
    }
    let created = i64::try_from(app.created_at)
        .ok()
        .filter(|time| *time > 0)
        .ok_or(INTEGRITY)?;
    let attempt = connection
        .query_row(
            "SELECT attempt FROM stream_attempts WHERE k=?1 AND digest=?2
             AND typeof(created)='integer' AND created=?3 AND typeof(attempt)='integer' AND attempt>0",
            params![row.key, digest.as_slice(), created],
            |entry| entry.get::<_, i64>(0),
        )
        .optional()
        .map_err(db)?
        .ok_or(INTEGRITY)?;

    Ok((digest, created, attempt))
}

#[cfg(test)]
fn next_hold_revision(revision: i64) -> Result<i64> {
    revision.checked_add(1).ok_or(INTEGRITY)
}

#[cfg(test)]
pub(crate) enum CheckedHoldTurn {
    Resolved(Resolution),
    Live(Box<CheckedLiveHold>),
}

#[cfg(test)]
#[derive(Eq, PartialEq)]
pub(crate) struct CheckedLiveHold {
    pub entry: HoldEntry,
    pub binding: HoldBinding,
    stream_key: String,
    digest: sw::Digest,
    created: i64,
    attempt: i64,
    pub evidence: Option<crate::command_evidence::PublishedEvidence>,
}

#[cfg(test)]
impl Journal {
    pub(crate) fn fixture_hold_revision(&self, handle: &str, revision: i64) -> Result<()> {
        let changed = self
            .conn
            .execute(
                "UPDATE stream_publication_holds SET revision=?2 WHERE handle=?1",
                params![handle, revision],
            )
            .map_err(db)?;
        if changed != 1 {
            return Err(INTEGRITY);
        }
        Ok(())
    }

    pub(crate) fn fixture_fill_resolved_holds(&self) -> Result<()> {
        self.conn
            .execute_batch(
                "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n<4096)
             INSERT INTO stream_publication_holds(
                 group_id,event_id,handle,revision,category,outcome,
                 resolved_from_revision,resolved_at_unix_s,k,evidence)
             SELECT X'ee',printf('fixture-%d',n),printf('%032x',n),2,'negotiation',
                    'operator_resolved',1,1,'unrelated-fixture','none' FROM ids",
            )
            .map_err(db)
    }

    pub(crate) fn check_stream_hold_turn(
        &self,
        handle: &str,
        revision: i64,
    ) -> Result<CheckedHoldTurn> {
        validate_hold_request(handle, revision)?;
        let row = read_hold(&self.conn, handle)?;
        if let Some(resolution) = terminal_disposition(&row, revision)? {
            return Ok(CheckedHoldTurn::Resolved(resolution));
        }
        let frame = read_live_frame(&self.conn, &row, revision)?;
        let (digest, created, attempt) = validate_hold_frame(&self.conn, &row, frame)?;
        next_hold_revision(revision)?;
        let (intent, native, evidence) = self.conn
            .query_row(
                "SELECT intent,native_id,evidence FROM stream_publications WHERE group_id=?1 AND event_id=?2",
                params![row.group, row.event],
                |entry| Ok((
                    entry.get::<_, Option<Vec<u8>>>(0)?,
                    entry.get::<_, Option<Vec<u8>>>(1)?,
                    entry.get::<_, Option<Vec<u8>>>(2)?,
                )),
            )
            .map_err(db)?;
        let evidence = match (native.as_ref(), evidence.as_deref()) {
            (None, None) if row.entry.evidence == HoldEvidence::None => None,
            (Some(native), Some(bytes))
                if !native.is_empty()
                    && matches!(
                        row.entry.evidence,
                        HoldEvidence::None | HoldEvidence::NativePublicationObserved
                    ) =>
            {
                Some(
                    crate::command_evidence::PublishedEvidence::decode(bytes)
                        .map_err(|_| INTEGRITY)?,
                )
            }
            _ => return Err(INTEGRITY),
        };
        if row.group.is_empty() || intent.as_ref().is_some_and(Vec::is_empty) {
            return Err(INTEGRITY);
        }
        Ok(CheckedHoldTurn::Live(Box::new(CheckedLiveHold {
            entry: row.entry,
            binding: HoldBinding {
                group: row.group,
                event: row.event,
                intent,
                native,
            },
            stream_key: row.key,
            digest,
            created,
            attempt,
            evidence,
        })))
    }
}

#[cfg(test)]
impl Journal {
    pub(crate) fn stream_resolve_test_hold(
        &mut self,
        handle: &str,
        revision: i64,
        ownership: HoldOwnership,
        sampled_seconds: Option<u64>,
    ) -> Result<Resolution> {
        // Preserve the journal-only caller's established refusal order.
        validate_hold_request(handle, revision)?;
        let tx = self.conn.transaction().map_err(db)?;
        let mut row = read_hold(&tx, handle)?;
        if let Some(resolution) = terminal_disposition(&row, revision)? {
            return Ok(resolution);
        }
        let frame = read_live_frame(&tx, &row, revision)?;
        match ownership {
            HoldOwnership::Active => return Err(Error::Invalid("stream_hold_transport_owned")),
            HoldOwnership::Unknown => return Err(Error::Invalid("stream_hold_owner_unknown")),
            HoldOwnership::Clear => {}
        }
        validate_hold_frame(&tx, &row, frame)?;
        let next = next_hold_revision(revision)?;
        let time = sampled_seconds
            .and_then(|time| i64::try_from(time).ok())
            .filter(|time| *time > 0)
            .ok_or(Error::Invalid("clock"))?;
        let capacity: i64 = tx
            .query_row(
                "SELECT count(*) FROM stream_publication_holds WHERE outcome='operator_resolved'",
                [],
                |entry| entry.get(0),
            )
            .map_err(db)?;
        if capacity >= 4096 {
            return Err(Error::Invalid("stream_hold_capacity"));
        }
        let updated = tx.execute(
            "UPDATE stream_publication_holds
             SET outcome='operator_resolved',revision=?2,resolved_from_revision=?3,resolved_at_unix_s=?4
             WHERE handle=?1 AND outcome='uncertain' AND revision=?3",
            params![handle, next, revision, time],
        ).map_err(db)?;
        let deleted = tx
            .execute(
                "DELETE FROM stream_publications WHERE group_id=?1 AND event_id=?2 AND k=?3
             AND state='uncertain'",
                params![row.group, row.event, row.key],
            )
            .map_err(db)?;
        if updated != 1 || deleted != 1 {
            return Err(INTEGRITY);
        }
        row.entry.observed_revision = next;
        row.entry.state = HoldState::OperatorResolved;
        row.entry.transport_owner = HoldOwnership::Clear;
        let result = Resolution {
            entry: row.entry,
            from_revision: revision,
            at_unix_s: time,
            disposition: ResolutionDisposition::Resolved,
        };
        tx.commit().map_err(db)?;
        self.stream_holds_dirty = true;
        Ok(result)
    }
}

fn observation(row: &rusqlite::Row<'_>) -> Result<ObservedHold> {
    let integrity = Error::Storage("stream_hold_integrity");
    let handle: String = row.get(0).map_err(db)?;
    let observed_revision = row.get(1).map_err(db)?;
    if !valid_handle(&handle) || observed_revision <= 0 {
        return Err(integrity);
    }
    let state = HoldState::from_journal(&row.get::<_, String>(2).map_err(db)?)
        .ok_or(Error::Storage("stream_hold_integrity"))?;
    let binding = match (row.get(6).map_err(db)?, row.get(7).map_err(db)?) {
        (Some(group), Some(event)) => Some(HoldBinding {
            group,
            event,
            intent: row.get(8).map_err(db)?,
            native: row.get(9).map_err(db)?,
        }),
        _ => None,
    };
    Ok(ObservedHold {
        entry: HoldEntry {
            handle,
            observed_revision,
            state,
            category: HoldCategory::from_journal(&row.get::<_, String>(3).map_err(db)?)
                .ok_or(Error::Storage("stream_hold_integrity"))?,
            hold_since_unix_s: sql_optional_u64(row, 4).map_err(db)?,
            transport_owner: if state == HoldState::Uncertain {
                HoldOwnership::Unknown
            } else {
                HoldOwnership::Clear
            },
            evidence: HoldEvidence::from_journal(&row.get::<_, String>(5).map_err(db)?)
                .ok_or(Error::Storage("stream_hold_integrity"))?,
        },
        binding,
    })
}

pub(super) fn upgrade(conn: &mut Connection, format: i64) -> Result<()> {
    if format == JOURNAL_FORMAT {
        conn.prepare("SELECT handle FROM stream_publication_holds LIMIT 0")
            .map_err(db)?;
        return Ok(());
    }

    let tx = conn.transaction().map_err(db)?;
    tx.execute_batch(
        "CREATE TABLE stream_publication_holds(
            group_id BLOB NOT NULL,
            event_id TEXT NOT NULL,
            handle TEXT NOT NULL UNIQUE CHECK(length(handle)=32 AND handle NOT GLOB '*[^0-9a-f]*'),
            revision INTEGER NOT NULL CHECK(typeof(revision)='integer' AND revision>0),
            hold_since_unix_s INTEGER,
            category TEXT NOT NULL CHECK(category IN
                ('negotiation','command_open','copy_open','exchange','cancel','status','response','unknown')),
            outcome TEXT NOT NULL CHECK(outcome IN ('uncertain','transport_acked','operator_resolved')),
            resolved_from_revision INTEGER,
            resolved_at_unix_s INTEGER,
            k TEXT NOT NULL,
            logical_digest BLOB CHECK(logical_digest IS NULL OR length(logical_digest)=32),
            evidence TEXT NOT NULL CHECK(evidence IN ('none','native_publication_observed','native_ack_observed')),
            ack_order INTEGER CHECK(typeof(ack_order)='integer' OR ack_order IS NULL),
            PRIMARY KEY(group_id,event_id)
         );
         CREATE INDEX stream_hold_resolved_digest ON stream_publication_holds(k,logical_digest)
             WHERE outcome='operator_resolved';
         CREATE INDEX stream_hold_ack_history ON stream_publication_holds(ack_order,handle)
             WHERE outcome='transport_acked';",
    )
    .map_err(db)?;
    {
        let mut query = tx
            .prepare("SELECT group_id,event_id FROM stream_publications WHERE state='uncertain' LIMIT ?1")
            .map_err(db)?;
        let mut rows = query.query([LIVE_HOLD_LIMIT + 1]).map_err(db)?;
        let mut count = 0;
        while let Some(row) = rows.next().map_err(db)? {
            count += 1;
            if count > LIVE_HOLD_LIMIT {
                return Err(Error::Storage("stream_hold_integrity"));
            }
            let group: Vec<u8> = row.get(0).map_err(db)?;
            let event: String = row.get(1).map_err(db)?;
            record_uncertain(&tx, &group, &event, None)?;
        }
    }
    tx.pragma_update(None, "user_version", JOURNAL_FORMAT)
        .map_err(db)?;
    tx.commit().map_err(db)
}

pub(super) fn record_uncertain(
    tx: &Transaction<'_>,
    group: &[u8],
    event: &str,
    since: Option<u64>,
) -> Result<()> {
    let (key, payload, record, account): (String, Vec<u8>, Option<Vec<u8>>, String) = tx
        .query_row(
            "SELECT p.k,p.payload,s.record,(SELECT account FROM binding)
             FROM stream_publications p LEFT JOIN live_streams s ON s.k=p.k
             WHERE p.group_id=?1 AND p.event_id=?2 AND p.state='uncertain'",
            params![group, event],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .map_err(db)?;
    let frame = MarmotAppEvent::decode(&payload)
        .ok()
        .filter(|app| app.id == event && app.pubkey == account)
        .and_then(|app| validated_frame(group, &key, &app, record.as_deref()?));
    let (category, digest) = match frame {
        Some((category, digest)) => (category, Some(digest)),
        None => ("unknown", None),
    };
    let since = since
        .map(i64::try_from)
        .transpose()
        .map_err(|_| Error::Invalid("clock"))?;
    for _ in 0..8 {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| Error::Identity("random"))?;
        if tx.execute(
            "INSERT INTO stream_publication_holds(group_id,event_id,handle,revision,hold_since_unix_s,category,outcome,k,logical_digest,evidence)
             VALUES (?1,?2,?3,1,?4,?5,'uncertain',?6,?7,'none') ON CONFLICT(handle) DO NOTHING",
            params![group, event, hex::encode(random), since, category, key, digest.as_ref().map(|digest| digest.as_slice())],
        ).map_err(db)? == 1 {
            return Ok(());
        }
    }
    Err(Error::Identity("random"))
}

fn validated_frame(
    group: &[u8],
    key: &str,
    app: &MarmotAppEvent,
    record: &[u8],
) -> Option<(&'static str, sw::Digest)> {
    let record: StreamRecord = serde_json::from_slice(record).ok()?;
    let local = if record.server_side {
        record.binding.server
    } else {
        record.binding.client
    };
    if app.kind != STREAM_KIND
        || app.tags != [STREAM_TAG]
        || hex::encode(local) != app.pubkey
        || record.group != group
        || record.key() != key
    {
        return None;
    }

    let body = app.content.as_bytes();
    let category = if record.server_side {
        let response = sw::decode_response(body).ok()?;
        if response.binding != record.binding {
            return None;
        }
        if response_is_cancel(&response) {
            "cancel"
        } else {
            "response"
        }
    } else {
        let request = sw::decode_request(body).ok()?;
        if request.binding != record.binding {
            return None;
        }
        match request.body {
            sw::RequestBody::Hello { .. } | sw::RequestBody::CopyHello { .. } => "negotiation",
            sw::RequestBody::Open { .. } => "command_open",
            sw::RequestBody::OpenCopy { .. } => "copy_open",
            sw::RequestBody::Exchange { .. } => "exchange",
            sw::RequestBody::Cancel => "cancel",
            sw::RequestBody::Status => "status",
        }
    };
    Some((category, sw::request_digest(body)))
}

pub(super) fn record_transport_ack(tx: &Transaction<'_>, group: &[u8], event: &str) -> Result<()> {
    // Use commit order even if the wall clock moved backwards. The column's
    // integer constraint rejects overflow before the old publication is retired.
    let changed = tx.execute(
        "UPDATE stream_publication_holds SET outcome='transport_acked',revision=revision+1,evidence='native_ack_observed',
         ack_order=(SELECT coalesce(max(ack_order),0)+1 FROM stream_publication_holds WHERE outcome='transport_acked')
         WHERE group_id=?1 AND event_id=?2 AND outcome='uncertain' AND revision < ?3",
        params![group, event, i64::MAX],
    ).map_err(db)?;
    if changed != 1 {
        return Err(Error::Storage("stream_hold_integrity"));
    }
    tx.execute(
        "DELETE FROM stream_publication_holds WHERE handle IN (
             SELECT handle FROM stream_publication_holds WHERE outcome='transport_acked'
             ORDER BY ack_order DESC,handle DESC LIMIT -1 OFFSET ?1
         )",
        [ACK_HISTORY_LIMIT],
    )
    .map_err(db)?;
    Ok(())
}
