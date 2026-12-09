//! Real local IPC with a single leased SDK owner and no relay traffic.
use super::owner_turn::{
    HeldStream, MS, complete, extra_fanout, fanouts, first_hold, publish_attempts,
};
use super::*;
use crate::ipc::hold_resolution::{Disposition, Outcome, raw_resolve, resolve};
use crate::journal::StreamHoldJournalFault;
use crate::mdk_adapter::stream_hold_runtime::HoldAckFixture;
use crate::stream_hold_inspection::{HoldEntry, HoldWatch};
use cgka_traits::storage::QueuedOutboundIntent;
use std::path::PathBuf;
use std::sync::mpsc as blocking;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

const TEST_WAIT: Duration = Duration::from_secs(10);
const OLDEST_ACK: &str = "00000000000000000000000000000001";

struct GatePause {
    entered: oneshot::Sender<()>,
    release: blocking::Receiver<()>,
}

struct Driver {
    held: HeldStream,
    ack: Option<HoldAckFixture>,
    gate: Option<GatePause>,
    wall_ms: u64,
    lose_reply: bool,
    sampled: usize,
    diagnostics: Vec<(&'static str, &'static str)>,
}

impl Driver {
    fn turn(&mut self, pending: ipc::Pending) {
        let Self {
            held,
            gate,
            ack,
            wall_ms,
            lose_reply,
            sampled,
            diagnostics,
        } = self;
        let (result, events) = crate::diagnostics::capture_events(|| {
            held.owner().stream_hold_ipc_turn(
                &pending,
                || {
                    *sampled += 1;
                    if let Some(gate) = gate.take() {
                        gate.entered.send(()).unwrap();
                        gate.release.recv_timeout(TEST_WAIT).unwrap();
                    }
                    Ok(*wall_ms)
                },
                ack.take().unwrap_or(HoldAckFixture::Native),
            )
        });
        diagnostics.extend(events);
        if let Some(reply) = result
            && !std::mem::take(lose_reply)
        {
            let _ = pending.respond.send(reply);
        }
    }

    fn same_durable_hold(&mut self, expected: &DurableHold) {
        assert_eq!(&self.durable_hold(), expected);
    }

    fn durable_hold(&mut self) -> DurableHold {
        let group = self.held.group.clone();
        let visible = first_hold(&self.held.watch);
        let row = self
            .held
            .row()
            .map(|p| (p.state, p.payload, p.native_id, p.evidence, p.intent));
        let owner = self.held.owner();
        DurableHold {
            visible,
            row,
            fanouts: fanouts(owner),
            intents: owner.storage.list_queued_outbound_intents(&group).unwrap(),
            publish_attempts: publish_attempts(owner),
        }
    }

    fn check_replay_fences(&mut self) {
        let p = self.held.publication.clone();
        let app = cgka_traits::app_event::MarmotAppEvent::decode(&p.payload).unwrap();
        let journal = &mut self.held.owner().journal;
        journal.stream_queue_publication(&p).unwrap();
        journal
            .stream_enqueue_attempt(&p.stream_key, app.content.as_bytes(), MS, |_| {
                panic!("operator retirement must block creation of another application event")
            })
            .unwrap();
        assert!(
            journal
                .stream_publication(&p.group, &p.event_id)
                .unwrap()
                .is_none()
        );
    }
}

type PublicationState = (
    String,
    Vec<u8>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
);

#[derive(Debug, PartialEq)]
struct DurableHold {
    visible: HoldEntry,
    row: Option<PublicationState>,
    fanouts: Vec<cgka_traits::OutboundFanout>,
    intents: Vec<QueuedOutboundIntent>,
    publish_attempts: usize,
}

type Intervention = Box<dyn FnOnce(&mut Driver) + Send>;

struct LocalIpc {
    socket: PathBuf,
    initial: HoldEntry,
    other_group: Option<GroupId>,
    listener: Option<JoinHandle<crate::Result<()>>>,
    queue: mpsc::Sender<ipc::Pending>,
    intervention: Option<mpsc::UnboundedSender<Intervention>>,
    owner: Option<std::thread::JoinHandle<()>>,
}

