//! Owner-side observation. The watch publishes only the public projection.

use super::{
    Instant, MdkOwner, OutboundFanoutStorage, OutboundIntentStorage, TransportPublishTarget, mdk,
};
use crate::Result;
use crate::stream_hold_inspection::{
    HoldBinding, HoldIndex, HoldOwnership, HoldWatch, ObservedHold,
};
use cgka_traits::{
    GroupId, OutboundFanout, engine::GroupHydrationQuarantineReason, storage::QueuedOutboundIntent,
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};
use tokio::sync::watch;

#[cfg(test)]
#[path = "stream_hold_turn.rs"]
mod turn;
#[cfg(test)]
pub(super) use turn::{HoldAckFixture, HoldTurn};

/// Cancelling the wrapping future aborts MDK's SDK workers without joining
/// them, and a persistent relay can outlive them. Keep those groups uncertain
/// for this owner lifetime. The cap conservatively falls back to all groups.
#[derive(Default)]
pub(super) struct PublicationCancellations(Mutex<CancelledGroups>);

#[derive(Default)]
enum CancelledGroups {
    #[default]
    None,
    Selected(HashSet<GroupId>),
    All,
}

impl PublicationCancellations {
    pub(super) fn observe(&self, target: &TransportPublishTarget) -> PublishObservation<'_> {
        let group = match target {
            TransportPublishTarget::Group { group_id, .. } => Some(group_id.clone()),
            TransportPublishTarget::Inbox { .. } => None,
        };
        PublishObservation {
            cancellations: self,
            group,
        }
    }

    pub(super) fn may_survive(&self, group: &GroupId) -> bool {
        self.0.lock().map_or(true, |groups| match &*groups {
            CancelledGroups::None => false,
            CancelledGroups::Selected(groups) => groups.contains(group),
            CancelledGroups::All => true,
        })
    }
}

pub(super) struct PublishObservation<'a> {
    cancellations: &'a PublicationCancellations,
    group: Option<GroupId>,
}

impl PublishObservation<'_> {
    pub(super) fn completed(mut self) {
        self.group = None;
    }
}

impl Drop for PublishObservation<'_> {
    fn drop(&mut self) {
        let Some(group) = self.group.take() else {
            return;
        };
        if let Ok(mut entries) = self.cancellations.0.lock() {
            match &mut *entries {
                CancelledGroups::None => {
                    *entries = CancelledGroups::Selected(HashSet::from([group]))
                }
                CancelledGroups::Selected(groups)
                    if groups.len() >= 1024 && !groups.contains(&group) =>
                {
                    *entries = CancelledGroups::All;
                }
                CancelledGroups::Selected(groups) => {
                    groups.insert(group);
                }
                CancelledGroups::All => {}
            }
        }
    }
}

