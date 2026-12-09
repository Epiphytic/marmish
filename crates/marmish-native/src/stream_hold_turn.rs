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

fn turn_time(sample: Result<u64>, can_admit: impl FnOnce() -> bool) -> Result<u64> {
    if !can_admit() {
        return Err(UNKNOWN);
    }
    let ms = sample?;
    if !(1000..=i64::MAX as u64).contains(&ms) {
        return Err(Error::Invalid("clock"));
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
        self.stream_hold_turn(
            handle,
            revision,
            || turn_time(sample_wall_ms(), || Instant::now() < deadline),
            ack,
        )
    }

    fn stream_hold_turn(
        &mut self,
        handle: &str,
        revision: i64,
        admit: impl FnOnce() -> Result<u64>,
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
            let ms = admit()?;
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
            return self.finish_stream_hold_ack(handle, admit()?);
        }

        if observation.ownership(|| !self.publication.hold_cancellations.may_survive(&group))
            != HoldOwnership::Clear
        {
            return Err(UNKNOWN);
        }
        let ms = admit()?;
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

#[cfg(target_os = "linux")]
enum Admission {
    BeforeMutation,
    Abandoned,
    Admitted,
}

#[cfg(target_os = "linux")]
impl Admission {
    fn response(self, result: Result<HoldTurn>) -> Option<crate::ipc::Response> {
        use crate::ipc::{Response, hold_resolution};

        match (self, result) {
            (Self::Abandoned, _) => None,
            (_, Ok(HoldTurn::Operator(resolution))) => Some(hold_resolution::resolved(resolution)),
            (_, Ok(HoldTurn::TransportAcked)) => {
                Some(Response::failure("stream_hold_already_acked"))
            }
            (Self::Admitted, Err(_)) => Some(Response::failure("operation_uncertain")),
            (Self::BeforeMutation, Err(error)) => Some(hold_resolution::refusal(error)),
        }
    }
}

#[cfg(target_os = "linux")]
impl MdkOwner {
    pub(in crate::mdk_adapter) fn stream_hold_ipc_turn(
        &mut self,
        pending: &crate::ipc::Pending,
        sample_wall_ms: impl FnOnce() -> Result<u64>,
        ack: HoldAckFixture,
    ) -> Option<crate::ipc::Response> {
        use crate::ipc::{Request, Response};

        let Request::StreamHoldResolve {
            ref handle,
            observed_revision,
            ..
        } = pending.request
        else {
            return Some(Response::failure("invalid_request"));
        };
        if pending.expired_or_abandoned() {
            return None;
        }

        // Keep the effect boundary independent of overlapping owner errors.
        let mut admission = Admission::BeforeMutation;
        let result = self.stream_hold_turn(
            handle,
            observed_revision,
            || {
                let time = turn_time(sample_wall_ms(), || {
                    if pending.expired_or_abandoned() {
                        admission = Admission::Abandoned;
                        return false;
                    }
                    true
                })?;
                admission = Admission::Admitted;
                Ok(time)
            },
            ack,
        );

        admission.response(result)
    }
}

#[cfg(target_os = "linux")]
#[test]
fn stream_hold_ipc_distinguishes_clock_errors_by_admission() {
    for (admission, expected) in [
        (Admission::BeforeMutation, "stream_hold_clock"),
        (Admission::Admitted, "operation_uncertain"),
    ] {
        let response = admission.response(Err(Error::Invalid("clock"))).unwrap();
        assert_eq!(response.error.as_deref(), Some(expected));
    }
    assert!(
        Admission::Abandoned
            .response(Err(Error::Invalid("clock")))
            .is_none()
    );
}
