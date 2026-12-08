//! Redacted local inspection of durable stream publication holds.

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::watch;

pub(crate) type HoldWatch = watch::Receiver<Option<Arc<HoldIndex>>>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HoldPage {
    pub(crate) schema: u8,
    pub(crate) holds: Vec<HoldEntry>,
    pub(crate) next_cursor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HoldEntry {
    pub(crate) handle: String,
    pub(crate) observed_revision: i64,
    pub(crate) state: HoldState,
    pub(crate) category: HoldCategory,
    pub(crate) hold_since_unix_s: Option<u64>,
    pub(crate) transport_owner: HoldOwnership,
    pub(crate) evidence: HoldEvidence,
}

macro_rules! hold_enum {
    ($name:ident { $($variant:ident => $value:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
        pub(crate) enum $name {
            $(#[serde(rename = $value)] $variant),+
        }
        impl $name {
            pub(crate) fn from_journal(value: &str) -> Option<Self> {
                match value {
                    $($value => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    }
}

hold_enum!(HoldState {
    Uncertain => "uncertain",
    TransportAcked => "transport_acked",
    OperatorResolved => "operator_resolved",
});
hold_enum!(HoldCategory {
    Negotiation => "negotiation",
    CommandOpen => "command_open",
    CopyOpen => "copy_open",
    Exchange => "exchange",
    Cancel => "cancel",
    Status => "status",
    Response => "response",
    Unknown => "unknown",
});
hold_enum!(HoldEvidence {
    None => "none",
    NativePublicationObserved => "native_publication_observed",
    NativeAckObserved => "native_ack_observed",
});

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HoldOwnership {
    Active,
    Clear,
    Unknown,
}

/// Owner-only journal projection. The IPC watcher receives only the entry.
pub(crate) struct ObservedHold {
    pub(crate) entry: HoldEntry,
    pub(crate) binding: Option<HoldBinding>,
}

#[cfg_attr(test, derive(Eq, PartialEq))]
pub(crate) struct HoldBinding {
    pub(crate) group: Vec<u8>,
    pub(crate) event: String,
    pub(crate) intent: Option<Vec<u8>>,
    pub(crate) native: Option<Vec<u8>>,
}

pub(crate) fn valid_handle(handle: &str) -> bool {
    handle.len() == 32
        && handle
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn page_limit(after: Option<&str>, limit: Option<usize>) -> Result<usize, &'static str> {
    let limit = limit.unwrap_or(25);
    if !(1..=64).contains(&limit) {
        return Err("invalid_request");
    }
    if after.is_some_and(|handle| !valid_handle(handle)) {
        return Err("stream_hold_invalid_cursor");
    }
    Ok(limit)
}

impl HoldPage {
    pub(crate) fn validate(
        &self,
        after: Option<&str>,
        limit: Option<usize>,
    ) -> Result<(), &'static str> {
        let limit = page_limit(after, limit)?;
        if self.schema != 1
            || self.holds.len() > limit
            || self.holds.iter().any(|entry| {
                !valid_handle(&entry.handle)
                    || entry.observed_revision <= 0
                    || (entry.state != HoldState::Uncertain
                        && entry.transport_owner != HoldOwnership::Clear)
            })
            || self
                .holds
                .windows(2)
                .any(|pair| pair[0].handle >= pair[1].handle)
            || after.is_some_and(|cursor| {
                self.holds
                    .first()
                    .is_some_and(|entry| entry.handle.as_str() <= cursor)
            })
            || self.next_cursor.as_ref().is_some_and(|cursor| {
                self.holds.len() != limit
                    || self.holds.last().map(|entry| &entry.handle) != Some(cursor)
            })
        {
            return Err("stream_hold_response");
        }
        Ok(())
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct HoldIndex(Vec<HoldEntry>);

impl HoldIndex {
    pub(crate) fn new(mut holds: Vec<HoldEntry>) -> Self {
        holds.sort_unstable_by(|a, b| a.handle.cmp(&b.handle));
        Self(holds)
    }

    pub(crate) fn page(
        &self,
        after: Option<&str>,
        limit: Option<usize>,
    ) -> Result<HoldPage, &'static str> {
        let limit = page_limit(after, limit)?;
        let start = match after {
            None => 0,
            Some(cursor) => {
                self.0
                    .binary_search_by(|entry| entry.handle.as_str().cmp(cursor))
                    .map_err(|_| "stream_hold_invalid_cursor")?
                    + 1
            }
        };
        let end = self.0.len().min(start + limit);
        let next_cursor = (end < self.0.len()).then(|| self.0[end - 1].handle.clone());
        Ok(HoldPage {
            schema: 1,
            holds: self.0[start..end].to_vec(),
            next_cursor,
        })
    }
}
