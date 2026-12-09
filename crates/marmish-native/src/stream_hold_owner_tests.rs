use super::*;
use crate::ipc;
use crate::stream_hold_inspection::{HoldOwnership::*, HoldState};
use cgka_traits::storage::QueuedOutboundIntent;
use marmish_stream::{codec::Codec, wire as w};

#[tokio::test]
async fn stream_hold_native_retention_restart_and_cancelled_owner() {
    let mut f = Fixture::new(2);
    let (group, binding) = f.stream_fixture().await;
    let event = f
        .stream_event(
            &group,
            &w::Request {
                binding,
                sequence: 0,
                body: w::RequestBody::Hello {
                    codecs: vec![Codec::None],
                },
            },
            None,
        )
        .await;
    let owner = &mut f.owners[1];
    owner.project_stream_message(event).unwrap();
    let p = owner.journal.stream_publications().unwrap().remove(0);
    owner
        .journal
        .stream_publication_state(&p.group, &p.event_id, "uncertain")
        .unwrap();
    let receiver = owner.watch_stream_holds();
    let first = receiver
        .borrow()
        .as_ref()
        .unwrap()
        .page(None, None)
        .unwrap()
        .holds
        .remove(0);
    assert_eq!(first.transport_owner, Unknown);
    owner.publication.pause();
    let send = SendIntent::AppMessage {
        group_id: group.clone(),
        payload: p.payload.clone(),
        expected_epoch: None,
    };
    let deadline = || Instant::now() + Duration::from_secs(5);
    tokio::time::timeout_at(deadline(), owner.runtime.send(send.clone()))
        .await
        .unwrap()
        .unwrap();
    let mut frozen = owner
        .storage
        .list_outbound_fanouts_for_group(&group)
        .unwrap()
        .into_iter()
        .find(|fanout| {
            fanout
                .application_message()
                .is_some_and(|app| app.app_event_id == p.event_id)
        })
        .expect("fixture retained exact MDK fanout");
    owner.settle_stream_hold_observations(deadline(), false);
    assert_eq!(
        receiver
            .borrow()
            .as_ref()
            .unwrap()
            .page(None, None)
            .unwrap()
            .holds[0]
            .transport_owner,
        Active
    );

    f.reopen_bob();
    let owner = &mut f.owners[1];
    let holds = owner.watch_stream_holds();
    assert_eq!(
        holds
            .borrow()
            .as_ref()
            .unwrap()
            .page(None, None)
            .unwrap()
            .holds[0],
        first
    );
    owner.settle_stream_hold_observations(deadline(), false);
    owner.before_stream_hold_transport(HoldScope::AccountDrain);
    let sock = f._root.path().join("holds.sock");
    let listener = tokio::net::UnixListener::bind(&sock).unwrap();
    let (queue, _pending) = tokio::sync::mpsc::channel(1);
    let (_status, status) = tokio::sync::watch::channel(ipc::Response::success("ready"));
    let listener = tokio::spawn(ipc::serve_with_holds(listener, queue, status, Some(holds)));
    let inspect = || async {
        ipc::stream_hold_list(&sock, None, None)
            .await
            .unwrap()
            .holds
            .remove(0)
    };
    assert_eq!(inspect().await.transport_owner, Active);

    // A journal receipt bound to a different native ID conflicts with the
    // retained fanout. The redacted watch must retreat from active to unknown.
    let metadata = frozen.application_message().unwrap();
    let mut evidence = marmot_session::PublishedApplicationMessage {
        group_id: group.clone(),
        app_event_id: p.event_id.clone(),
        message_id: MessageId::new(vec![0xcc; 32]),
        source_epoch: metadata.source_epoch,
        retention: metadata.retention,
        authority: metadata.authority,
    };
    owner
        .journal
        .stream_publication_published(&evidence)
        .unwrap();
    owner.settle_stream_hold_observations(deadline(), true);
    assert_eq!(inspect().await.transport_owner, Unknown);
    evidence.message_id = frozen
        .published_message_id()
        .unwrap_or_else(|| frozen.message_id())
        .clone();
    owner
        .journal
        .stream_publication_published(&evidence)
        .unwrap();
    owner.settle_stream_hold_observations(deadline(), true);
    assert_eq!(inspect().await.transport_owner, Active);

    // Remove only the fixture's retained native storage record, then prove an
    // unidentified queue entry in the same group is still held conservatively.
    for fanout in owner
        .storage
        .list_outbound_fanouts_for_group(&group)
        .unwrap()
    {
        owner
            .storage
            .delete_outbound_fanout(fanout.message_id())
            .unwrap();
    }
    let intent = QueuedOutboundIntent {
        id: MessageId::new(vec![0xd5; 32]),
        group_id: group.clone(),
        intent: send,
        created_at_ms: now().unwrap() * 1000,
        reissue_attempts: 0,
    };
    owner.storage.put_queued_outbound_intent(&intent).unwrap();
    owner.settle_stream_hold_observations(deadline(), true);
    assert_eq!(inspect().await.transport_owner, Active);
    for intent in owner.storage.list_queued_outbound_intents(&group).unwrap() {
        owner
            .storage
            .delete_queued_outbound_intent(&intent.id)
            .unwrap();
    }
    owner.settle_stream_hold_observations(Instant::now(), true);
    assert_eq!(inspect().await.transport_owner, Unknown);
    owner.settle_stream_hold_observations(deadline(), true);
    assert_eq!(inspect().await.transport_owner, Clear);

    // Both futures use an actual frozen MDK request at the production gate.
    // The controlled test adapter stalls before any network dependency.
    for abort in [false, true] {
        owner.before_stream_hold_transport(HoldScope::Publication {
            group: &p.group,
            event: &p.event_id,
        });
        let stall = Arc::new(PublicationStall::default());
        *owner.publication.stall.lock().unwrap() = Some(stall.clone());
        let sender = owner.publication.clone();
        let request = frozen.request().clone();
        let publish = tokio::spawn(async move { sender.publish(request).await });
        tokio::time::timeout_at(deadline(), stall.begin.notified())
            .await
            .unwrap();
        assert_eq!(inspect().await.transport_owner, Active);
        if abort {
            publish.abort();
            assert!(publish.await.unwrap_err().is_cancelled());
        } else {
            stall.release.notify_one();
            assert!(
                tokio::time::timeout_at(deadline(), publish)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_err()
            );
        }
        owner.settle_stream_hold_observations(deadline(), true);
        assert_eq!(
            inspect().await.transport_owner,
            if abort { Unknown } else { Clear }
        );
    }
    // Let native drain publish the original retained ciphertext through a
    // controlled acknowledgement, then use the normal reconciliation path.
    assert_eq!(frozen.wake_targets_for_restored_connectivity(), 1);
    owner.storage.put_outbound_fanout(&frozen).unwrap();
    let stall = Arc::new(PublicationStall {
        acknowledge: true,
        ..PublicationStall::default()
    });
    *owner.publication.stall.lock().unwrap() = Some(stall.clone());
    owner.settle_stream_hold_observations(deadline(), true);
    owner.before_stream_hold_transport(HoldScope::AccountDrain);
    let observe = async {
        tokio::time::timeout_at(deadline(), stall.begin.notified())
            .await
            .unwrap();
        assert_eq!(inspect().await.transport_owner, Active);
        stall.release.notify_one();
    };
    let (effects, ()) = tokio::join!(
        tokio::time::timeout_at(deadline(), owner.runtime.drain()),
        observe
    );
    owner
        .apply_effects(effects.unwrap().unwrap(), deadline())
        .await
        .unwrap();
    owner.submit_stream_publications(deadline()).await.unwrap();
    let acknowledged = inspect().await;
    assert_eq!(acknowledged.handle, first.handle);
    assert_eq!(acknowledged.state, HoldState::TransportAcked);
    assert_eq!(acknowledged.transport_owner, Clear);
    listener.abort();
    assert!(listener.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn stream_hold_resolution_ignores_late_stream_callbacks_after_reopen() {
    use cgka_traits::app_event::AppMessageRetentionDecision;
    use marmot_session::{FailedApplicationMessage, PublishedApplicationMessage};

    let mut f = Fixture::new(2);
    let (group, binding) = f.stream_fixture().await;
    let event = f
        .stream_event(
            &group,
            &w::Request {
                binding,
                sequence: 0,
                body: w::RequestBody::Hello {
                    codecs: vec![Codec::None],
                },
            },
            None,
        )
        .await;
    let GroupEvent::MessageReceived { epoch, .. } = &event else {
        panic!("expected encrypted fixture message");
    };
    let epoch = *epoch;
    let owner = &mut f.owners[1];
    let command_room = owner
        .journal
        .command_room(group.as_slice())
        .unwrap()
        .unwrap();
    owner.project_stream_message(event).unwrap();
    let p = owner.journal.stream_publications().unwrap().remove(0);
    owner
        .journal
        .stream_publication_state(&p.group, &p.event_id, "uncertain")
        .unwrap();
    let mut observed = Vec::new();
    owner.journal.inspect_stream_holds(&mut observed).unwrap();
    owner
        .journal
        .stream_resolve_test_hold(&observed[0].entry.handle, 1, Clear, Some(now().unwrap()))
        .unwrap();
    let callback = || AccountDeviceEffects {
        published_app_messages: vec![PublishedApplicationMessage {
            group_id: group.clone(),
            app_event_id: p.event_id.clone(),
            message_id: MessageId::new(vec![42; 32]),
            source_epoch: epoch,
            retention: AppMessageRetentionDecision::new(0, 0),
            authority: None,
        }],
        failed_app_messages: vec![FailedApplicationMessage {
            group_id: group.clone(),
            app_event_id: p.event_id.clone(),
            message_id: MessageId::new(vec![43; 32]),
            reason: "fixture".into(),
        }],
        ..AccountDeviceEffects::default()
    };
    for reopen in [false, true] {
        if reopen {
            f.reopen_bob();
        }
        let owner = &mut f.owners[1];
        let effects = callback();
        let (result, events) = crate::diagnostics::capture_events(|| {
            owner.project_stream_publication_effects(&effects)?;
            owner.project_application_publications(&effects)
        });
        result.unwrap();
        assert!(!events.contains(&("mdk_projection", "purpose_ownership_unknown")));
        assert!(
            !owner
                .journal
                .stream_publication_owned(&p.group, &p.event_id)
                .unwrap()
        );
        assert!(!owner.journal.stream_records().unwrap()[0].projection_invalidated);
        assert!(
            owner.journal.command_room(group.as_slice()).unwrap() == Some(command_room.clone())
        );
        assert!(owner.command_context(&group).is_ok());
        assert!(!owner.journal.group_rejected(group.as_slice()).unwrap());
    }
    let mut unknown = callback();
    unknown.published_app_messages.clear();
    unknown.failed_app_messages[0].app_event_id = "unowned-fixture".into();
    let (result, events) = crate::diagnostics::capture_events(|| {
        f.owners[1].project_application_publications(&unknown)
    });
    result.unwrap();
    assert!(events.contains(&("mdk_projection", "purpose_ownership_unknown")));
}

#[cfg(target_os = "linux")]
#[path = "stream_hold_ipc_owner_tests.rs"]
mod owner_ipc;

mod owner_turn {
    use super::*;
    use crate::journal::{StreamHoldJournalFault, StreamPublication};
    use crate::mdk_adapter::stream_hold_runtime::{
        HoldAckFixture, HoldTurn, published_stream_fanout,
    };
    use crate::stream_hold_inspection::{HoldEntry, HoldEvidence, HoldWatch};
    use cgka_traits::{OutboundFanout, PendingStateRef};

    pub(super) const MS: u64 = 1_800_000_000_123;

    pub(super) struct HeldStream {
        pub(super) fixture: Fixture,
        pub(super) group: GroupId,
        pub(super) publication: StreamPublication,
        pub(super) watch: HoldWatch,
        pub(super) hold: HoldEntry,
    }

    impl HeldStream {
        pub(super) async fn new() -> Self {
            tokio::time::timeout(Duration::from_secs(25), async {
                let mut fixture = Fixture::new(2);
                let (group, binding) = fixture.stream_fixture().await;
                let event = fixture
                    .stream_event(
                        &group,
                        &w::Request {
                            binding,
                            sequence: 0,
                            body: w::RequestBody::Hello {
                                codecs: vec![Codec::None],
                            },
                        },
                        None,
                    )
                    .await;
                let owner = &mut fixture.owners[1];
                owner.project_stream_message(event).unwrap();
                let publication = owner.journal.stream_publications().unwrap().remove(0);
                owner
                    .journal
                    .stream_publication_state(
                        &publication.group,
                        &publication.event_id,
                        "uncertain",
                    )
                    .unwrap();
                owner.publication.pause();
                let watch = owner.watch_stream_holds();
                let hold = first_hold(&watch);
                Self {
                    fixture,
                    group,
                    publication,
                    watch,
                    hold,
                }
            })
            .await
            .unwrap()
        }

        pub(super) fn owner(&mut self) -> &mut MdkOwner {
            &mut self.fixture.owners[1]
        }

        pub(super) fn reopen(&mut self) {
            self.fixture.reopen_bob();
            self.watch = self.owner().watch_stream_holds();
        }

        fn send(&self) -> SendIntent {
            SendIntent::AppMessage {
                group_id: self.group.clone(),
                payload: self.publication.payload.clone(),
                expected_epoch: None,
            }
        }

        pub(super) async fn retain(&mut self) -> OutboundFanout {
            let intent = self.send();
            tokio::time::timeout_at(deadline(), self.owner().runtime.send(intent))
                .await
                .unwrap()
                .unwrap();
            let event = self.publication.event_id.clone();
            fanouts(self.owner())
                .into_iter()
                .find(|f| {
                    f.application_message()
                        .is_some_and(|app| app.app_event_id == event)
                })
                .expect("paused adapter retained native SDK fanout")
        }

        fn turn(
            &mut self,
            time: impl FnOnce() -> Result<u64>,
            ack: HoldAckFixture,
        ) -> Result<HoldTurn> {
            let hold = self.hold.clone();
            self.owner().stream_test_hold_turn(
                &hold.handle,
                hold.observed_revision,
                deadline(),
                time,
                ack,
            )
        }

        fn check_refused(&mut self, error: &'static str) {
            assert!(matches!(
                self.turn(|| panic!("refusal must precede wall sample"), HoldAckFixture::Native),
                Err(Error::Invalid(found) | Error::Storage(found)) if found == error
            ));
        }

        pub(super) fn row(&mut self) -> Option<StreamPublication> {
            let p = self.publication.clone();
            self.owner()
                .journal
                .stream_publication(&p.group, &p.event_id)
                .unwrap()
        }

        pub(super) fn queue(&mut self, group: GroupId) -> QueuedOutboundIntent {
            let intent = QueuedOutboundIntent {
                id: MessageId::new(vec![0xc3; 32]),
                group_id: group.clone(),
                intent: SendIntent::AppMessage {
                    group_id: group,
                    payload: self.publication.payload.clone(),
                    expected_epoch: None,
                },
                created_at_ms: MS,
                reissue_attempts: 0,
            };
            self.owner()
                .storage
                .put_queued_outbound_intent(&intent)
                .unwrap();
            intent
        }
    }

    pub(super) fn first_hold(watch: &HoldWatch) -> HoldEntry {
        watch
            .borrow()
            .as_ref()
            .unwrap()
            .page(None, None)
            .unwrap()
            .holds
            .remove(0)
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(12)
    }

    pub(super) fn fanouts(owner: &MdkOwner) -> Vec<OutboundFanout> {
        let mut fanouts = owner.storage.list_outbound_fanouts().unwrap();
        fanouts.sort_unstable_by(|a, b| a.message_id().as_slice().cmp(b.message_id().as_slice()));
        fanouts
    }

    pub(super) fn publish_attempts(owner: &MdkOwner) -> usize {
        owner
            .publication
            .test_publish_attempts
            .load(Ordering::Relaxed)
    }

    pub(super) fn complete(owner: &MdkOwner, mut f: OutboundFanout) -> OutboundFanout {
        for index in 0..f.target_statuses().len() {
            f.mark_attempt_started(index).unwrap();
        }
        owner.storage.put_outbound_fanout(&f).unwrap();
        for index in 0..f.target_statuses().len() {
            f.mark_target_accepted(index).unwrap();
        }
        owner.storage.put_outbound_fanout(&f).unwrap();
        f
    }

    pub(super) fn extra_fanout(
        base: &OutboundFanout,
        storage_id: u8,
        application_event: Option<&str>,
        native_id: Option<&MessageId>,
        pending: bool,
    ) -> OutboundFanout {
        let mut request = base.request().clone();
        request.message.id = MessageId::new(vec![storage_id; 32]);
        let pending = pending.then(|| PendingStateRef::new(1));
        let mut extra =
            OutboundFanout::stage(request, pending, base.group_id().cloned(), MS).unwrap();
        if let Some(event) = application_event {
            let mut app = base.application_message().unwrap().clone();
            app.app_event_id = event.to_owned();
            extra.set_application_message(app).unwrap();
        }
        if let Some(id) = native_id {
            extra.record_published_message_id(id.clone()).unwrap();
        }
        extra
    }

    #[tokio::test]
    async fn stream_hold_turn_ack_evidence_then_native_removal() {
        let mut f = HeldStream::new().await;
        let (other_group, _) = tokio::time::timeout_at(
            deadline(),
            f.fixture.join_with_route(
                &[1],
                RoomPurpose::Command.description(),
                false,
                foundation::fresh_id(now().unwrap()).unwrap(),
                NostrRoutingV1::new([43; 32], vec!["wss://127.0.0.1:9/".into()]).unwrap(),
            ),
        )
        .await
        .unwrap();
        let exact = f.retain().await;
        let mut exact = complete(f.owner(), exact);
        // Exercise distinct transport and durable storage coordinates.
        exact
            .record_published_message_id(MessageId::new(vec![0xdd; 32]))
            .unwrap();
        f.owner().storage.put_outbound_fanout(&exact).unwrap();
        // Freeze an unrelated inventory row under the second real group's
        // coordinates without asking the scheduler to make it publishable.
        let mut request = exact.request().clone();
        request.message.id = MessageId::new(vec![0xa3; 32]);
        request.message.envelope = TransportEnvelope::GroupMessage {
            transport_group_id: vec![43; 32],
        };
        request.target = TransportPublishTarget::Group {
            group_id: other_group.clone(),
            transport_group_id: vec![43; 32],
            endpoints: request.target.endpoints().to_vec(),
        };
        let mut base_other =
            OutboundFanout::stage(request, None, Some(other_group.clone()), MS).unwrap();
        let mut app = exact.application_message().unwrap().clone();
        app.group_id = other_group.clone();
        app.app_event_id = "other application fixture".into();
        base_other.set_application_message(app).unwrap();
        f.owner().storage.put_outbound_fanout(&base_other).unwrap();
        let event = f.publication.event_id.clone();
        let cross_group = extra_fanout(&base_other, 0xa2, Some(&event), None, false);
        f.owner().storage.put_outbound_fanout(&cross_group).unwrap();
        f.check_refused("stream_hold_integrity");
        f.owner()
            .storage
            .delete_outbound_fanout(cross_group.message_id())
            .unwrap();
        let same_group = extra_fanout(&exact, 0xa1, None, None, false);
        f.owner().storage.put_outbound_fanout(&same_group).unwrap();
        let queued = f.queue(other_group.clone());
        let owner = f.owner();
        // An unrelated cancelled publisher on this group does not block
        // bookkeeping for the exact already-complete fanout.
        drop(
            owner
                .publication
                .hold_cancellations
                .observe(&exact.request().target),
        );
        let group = exact.group_id().unwrap();
        assert!(owner.publication.hold_cancellations.may_survive(group));
        let attempts = publish_attempts(owner);
        let mut expected = fanouts(owner);
        assert!(
            expected
                .iter()
                .any(|item| item.group_id() == Some(&other_group))
        );
        expected.retain(|item| item != &exact);
        let key = f.publication.stream_key.clone();
        let record = serde_json::to_vec(&f.owner().journal.stream_get(&key).unwrap()).unwrap();
        let live = f
            .owner()
            .streams
            .live
            .entry(key.clone())
            .or_insert_with(crate::stream_service::LiveStream::new);
        live.preparing = true;
        live.revision = 17;
        assert!(live.runner.is_none());
        let initial_live = f.owner().streams.live.len();
        assert_eq!(
            f.turn(|| Ok(MS), HoldAckFixture::Native).unwrap(),
            HoldTurn::TransportAcked
        );
        assert_eq!(publish_attempts(f.owner()), attempts);
        assert_eq!(fanouts(f.owner()), expected);
        assert_eq!(
            f.owner()
                .storage
                .list_queued_outbound_intents(&other_group)
                .unwrap(),
            vec![queued]
        );
        assert!(f.owner().publication.hold_cancellations.may_survive(group));
        assert!(f.owner().stream_hold_witnesses.is_empty());
        assert_eq!(f.owner().streams.live.len(), initial_live);
        let live = &f.owner().streams.live[&key];
        assert!(live.preparing && live.runner.is_none());
        assert_eq!(live.revision, 17);
        assert_eq!(
            serde_json::to_vec(&f.owner().journal.stream_get(&key).unwrap()).unwrap(),
            record
        );
        let row = f.row().unwrap();
        assert_eq!(row.state, "acked");
        assert!(row.payload.is_empty() && row.native_id.is_none() && row.evidence.is_none());
        let acknowledged = first_hold(&f.watch);
        assert_eq!(acknowledged.observed_revision, f.hold.observed_revision + 1);
        assert_eq!(acknowledged.state, HoldState::TransportAcked);
        assert_eq!(acknowledged.evidence, HoldEvidence::NativeAckObserved);
        f.check_refused("stream_hold_already_acked");
        f.reopen();
        assert_eq!(first_hold(&f.watch), acknowledged);
        f.check_refused("stream_hold_already_acked");
    }

    #[tokio::test]
    async fn stream_hold_turn_injected_ack_and_journal_failures_require_exact_witness() {
        let mut f = HeldStream::new().await;
        let frozen = f.retain().await;
        let exact = complete(f.owner(), frozen);
        let evidence = published_stream_fanout(&exact).unwrap();
        let inventory = fanouts(f.owner());
        let attempts = publish_attempts(f.owner());
        f.owner()
            .journal
            .stream_test_hold_journal_fault(Some(StreamHoldJournalFault::Evidence))
            .unwrap();
        assert!(matches!(
            f.turn(|| Ok(MS), HoldAckFixture::Native),
            Err(Error::Storage("journal"))
        ));
        assert!(f.row().unwrap().evidence.is_none());
        assert_eq!(fanouts(f.owner()), inventory);

        f.owner()
            .journal
            .stream_test_hold_journal_fault(None)
            .unwrap();
        assert!(matches!(
            f.turn(|| Ok(MS), HoldAckFixture::Failed),
            Err(Error::Mdk("runtime"))
        ));
        let committed = f.row().unwrap().evidence.unwrap();
        assert_eq!(fanouts(f.owner()), inventory);
        assert_eq!(f.row().unwrap().state, "uncertain");
        assert_eq!(
            f.row().unwrap().native_id.as_deref(),
            Some(evidence.message_id.as_slice())
        );
        assert!(matches!(
            f.turn(|| Ok(MS), HoldAckFixture::NoDeletion),
            Err(Error::Invalid("stream_hold_owner_unknown"))
        ));
        assert_eq!(f.row().unwrap().evidence.unwrap(), committed);
        assert_eq!(fanouts(f.owner()), inventory);
        assert!(f.owner().stream_hold_witnesses.is_empty());

        f.owner()
            .journal
            .stream_test_hold_journal_fault(Some(StreamHoldJournalFault::Ack))
            .unwrap();
        assert!(matches!(
            f.turn(|| Ok(MS), HoldAckFixture::Native),
            Err(Error::Storage("journal"))
        ));
        assert!(!fanouts(f.owner()).contains(&exact));
        assert_eq!(first_hold(&f.watch), f.hold);
        assert_eq!(f.row().unwrap().evidence.unwrap(), committed);
        assert_eq!(f.owner().stream_hold_witnesses.len(), 1);
        let handle = f.hold.handle.clone();
        assert!(matches!(
            f.owner().stream_test_hold_turn(
                &handle,
                2,
                deadline(),
                || panic!("stale"),
                HoldAckFixture::Failed
            ),
            Err(Error::Invalid("stream_hold_stale_revision"))
        ));
        assert_eq!(f.owner().stream_hold_witnesses.len(), 1);

        // No ordinary submit/drain pass runs between fault and retry.
        f.owner()
            .journal
            .stream_test_hold_journal_fault(None)
            .unwrap();
        assert_eq!(
            f.turn(|| Ok(MS), HoldAckFixture::Failed).unwrap(),
            HoldTurn::TransportAcked
        );
        assert_eq!(publish_attempts(f.owner()), attempts);
        assert!(f.owner().stream_hold_witnesses.is_empty());
        f.reopen();
        assert_eq!(first_hold(&f.watch).state, HoldState::TransportAcked);
    }

    #[tokio::test]
    async fn stream_hold_turn_absence_without_exact_witness_is_unknown() {
        let mut f = HeldStream::new().await;
        let frozen = f.retain().await;
        let exact = complete(f.owner(), frozen);
        let mut evidence = published_stream_fanout(&exact).unwrap();
        let attempts = publish_attempts(f.owner());
        f.owner()
            .journal
            .stream_test_hold_journal_fault(Some(StreamHoldJournalFault::Ack))
            .unwrap();
        assert!(matches!(
            f.turn(|| Ok(MS), HoldAckFixture::Native),
            Err(Error::Storage("journal"))
        ));
        assert_eq!(f.owner().stream_hold_witnesses.len(), 1);
        f.owner().storage.put_outbound_fanout(&exact).unwrap();
        assert!(matches!(
            f.turn(|| Ok(MS), HoldAckFixture::NoDeletion),
            Err(Error::Invalid("stream_hold_owner_unknown"))
        ));
        assert!(f.owner().stream_hold_witnesses.is_empty());
        f.owner()
            .storage
            .delete_outbound_fanout(exact.message_id())
            .unwrap();
        f.check_refused("stream_hold_owner_unknown");

        f.owner().storage.put_outbound_fanout(&exact).unwrap();
        assert!(matches!(
            f.turn(|| Ok(MS), HoldAckFixture::Native),
            Err(Error::Storage("journal"))
        ));
        assert_eq!(f.owner().stream_hold_witnesses.len(), 1);
        let inventory = fanouts(f.owner());
        evidence.source_epoch = cgka_traits::EpochId(evidence.source_epoch.0 + 1);
        f.owner()
            .journal
            .stream_publication_published(&evidence)
            .unwrap();
        f.check_refused("stream_hold_owner_unknown");
        assert!(f.owner().stream_hold_witnesses.is_empty());
        assert_eq!(f.row().unwrap().state, "uncertain");
        assert_eq!(fanouts(f.owner()), inventory);
        assert_eq!(publish_attempts(f.owner()), attempts);
        f.reopen();
        f.check_refused("stream_hold_owner_unknown");
        assert_eq!(fanouts(f.owner()), inventory);
    }

    #[tokio::test]
    async fn stream_hold_turn_retirement_clock_queue_recovery_and_repeats() {
        let mut f = HeldStream::new().await;
        let inventory = fanouts(f.owner());
        let attempts = publish_attempts(f.owner());
        for bad_clock in [Err(Error::Invalid("clock")), Ok(999), Ok(u64::MAX)] {
            assert!(matches!(
                f.turn(|| bad_clock, HoldAckFixture::Native),
                Err(Error::Invalid("clock"))
            ));
        }
        let handle = f.hold.handle.clone();
        let revision = f.hold.observed_revision;
        let mut sampled = false;
        assert!(matches!(
            f.owner().stream_test_hold_turn(
                &handle,
                revision,
                Instant::now(),
                || {
                    sampled = true;
                    Ok(MS)
                },
                HoldAckFixture::Native
            ),
            Err(Error::Invalid("stream_hold_owner_unknown"))
        ));
        assert!(sampled);
        assert!(matches!(
            f.owner().stream_test_hold_turn(
                "c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0",
                1,
                deadline(),
                || panic!("unknown"),
                HoldAckFixture::Native
            ),
            Err(Error::Invalid("stream_hold_unknown"))
        ));
        f.owner().recovery = true;
        f.check_refused("stream_hold_owner_unknown");
        f.owner().recovery = false;
        let queued = f.queue(f.group.clone());
        f.check_refused("stream_hold_transport_owned");
        assert_eq!(
            f.owner()
                .storage
                .list_queued_outbound_intents(&queued.group_id)
                .unwrap(),
            vec![queued.clone()]
        );
        f.owner()
            .storage
            .delete_queued_outbound_intent(&queued.id)
            .unwrap();
        assert_eq!(f.row().unwrap().state, "uncertain");
        assert_eq!(fanouts(f.owner()), inventory);

        let HoldTurn::Operator(recorded) = f.turn(|| Ok(MS), HoldAckFixture::Failed).unwrap()
        else {
            panic!("expected operator resolution");
        };
        let result = first_hold(&f.watch);
        assert_eq!(recorded.entry, result);
        assert_eq!(recorded.from_revision, revision);
        assert_eq!(recorded.at_unix_s, (MS / 1000) as i64);
        assert_eq!(result.state, HoldState::OperatorResolved);
        assert_eq!(result.observed_revision, revision + 1);
        assert!(f.row().is_none());
        assert_eq!(publish_attempts(f.owner()), attempts);
        assert_eq!(fanouts(f.owner()), inventory);
        f.reopen();
        let HoldTurn::Operator(repeated) = f
            .turn(
                || panic!("exact repeat must not sample the clock"),
                HoldAckFixture::Native,
            )
            .unwrap()
        else {
            panic!("expected preserved resolution");
        };
        assert_eq!(repeated.entry, recorded.entry);
        assert_eq!(repeated.at_unix_s, recorded.at_unix_s);
        assert_ne!(repeated.disposition, recorded.disposition);
    }

    #[tokio::test]
    async fn stream_hold_turn_conflicting_or_unacknowledgeable_fanouts_stay_uncertain() {
        let mut f = HeldStream::new().await;
        let exact = f.retain().await;
        f.check_refused("stream_hold_transport_owned");
        assert!(f.row().unwrap().evidence.is_none());
        let attempts = publish_attempts(f.owner());
        let event = f.publication.event_id.clone();
        f.owner()
            .storage
            .delete_outbound_fanout(exact.message_id())
            .unwrap();
        let mut request = exact.request().clone();
        let TransportPublishTarget::Group { endpoints, .. } = &mut request.target else {
            panic!("expected group publication target");
        };
        endpoints.push(TransportEndpoint("wss://127.0.0.1:10/".into()));
        let mut incomplete =
            OutboundFanout::stage(request, None, Some(f.group.clone()), MS).unwrap();
        incomplete
            .set_application_message(exact.application_message().unwrap().clone())
            .unwrap();
        incomplete.mark_target_accepted(0).unwrap();
        assert!(!incomplete.outcome().fanout_complete);
        f.owner().storage.put_outbound_fanout(&incomplete).unwrap();
        f.check_refused("stream_hold_transport_owned");
        assert!(f.row().unwrap().evidence.is_none());
        f.owner()
            .storage
            .delete_outbound_fanout(incomplete.message_id())
            .unwrap();
        let pending = extra_fanout(&exact, 0xb1, Some(&event), None, true);
        let pending = complete(f.owner(), pending);
        f.check_refused("stream_hold_transport_owned");
        assert!(f.row().unwrap().evidence.is_none());
        f.owner()
            .storage
            .delete_outbound_fanout(pending.message_id())
            .unwrap();
        let exact = complete(f.owner(), exact);
        let inventory = fanouts(f.owner());
        assert!(matches!(
            f.turn(|| Ok(u64::MAX), HoldAckFixture::Native),
            Err(Error::Invalid("clock"))
        ));
        assert_eq!(fanouts(f.owner()), inventory);
        assert!(f.row().unwrap().evidence.is_none());
        let native = exact.outcome().message_id;
        for conflict in [
            extra_fanout(&exact, 0xb2, Some(&event), None, false),
            extra_fanout(&exact, 0xb3, None, Some(&native), false),
        ] {
            f.owner().storage.put_outbound_fanout(&conflict).unwrap();
            let inventory = fanouts(f.owner());
            f.check_refused("stream_hold_integrity");
            assert_eq!(fanouts(f.owner()), inventory);
            f.owner()
                .storage
                .delete_outbound_fanout(conflict.message_id())
                .unwrap();
        }
        let mut wrong = published_stream_fanout(&exact).unwrap();
        wrong.message_id = MessageId::new(vec![0xfb; 32]);
        f.owner()
            .journal
            .stream_publication_published(&wrong)
            .unwrap();
        f.check_refused("stream_hold_integrity");
        assert_eq!(f.row().unwrap().state, "uncertain");
        assert_eq!(publish_attempts(f.owner()), attempts);
    }

    #[tokio::test]
    async fn stream_hold_turn_refuses_cancelled_clear_capacity_and_revision_overflow() {
        let mut f = HeldStream::new().await;
        let group = f.group.clone();
        let target = TransportPublishTarget::Group {
            group_id: group,
            transport_group_id: vec![42; 32],
            endpoints: vec![],
        };
        let owner = f.owner();
        let fanouts_before = fanouts(owner);
        let attempts = publish_attempts(owner);
        drop(owner.publication.hold_cancellations.observe(&target));
        f.check_refused("stream_hold_owner_unknown");
        assert_eq!(fanouts(f.owner()), fanouts_before);
        assert_eq!(publish_attempts(f.owner()), attempts);

        f.reopen();
        f.owner().journal.fixture_fill_resolved_holds().unwrap();
        assert!(matches!(
            f.turn(|| Ok(MS), HoldAckFixture::Native),
            Err(Error::Invalid("stream_hold_capacity"))
        ));
        assert_eq!(f.row().unwrap().state, "uncertain");
        let handle = f.hold.handle.clone();
        f.owner()
            .journal
            .fixture_hold_revision(&handle, i64::MAX)
            .unwrap();
        f.hold.observed_revision = i64::MAX;
        f.check_refused("stream_hold_integrity");
        assert_eq!(f.row().unwrap().state, "uncertain");
        assert_eq!(fanouts(f.owner()), fanouts_before);
    }

    #[tokio::test]
    async fn stream_hold_turn_blocks_unhydrated_and_quarantined_sdk_groups() {
        use cgka_traits::storage::GroupStorage;

        let mut f = HeldStream::new().await;
        let frozen = f.retain().await;
        let exact = complete(f.owner(), frozen);
        let group = f.group.clone();
        let keys = f.fixture.materials[1].signer();
        let owner = f.owner();
        let inventory = fanouts(owner);
        let (publication, routing) = (owner.publication.clone(), owner.routing.clone());
        let signer: Arc<dyn MarmotNostrSigner> = keys.clone();
        let config = SessionConfig::with_storage(
            owner.storage.clone(),
            Duration::ZERO,
            owner.account.as_slice().to_vec(),
            Box::new(NostrMlsPeeler::new().with_welcome_signer_arc(signer)),
        )
        .account_identity_proof_signer(Arc::new(ProofSigner(keys.clone())))
        .supported_app_components(
            default_group_components()
                .into_iter()
                .chain([NOSTR_ROUTING_COMPONENT_ID]),
        )
        .defer_group_hydration();
        let relay = owner.relay.clone();
        owner.runtime = AccountDeviceRuntime::open(config, || {
            Ok::<_, marmot_session::SessionError>((publication, routing, Publisher { keys, relay }))
        })
        .unwrap();
        assert!(owner.runtime.unhydrated_group_ids().contains(&group));
        f.check_refused("stream_hold_owner_unknown");

        let owner = f.owner();
        let mut stored = owner.storage.get_group(&group).unwrap();
        assert_eq!(stored.protocol_profile, ProtocolProfile::Current);
        stored.protocol_profile = ProtocolProfile::Legacy;
        owner.storage.put_group(&stored).unwrap();
        assert!(!owner.runtime.ensure_group_hydrated(&group).unwrap());
        assert!(
            owner
                .runtime
                .quarantined_groups()
                .iter()
                .any(|(id, _)| id == &group)
        );
        f.check_refused("stream_hold_owner_unknown");
        assert!(inventory.contains(&exact));
        assert_eq!(fanouts(f.owner()), inventory);
        let row = f.row().unwrap();
        assert_eq!(row.state, "uncertain");
        assert!(row.evidence.is_none());
    }
}