impl LocalIpc {
    async fn open(retain: bool) -> Self {
        Self::open_with_other_group(retain, false).await
    }

    async fn open_with_other_group(retain: bool, make_other_group: bool) -> Self {
        let (queue, mut pending) = mpsc::channel(64);
        let (intervention, mut controls) = mpsc::unbounded_channel::<Intervention>();
        let (ready, initial) = oneshot::channel();
        let owner = std::thread::spawn(move || {
            current_runtime().block_on(async move {
                let mut held = HeldStream::new().await;
                let other_group = if make_other_group {
                    let (group, _) = tokio::time::timeout(
                        TEST_WAIT,
                        held.fixture.join_with_route(
                            &[1],
                            RoomPurpose::Command.description(),
                            false,
                            foundation::fresh_id(now().unwrap()).unwrap(),
                            NostrRoutingV1::new([43; 32], vec!["wss://127.0.0.1:9/".into()])
                                .unwrap(),
                        ),
                    )
                    .await
                    .unwrap();
                    Some(group)
                } else {
                    None
                };
                if retain {
                    let exact = held.retain().await;
                    complete(held.owner(), exact);
                }
                ready
                    .send((
                        held.fixture.profiles[1].socket_path(),
                        held.hold.clone(),
                        held.watch.clone(),
                        other_group,
                    ))
                    .unwrap();
                let mut driver = Driver {
                    held,
                    ack: None,
                    gate: None,
                    wall_ms: MS,
                    lose_reply: false,
                    sampled: 0,
                    diagnostics: Vec::new(),
                };
                loop {
                    tokio::select! {
                        biased;
                        control = controls.recv() => match control {
                            Some(control) => control(&mut driver),
                            None => break,
                        },
                        request = pending.recv() => match request {
                            Some(request) => driver.turn(request),
                            None => break,
                        },
                    }
                }
            })
        });
        let (socket, initial, holds, other_group) =
            tokio::time::timeout(Duration::from_secs(35), initial)
                .await
                .unwrap()
                .unwrap();
        let mut fixture = Self {
            socket,
            initial,
            other_group,
            listener: None,
            queue,
            intervention: Some(intervention),
            owner: Some(owner),
        };
        fixture.bind(holds);
        fixture
    }

    fn bind(&mut self, watch: HoldWatch) {
        let listener = ipc::bind(&self.socket).unwrap();
        self.listener = Some(tokio::spawn(ipc::serve_hold_resolution_fixture(
            listener,
            self.queue.clone(),
            watch,
        )));
    }

    fn post<R: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Driver) -> R + Send + 'static,
    ) -> oneshot::Receiver<R> {
        let (send, receive) = oneshot::channel();
        self.intervention
            .as_ref()
            .unwrap()
            .send(Box::new(move |driver| {
                let _ = send.send(action(driver));
            }))
            .unwrap();
        receive
    }

    async fn call<R: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Driver) -> R + Send + 'static,
    ) -> R {
        bounded(self.post(action)).await.unwrap()
    }

    async fn resolve(&self) -> Outcome {
        resolve(
            &self.socket,
            &self.initial.handle,
            self.initial.observed_revision,
        )
        .await
    }

    async fn listed(&self) -> HoldEntry {
        tokio::time::timeout(
            Duration::from_secs(1),
            ipc::stream_hold_list(&self.socket, None, None),
        )
        .await
        .unwrap()
        .unwrap()
        .holds
        .remove(0)
    }

    fn pending(&self, deadline: Instant) -> (ipc::Pending, oneshot::Receiver<ipc::Response>) {
        let (respond, receiver) = oneshot::channel();
        (
            ipc::Pending {
                request: ipc::Request::StreamHoldResolve {
                    handle: self.initial.handle.clone(),
                    observed_revision: self.initial.observed_revision,
                    acknowledge_possible_execution: true,
                },
                respond,
                deadline,
            },
            receiver,
        )
    }

    async fn stop_listening(&mut self) {
        let listener = self.listener.take().unwrap();
        listener.abort();
        assert!(listener.await.unwrap_err().is_cancelled());
    }

    async fn reopen(&mut self) {
        self.stop_listening().await;
        let hold_watch = self
            .call(|driver| {
                driver.held.reopen();
                driver.held.watch.clone()
            })
            .await;
        self.bind(hold_watch);
    }

    async fn close(mut self) {
        self.stop_listening().await;
        self.intervention.take();
        let owner = self.owner.take().unwrap();
        tokio::task::spawn_blocking(move || owner.join().unwrap())
            .await
            .unwrap();
        assert!(!self.socket.exists());
    }
}