pub(crate) enum HoldScope<'a> {
    Account,
    AccountDrain,
    Group(&'a [u8]),
    GroupDrain(&'a [u8]),
    Publication { group: &'a [u8], event: &'a str },
}

pub(super) struct HoldMonitor {
    sender: watch::Sender<Option<Arc<HoldIndex>>>,
    entries: Vec<ObservedHold>,
    by_group: HashMap<Vec<u8>, Vec<usize>>,
    ready: bool,
    reported_failure: bool,
}

impl HoldMonitor {
    fn publish(&self) {
        let next = HoldIndex::new(
            self.entries
                .iter()
                .map(|record| record.entry.clone())
                .collect(),
        );
        self.sender.send_if_modified(|current| {
            if current.as_deref() == Some(&next) {
                return false;
            }
            *current = Some(Arc::new(next));
            true
        });
    }

    fn index_bindings(&mut self) {
        self.by_group.clear();
        for (index, hold) in self.entries.iter().enumerate() {
            if let Some(binding) = &hold.binding {
                self.by_group
                    .entry(binding.group.clone())
                    .or_default()
                    .push(index);
            }
        }
    }

    fn before_transport(&mut self, scope: HoldScope<'_>) {
        let (group, event, preserve_active) = match scope {
            HoldScope::Account => (None, None, false),
            HoldScope::AccountDrain => (None, None, true),
            HoldScope::Group(group) => (Some(group), None, false),
            HoldScope::GroupDrain(group) => (Some(group), None, true),
            HoldScope::Publication { group, event } => (Some(group), Some(event), false),
        };
        let mut changed = false;
        let entries = &mut self.entries;
        let mut mark = |indices: &[usize]| {
            for &index in indices {
                let hold = &mut entries[index];
                let exact = event.is_some()
                    && hold.binding.as_ref().map(|binding| binding.event.as_str()) == event;
                let replacement = if exact
                    || (preserve_active && hold.entry.transport_owner == HoldOwnership::Active)
                {
                    HoldOwnership::Active
                } else {
                    HoldOwnership::Unknown
                };
                changed |= replace_owner(hold, replacement);
            }
        };
        if let Some(group) = group {
            if let Some(indices) = self.by_group.get(group) {
                mark(indices);
            }
        } else {
            for indices in self.by_group.values() {
                mark(indices);
            }
        }
        if changed {
            self.publish();
        }
    }
}

fn replace_owner(hold: &mut ObservedHold, replacement: HoldOwnership) -> bool {
    let changed = hold.entry.transport_owner != replacement;
    hold.entry.transport_owner = replacement;
    changed
}

fn match_fanout<'a>(
    binding: &HoldBinding,
    matching_event: &[&'a OutboundFanout],
) -> Result<Option<&'a OutboundFanout>> {
    let mut owned = None;
    for fanout in matching_event {
        let group_matches = fanout.group_id().is_some_and(|group| {
            group.as_slice() == binding.group
                && fanout
                    .application_message()
                    .is_some_and(|app| &app.group_id == group)
        });
        let native_matches = binding.native.as_ref().is_none_or(|native| {
            fanout
                .published_message_id()
                .unwrap_or_else(|| fanout.message_id())
                .as_slice()
                == native
        });
        if owned.is_some() || !group_matches || !native_matches {
            return Err(crate::Error::Storage("stream_hold_integrity"));
        }
        owned = Some(*fanout);
    }
    Ok(owned)
}

pub(super) fn published_stream_fanout(
    fanout: &OutboundFanout,
) -> Option<marmot_session::PublishedApplicationMessage> {
    let app = fanout.application_message()?;
    Some(marmot_session::PublishedApplicationMessage {
        group_id: app.group_id.clone(),
        app_event_id: app.app_event_id.clone(),
        message_id: fanout
            .published_message_id()
            .unwrap_or_else(|| fanout.message_id())
            .clone(),
        source_epoch: app.source_epoch,
        retention: app.retention,
        authority: app.authority,
    })
}

struct BindingObservation<'fanout, 'queue> {
    retained: Option<&'fanout OutboundFanout>,
    queue: &'queue [QueuedOutboundIntent],
    intent: Option<&'queue [u8]>,
}

impl BindingObservation<'_, '_> {
    fn queued(&self) -> bool {
        match self.intent {
            Some(id) => self.queue.iter().any(|entry| entry.id.as_slice() == id),
            None => !self.queue.is_empty(),
        }
    }

    fn ownership(&self, allow_clear: impl FnOnce() -> bool) -> HoldOwnership {
        if self.retained.is_some() || self.queued() {
            HoldOwnership::Active
        } else if allow_clear() {
            HoldOwnership::Clear
        } else {
            HoldOwnership::Unknown
        }
    }
}

