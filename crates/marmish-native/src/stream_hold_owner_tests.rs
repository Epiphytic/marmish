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
