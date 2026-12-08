//! Test-only proof of a synchronous hold disposition under the native owner.

use super::{Instant, MdkOwner, healthy_group, mdk, observe_binding, published_stream_fanout};
use crate::command_evidence::PublishedEvidence;
use crate::journal::{CheckedHoldTurn, Resolution};
use crate::stream_hold_inspection::{HoldBinding, HoldOwnership};
use crate::{Error, Result};
use cgka_traits::{
    GroupId, OutboundFanout,
    storage::{OutboundFanoutStorage, OutboundIntentStorage},
};
use marmot_session::PublishedApplicationMessage;
use std::ptr;

const INTEGRITY: Error = Error::Storage("stream_hold_integrity");
const UNKNOWN: Error = Error::Invalid("stream_hold_owner_unknown");
const OWNED: Error = Error::Invalid("stream_hold_transport_owned");
const WITNESS_LIMIT: usize = 1024;

#[derive(Debug, Eq, PartialEq)]
pub(in crate::mdk_adapter) enum HoldTurn {
    TransportAcked,
    Operator(Resolution),
}

pub(in crate::mdk_adapter) enum HoldAckFixture {
    Native,
    Failed,
    NoDeletion,
}

fn turn_time(deadline: Instant, sample_wall_ms: impl FnOnce() -> Result<u64>) -> Result<u64> {
    let ms = sample_wall_ms()?;
    if !(1000..=i64::MAX as u64).contains(&ms) {
        return Err(Error::Invalid("clock"));
    }
    // This is the final gate. Admitted local work finishes synchronously.
    if Instant::now() >= deadline {
        return Err(UNKNOWN);
    }
    Ok(ms)
}

fn fanout_matches(fanout: &OutboundFanout, binding: &HoldBinding, native: Option<&[u8]>) -> bool {
    fanout
        .application_message()
        .is_some_and(|app| app.app_event_id == binding.event)
        || (fanout
            .group_id()
            .is_some_and(|group| group.as_slice() == binding.group)
            && native.is_some_and(|id| {
                fanout
                    .published_message_id()
                    .unwrap_or_else(|| fanout.message_id())
                    .as_slice()
                    == id
            }))
}

fn proved_removal(
    before: &[OutboundFanout],
    mut after: Vec<OutboundFanout>,
    target: &OutboundFanout,
    binding: &HoldBinding,
    published: &PublishedApplicationMessage,
) -> bool {
    if after
        .iter()
        .any(|fanout| fanout_matches(fanout, binding, Some(published.message_id.as_slice())))
    {
        return false;
    }
    let mut remaining: Vec<_> = before.iter().filter(|f| !ptr::eq(*f, target)).collect();
    remaining.sort_unstable_by(|a, b| a.message_id().as_slice().cmp(b.message_id().as_slice()));
    after.sort_unstable_by(|a, b| a.message_id().as_slice().cmp(b.message_id().as_slice()));
    remaining.into_iter().eq(&after)
}

