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
use rusqlite::{Connection, Transaction, params};

const LIVE_HOLD_LIMIT: i64 = 1024;
const ACK_HISTORY_LIMIT: i64 = 1024;
const HOLD_INDEX_LIMIT: usize = 6144;

impl Journal {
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