impl Drop for LocalIpc {
    fn drop(&mut self) {
        if let Some(listener) = self.listener.take() {
            listener.abort();
        }
        self.intervention.take();
        if let Some(owner) = self.owner.take() {
            let _ = owner.join();
        }
    }
}

fn current_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

async fn bounded<T>(
    receiver: oneshot::Receiver<T>,
) -> std::result::Result<T, oneshot::error::RecvError> {
    tokio::time::timeout(TEST_WAIT, receiver).await.unwrap()
}

#[test]
fn stream_hold_ipc_rejects_nonconsent_and_recovers_exact_resolution() {
    let (private, diagnostics) =
        crate::diagnostics::capture_events(|| current_runtime().block_on(check_exact_resolution()));
    let diagnostics = format!("{diagnostics:?}");
    for value in private {
        assert!(!diagnostics.contains(&value));
    }
}

async fn check_exact_resolution() -> Vec<String> {
    use std::os::unix::fs::PermissionsExt;

    let mut fixture = LocalIpc::open(false).await;
    let second = LocalIpc::open(false).await;
    let handle = &fixture.initial.handle;
    assert_eq!(
        std::fs::symlink_metadata(&fixture.socket)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(fixture.listed().await, fixture.initial);
    assert_eq!(
        resolve(&second.socket, handle, 1).await,
        Outcome::Refused("stream_hold_unknown")
    );

    for (handle, revision, consent) in [
        (handle.as_str(), 1, false),
        (handle.as_str(), 0, true),
        ("bad", 1, true),
    ] {
        let reply = raw_resolve(&fixture.socket, handle, revision, consent)
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(reply).unwrap(),
            serde_json::json!({"ok":false,"result":null,"error":"invalid_request"})
        );
    }
    let (unused_tx, mut unused_rx) = mpsc::channel(1);
    let (_status, status) = watch::channel(ipc::Response::success("test"));
    fixture.stop_listening().await;
    let ordinary = ipc::bind(&fixture.socket).unwrap();
    let server = tokio::spawn(ipc::serve_with_holds(ordinary, unused_tx, status, None));
    assert_eq!(fixture.resolve().await, Outcome::Refused("invalid_request"));
    assert!(matches!(
        unused_rx.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
    fixture.rebind_for_test().await;

    let (left, right) = tokio::join!(second.resolve(), second.resolve());
    let (Outcome::Operator(left), Outcome::Operator(right)) = (left, right) else {
        panic!("both resolutions must be authoritative");
    };
    assert!(matches!(
        (left.disposition, right.disposition),
        (Disposition::Resolved, Disposition::AlreadyResolved)
            | (Disposition::AlreadyResolved, Disposition::Resolved)
    ));
    assert_eq!(left.hold, right.hold);
    assert_eq!(left.resolved_from_revision, right.resolved_from_revision);
    assert_eq!(second.listed().await, left.hold);

    let (before, private) = fixture
        .call(|d| {
            assert_eq!(d.sampled, 0);
            let p = &d.held.publication;
            let secret = vec![
                p.event_id.clone(),
                p.stream_key.clone(),
                hex::encode(&p.group),
                "127.0.0.1:9".into(),
            ];
            d.lose_reply = true;
            (d.durable_hold(), secret)
        })
        .await;
    assert_eq!(fixture.resolve().await, Outcome::Uncertain);
    let committed = fixture.listed().await;
    assert_eq!(committed.state, HoldState::OperatorResolved);
    assert_eq!(
        committed.observed_revision,
        fixture.initial.observed_revision + 1
    );
    fixture
        .call(move |d| {
            let after = d.durable_hold();
            assert!(after.row.is_none());
            assert_eq!(after.fanouts, before.fanouts);
            assert_eq!(after.intents, before.intents);
            assert_eq!(after.publish_attempts, before.publish_attempts);
            d.check_replay_fences();
        })
        .await;
    fixture.reopen().await;
    let raw = raw_resolve(
        &fixture.socket,
        &fixture.initial.handle,
        fixture.initial.observed_revision,
        true,
    )
    .await
    .unwrap();
    let value = serde_json::to_value(&raw).unwrap();
    assert_eq!(
        value,
        serde_json::json!({"ok":true,"result":null,"error":null,"stream_hold_resolution":{
            "schema":1,"hold":committed,"disposition":"already_resolved","resolved_from_revision":fixture.initial.observed_revision
        }})
    );
    let encoded = serde_json::to_string(&raw).unwrap();
    let owner_diagnostics = fixture
        .call(|d| {
            d.check_replay_fences();
            format!("{:?}", d.diagnostics)
        })
        .await;
    for value in &private {
        assert!(!encoded.contains(value));
        assert!(!owner_diagnostics.contains(value));
    }
    assert_eq!(
        resolve(
            &fixture.socket,
            &fixture.initial.handle,
            committed.observed_revision
        )
        .await,
        Outcome::Refused("stream_hold_stale_revision")
    );
    second.close().await;
    fixture.close().await;
    private
}

impl LocalIpc {
    async fn rebind_for_test(&mut self) {
        let watch = self.call(|d| d.held.watch.clone()).await;
        self.bind(watch);
    }
}

#[tokio::test]
async fn stream_hold_ipc_busy_and_queued_rejection_never_admit() {
    let fixture = LocalIpc::open(false).await;
    let (entered, park) = oneshot::channel();
    let (release, blocked) = blocking::channel();
    let done = fixture.post(move |d| {
        let before = d.durable_hold();
        entered.send(()).unwrap();
        blocked.recv_timeout(TEST_WAIT).unwrap();
        before
    });
    bounded(park).await.unwrap();
    let (expired, expired_reply) = fixture.pending(Instant::now());
    fixture
        .queue
        .try_send(expired)
        .unwrap_or_else(|_| panic!("queue refused expired fixture item"));
    for _ in 1..64 {
        let (closed, r) = fixture.pending(Instant::now() + TEST_WAIT);
        drop(r);
        fixture
            .queue
            .try_send(closed)
            .unwrap_or_else(|_| panic!("queue refused inert fixture item"));
    }
    assert_eq!(fixture.resolve().await, Outcome::Refused("busy"));
    assert_eq!(fixture.listed().await, fixture.initial);
    release.send(()).unwrap();
    let before = bounded(done).await.unwrap();
    assert!(bounded(expired_reply).await.is_err());
    drop(
        tokio::time::timeout(TEST_WAIT, fixture.queue.reserve_many(64))
            .await
            .unwrap()
            .unwrap(),
    );
    fixture
        .call(move |d| {
            assert_eq!(d.sampled, 0);
            d.same_durable_hold(&before);
        })
        .await;
    fixture.close().await;
}

async fn reject_each_final_gate(fixture: &LocalIpc) {
    for expire in [false, true] {
        let (entered, at_gate) = oneshot::channel();
        let (release, blocked) = blocking::channel();
        let (before, sampled) = fixture
            .call(move |d| {
                d.gate = Some(GatePause {
                    entered,
                    release: blocked,
                });
                (d.durable_hold(), d.sampled)
            })
            .await;
        let deadline = Instant::now()
            + if expire {
                Duration::from_secs(2)
            } else {
                TEST_WAIT
            };
        let (pending, receiver) = fixture.pending(deadline);
        fixture
            .queue
            .send(pending)
            .await
            .unwrap_or_else(|_| panic!("owner closed"));
        bounded(at_gate).await.unwrap();
        assert_eq!(fixture.listed().await, before.visible);
        if expire {
            tokio::time::sleep_until(deadline).await;
            release.send(()).unwrap();
            assert!(bounded(receiver).await.is_err());
        } else {
            drop(receiver);
            release.send(()).unwrap();
        }
        fixture
            .call(move |d| {
                assert_eq!(d.sampled, sampled + 1);
                d.same_durable_hold(&before);
            })
            .await;
    }
}

#[tokio::test]
async fn stream_hold_ipc_rechecks_admission_on_all_three_mutation_paths() {
    let clear = LocalIpc::open(false).await;
    reject_each_final_gate(&clear).await;
    clear.call(|d| d.wall_ms = 0).await;
    assert_eq!(clear.resolve().await, Outcome::Refused("stream_hold_clock"));
    clear
        .call(|d| assert!(d.held.row().unwrap().evidence.is_none()))
        .await;
    clear.close().await;

    let ack = LocalIpc::open(true).await;
    reject_each_final_gate(&ack).await;
    ack.call(|d| {
        d.held
            .owner()
            .journal
            .stream_test_hold_journal_fault(Some(StreamHoldJournalFault::Ack))
            .unwrap()
    })
    .await;
    assert_eq!(ack.resolve().await, Outcome::Uncertain);
    ack.call(|d| assert_eq!(d.held.owner().stream_hold_witnesses.len(), 1))
        .await;
    reject_each_final_gate(&ack).await;
    ack.call(|d| {
        d.held
            .owner()
            .journal
            .stream_test_hold_journal_fault(None)
            .unwrap()
    })
    .await;
    assert_eq!(ack.resolve().await, Outcome::TransportAcked);
    ack.close().await;
}

#[tokio::test]
async fn stream_hold_ipc_distinguishes_preflight_refusals_from_ambiguous_ack() {
    let mut fixture = LocalIpc::open(true).await;
    let queue = fixture.call(|d| d.held.queue(d.held.group.clone())).await;
    let before = fixture.call(Driver::durable_hold).await;
    assert_eq!(
        fixture.resolve().await,
        Outcome::Refused("stream_hold_transport_owned")
    );
    fixture
        .call(move |d| {
            d.same_durable_hold(&before);
            let owner = d.held.owner();
            owner
                .storage
                .delete_queued_outbound_intent(&queue.id)
                .unwrap();
            owner.recovery = true;
        })
        .await;
    let before = fixture.call(Driver::durable_hold).await;
    assert_eq!(
        fixture.resolve().await,
        Outcome::Refused("stream_hold_owner_unknown")
    );
    let fanouts_before = fixture
        .call(move |d| {
            d.same_durable_hold(&before);
            d.held.owner().recovery = false;
            d.ack = Some(HoldAckFixture::Failed);
            before.fanouts
        })
        .await;

    assert_eq!(fixture.resolve().await, Outcome::Uncertain);
    let (evidence, attempts) = fixture
        .call(move |d| {
            let after = d.durable_hold();
            assert_eq!(after.fanouts, fanouts_before);
            let (state, _, _, evidence, _) = after.row.unwrap();
            assert_eq!(state, "uncertain");
            assert!(evidence.is_some());
            assert!(d.held.owner().stream_hold_witnesses.is_empty());
            d.ack = Some(HoldAckFixture::NoDeletion);
            (evidence, after.publish_attempts)
        })
        .await;
    assert_eq!(fixture.resolve().await, Outcome::Uncertain);
    fixture
        .call(move |d| {
            let after = d.durable_hold();
            assert_eq!(after.row.unwrap().3, evidence);
            assert_eq!(after.publish_attempts, attempts);
            assert!(d.held.owner().stream_hold_witnesses.is_empty());
            d.held
                .owner()
                .journal
                .stream_test_hold_journal_fault(Some(StreamHoldJournalFault::Ack))
                .unwrap();
        })
        .await;
    assert_eq!(fixture.resolve().await, Outcome::Uncertain);
    fixture
        .call(|d| {
            assert_eq!(d.held.owner().stream_hold_witnesses.len(), 1);
            let event = d.held.publication.event_id.clone();
            assert!(!fanouts(d.held.owner()).iter().any(|fanout| {
                fanout
                    .application_message()
                    .is_some_and(|app| app.app_event_id == event)
            }));
            assert!(d.held.row().unwrap().evidence.is_some());
        })
        .await;
    fixture.reopen().await;
    fixture
        .call(|d| assert!(d.held.owner().stream_hold_witnesses.is_empty()))
        .await;
    assert_eq!(
        fixture.resolve().await,
        Outcome::Refused("stream_hold_owner_unknown")
    );
    assert_eq!(fixture.listed().await.state, HoldState::Uncertain);
    fixture.close().await;
}

#[tokio::test]
async fn stream_hold_ipc_lost_ack_is_authoritative_until_history_eviction() {
    let fixture = LocalIpc::open_with_other_group(true, true).await;
    let other_group = fixture.other_group.clone().unwrap();
    let (extra, unrelated_intent, attempts, record) = fixture
        .call(move |d| {
            let event = d.held.publication.event_id.clone();
            let key = d.held.publication.stream_key.clone();
            let owner = d.held.owner();
            owner.journal.stream_test_fill_ack_history().unwrap();
            let exact = fanouts(owner)
                .into_iter()
                .find(|fanout| {
                    fanout
                        .application_message()
                        .is_some_and(|app| app.app_event_id == event)
                })
                .unwrap();
            let extra = extra_fanout(&exact, 0x44, None, None, false);
            owner.storage.put_outbound_fanout(&extra).unwrap();
            let attempts = publish_attempts(owner);
            let record = serde_json::to_vec(&owner.journal.stream_get(&key).unwrap()).unwrap();
            let live = owner
                .streams
                .live
                .entry(key)
                .or_insert_with(crate::stream_service::LiveStream::new);
            live.preparing = true;
            live.revision = 17;
            drop(
                owner
                    .publication
                    .hold_cancellations
                    .observe(&exact.request().target),
            );
            let intent = d.held.queue(other_group);
            (extra, intent, attempts, record)
        })
        .await;
    assert_eq!(
        resolve(&fixture.socket, OLDEST_ACK, 91).await,
        Outcome::TransportAcked
    );
    fixture.call(|d| d.lose_reply = true).await;
    assert_eq!(fixture.resolve().await, Outcome::Uncertain);
    assert_eq!(
        resolve(&fixture.socket, &fixture.initial.handle, 99).await,
        Outcome::TransportAcked
    );
    assert_eq!(fixture.resolve().await, Outcome::TransportAcked);
    assert_eq!(
        resolve(&fixture.socket, OLDEST_ACK, 91).await,
        Outcome::Refused("stream_hold_unknown")
    );
    assert!(matches!(
        ipc::stream_hold_list(&fixture.socket, Some(OLDEST_ACK), Some(1)).await,
        Err(Error::Invalid("stream_hold_invalid_cursor"))
    ));
    fixture
        .call(move |d| {
            assert_eq!(d.held.row().unwrap().state, "acked");
            let key = d.held.publication.stream_key.clone();
            let owner = d.held.owner();
            assert!(owner.stream_hold_witnesses.is_empty());
            assert!(fanouts(owner).contains(&extra));
            assert_eq!(
                owner
                    .storage
                    .list_queued_outbound_intents(&unrelated_intent.group_id)
                    .unwrap(),
                vec![unrelated_intent]
            );
            assert_eq!(publish_attempts(owner), attempts);
            let live = &owner.streams.live[&key];
            assert!(live.preparing && live.runner.is_none());
            assert_eq!(live.revision, 17);
            assert_eq!(
                serde_json::to_vec(&owner.journal.stream_get(&key).unwrap()).unwrap(),
                record
            );
            assert!(
                owner
                    .publication
                    .hold_cancellations
                    .may_survive(extra.group_id().unwrap())
            );
        })
        .await;
    fixture.close().await;
}