fn observe_binding<'fanout, 'queue>(
    binding: &'queue HoldBinding,
    fanouts: &[&'fanout OutboundFanout],
    queue: &'queue [QueuedOutboundIntent],
) -> Result<BindingObservation<'fanout, 'queue>> {
    Ok(BindingObservation {
        retained: match_fanout(binding, fanouts)?,
        queue,
        intent: binding.intent.as_deref(),
    })
}

fn healthy_group(
    group: &GroupId,
    recovery: bool,
    unhydrated: &[GroupId],
    quarantined: &[(GroupId, GroupHydrationQuarantineReason)],
) -> bool {
    !recovery && !unhydrated.contains(group) && !quarantined.iter().any(|(id, _)| id == group)
}

fn classify(
    binding: &HoldBinding,
    fanouts: &[&OutboundFanout],
    queue: Option<&[QueuedOutboundIntent]>,
    deadline: Instant,
    allow_clear: impl FnOnce() -> bool,
) -> HoldOwnership {
    let Some(queue) = queue else {
        return HoldOwnership::Unknown;
    };
    let Ok(observation) = observe_binding(binding, fanouts, queue) else {
        return HoldOwnership::Unknown;
    };
    if Instant::now() >= deadline {
        return HoldOwnership::Unknown;
    }
    observation.ownership(allow_clear)
}

impl MdkOwner {
    pub(crate) fn watch_stream_holds(&mut self) -> HoldWatch {
        let (sender, receiver) = watch::channel(None);
        self.stream_hold_monitor = Some(HoldMonitor {
            sender,
            entries: Vec::new(),
            by_group: HashMap::new(),
            ready: false,
            reported_failure: false,
        });
        self.refresh_stream_hold_journal();
        receiver
    }

    pub(super) fn refresh_stream_hold_journal(&mut self) {
        let Some(monitor) = &mut self.stream_hold_monitor else {
            return;
        };
        match self.journal.inspect_stream_holds(&mut monitor.entries) {
            Ok(changed) => {
                if changed || !monitor.ready {
                    monitor.index_bindings();
                    monitor.ready = true;
                    monitor.reported_failure = false;
                    monitor.publish();
                }
            }
            Err(_) => {
                if !monitor.reported_failure {
                    crate::diagnostics::event("stream_hold_index", "unavailable");
                    monitor.reported_failure = true;
                }
                monitor.ready = false;
                monitor
                    .sender
                    .send_if_modified(|current| current.take().is_some());
            }
        }
    }

    pub(crate) fn before_stream_hold_transport(&mut self, scope: HoldScope<'_>) {
        self.refresh_stream_hold_journal();
        if let Some(monitor) = &mut self.stream_hold_monitor
            && monitor.ready
        {
            monitor.before_transport(scope);
        }
    }

    pub(super) fn settle_stream_hold_observations(&mut self, deadline: Instant, allow_clear: bool) {
        self.refresh_stream_hold_journal();
        let Some(monitor) = &mut self.stream_hold_monitor else {
            return;
        };
        if !monitor.ready || monitor.by_group.is_empty() {
            return;
        }

        let fanouts = mdk(self.storage.list_outbound_fanouts());
        let mut by_event: HashMap<&str, Vec<&OutboundFanout>> = HashMap::new();
        if let Ok(fanouts) = &fanouts {
            for fanout in fanouts {
                if let Some(app) = fanout.application_message() {
                    by_event.entry(&app.app_event_id).or_default().push(fanout);
                }
            }
        }
        let unhydrated = self.runtime.unhydrated_group_ids();
        let quarantined = self.runtime.quarantined_groups();
        let mut queues = HashMap::new();
        let mut changed = false;
        for &index in monitor.by_group.values().flatten() {
            let hold = &mut monitor.entries[index];
            let Some(binding) = &hold.binding else {
                continue;
            };
            let ownership = if fanouts.is_ok() && Instant::now() < deadline {
                let group = GroupId::new(binding.group.clone());
                let queue = queues
                    .entry(group.clone())
                    .or_insert_with(|| self.storage.list_queued_outbound_intents(&group).ok());
                let app = by_event
                    .get(binding.event.as_str())
                    .map_or(&[][..], Vec::as_slice);
                classify(binding, app, queue.as_deref(), deadline, || {
                    allow_clear
                        && !self.publication.hold_cancellations.may_survive(&group)
                        && healthy_group(&group, self.recovery, &unhydrated, &quarantined)
                })
            } else {
                HoldOwnership::Unknown
            };
            changed |= replace_owner(hold, ownership);
        }
        if changed {
            monitor.publish();
        }
    }
}