impl MdkOwner {
    pub(in crate::mdk_adapter) fn stream_test_hold_turn(
        &mut self,
        handle: &str,
        revision: i64,
        deadline: Instant,
        sample_wall_ms: impl FnOnce() -> Result<u64>,
        ack: HoldAckFixture,
    ) -> Result<HoldTurn> {
        let checked = self.journal.check_stream_hold_turn(handle, revision);
        // A refusal for a stale requested revision must not erase a witness
        // for the actual current revision.
        if let Some(witness) = self.stream_hold_witnesses.get(handle) {
            let current = if witness.entry.observed_revision == revision {
                matches!(&checked, Ok(CheckedHoldTurn::Live(row)) if row == witness)
            } else {
                matches!(
                    self.journal.check_stream_hold_turn(handle, witness.entry.observed_revision),
                    Ok(CheckedHoldTurn::Live(row)) if &row == witness
                )
            };
            if !current {
                self.stream_hold_witnesses.remove(handle);
            }
        }
        let mut hold = match checked? {
            CheckedHoldTurn::Resolved(resolution) => return Ok(HoldTurn::Operator(resolution)),
            CheckedHoldTurn::Live(hold) => hold,
        };
        let group = GroupId::new(hold.binding.group.clone());
        let inventory = mdk(self.storage.list_outbound_fanouts())?;
        let candidates: Vec<_> = inventory
            .iter()
            .filter(|fanout| fanout_matches(fanout, &hold.binding, hold.binding.native.as_deref()))
            .collect();
        // Once relevant retention reappears, the historical deletion
        // observation cannot authorize a later journal-only retry.
        if !candidates.is_empty() {
            self.stream_hold_witnesses.remove(handle);
        }
        let queue = mdk(self.storage.list_queued_outbound_intents(&group))?;
        let observation = observe_binding(&hold.binding, &candidates, &queue)?;
        if !healthy_group(
            &group,
            self.recovery,
            &self.runtime.unhydrated_group_ids(),
            &self.runtime.quarantined_groups(),
        ) {
            return Err(UNKNOWN);
        }
        if observation.queued() {
            return Err(OWNED);
        }

        if let Some(retained) = observation.retained {
            let published = published_stream_fanout(retained).ok_or(INTEGRITY)?;
            if inventory.iter().any(|other| {
                !ptr::eq(other, retained)
                    && fanout_matches(other, &hold.binding, Some(published.message_id.as_slice()))
            }) {
                return Err(INTEGRITY);
            }
            let outcome = retained.outcome();
            if outcome.accepted_targets == 0
                || !outcome.fanout_complete
                || matches!(
                    retained.mls_state(),
                    cgka_traits::FanoutMlsState::Pending(_)
                )
            {
                return Err(OWNED);
            }
            // The exact complete fanout has no surviving publisher. The
            // group's cancellation marker remains relevant to Clear below.
            let evidence = PublishedEvidence::from_native(&published);
            if hold
                .evidence
                .as_ref()
                .is_some_and(|found| found != &evidence)
            {
                return Err(INTEGRITY);
            }
            self.prune_stream_hold_witnesses()?;
            let ms = turn_time(deadline, sample_wall_ms)?;
            if hold.evidence.is_none() {
                self.journal.stream_publication_published(&published)?;
                hold.binding.native = Some(published.message_id.as_slice().to_vec());
                hold.evidence = Some(evidence);
            }
            match ack {
                HoldAckFixture::Native => mdk(self
                    .runtime
                    .acknowledge_published_app_messages(std::slice::from_ref(&published)))?,
                HoldAckFixture::Failed => return Err(Error::Mdk("runtime")),
                HoldAckFixture::NoDeletion => {}
            }
            if !proved_removal(
                &inventory,
                mdk(self.storage.list_outbound_fanouts())?,
                retained,
                &hold.binding,
                &published,
            ) {
                return Err(UNKNOWN);
            }
            self.stream_hold_witnesses.insert(handle.to_owned(), hold);
            return self.finish_stream_hold_ack(handle, ms);
        }

        if hold.evidence.is_some() {
            if self.stream_hold_witnesses.get(handle) != Some(&hold) {
                return Err(UNKNOWN);
            }
            return self.finish_stream_hold_ack(handle, turn_time(deadline, sample_wall_ms)?);
        }

        if observation.ownership(|| !self.publication.hold_cancellations.may_survive(&group))
            != HoldOwnership::Clear
        {
            return Err(UNKNOWN);
        }
        let ms = turn_time(deadline, sample_wall_ms)?;
        let result = self.journal.stream_resolve_test_hold(
            handle,
            revision,
            HoldOwnership::Clear,
            Some(ms / 1000),
        )?;
        self.stream_hold_witnesses.remove(handle);
        self.refresh_stream_hold_journal();
        Ok(HoldTurn::Operator(result))
    }

    fn prune_stream_hold_witnesses(&mut self) -> Result<()> {
        if self.stream_hold_witnesses.len() < WITNESS_LIMIT {
            return Ok(());
        }
        self.stream_hold_witnesses.retain(|handle, witness| {
            matches!(
                self.journal.check_stream_hold_turn(handle, witness.entry.observed_revision),
                Ok(CheckedHoldTurn::Live(current)) if &current == witness
            )
        });
        if self.stream_hold_witnesses.len() >= WITNESS_LIMIT {
            return Err(UNKNOWN);
        }
        Ok(())
    }

    fn finish_stream_hold_ack(&mut self, handle: &str, ms: u64) -> Result<HoldTurn> {
        let witness = self
            .stream_hold_witnesses
            .get(handle)
            .expect("completion witness was verified in this owner turn");
        self.journal.stream_test_hold_acked_at(
            &witness.binding.group,
            &witness.binding.event,
            ms,
        )?;
        self.stream_hold_witnesses.remove(handle);
        self.refresh_stream_hold_journal();
        Ok(HoldTurn::TransportAcked)
    }
}
