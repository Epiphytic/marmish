//! Linux qualification owner for an already provisioned, private tmux slot.
#[path = "terminal_existing_owner_store.rs"]
mod store;
#[path = "terminal_existing_owner_tests.rs"]
mod tests;
#[path = "terminal_existing_owner_tmux.rs"]
mod tmux;

use super::{
    Attachment, CheckedLaunch, ChildState, EXEC_GRACE, ReadStatus, STATUS_DEADLINE, Shutdown,
    WriteStatus, paths,
};
use crate::command_config::CommandConfig;
use crate::identity::{IdentityMaterial, ProfileLease};
use crate::{Error, Result};
use std::collections::{HashMap, HashSet, VecDeque, hash_map::Entry};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
};
use std::thread;
use std::time::{Duration, Instant};
use store::{Account, Registry, Slot, SlotId, State};
use tmux::{
    Client, ClientProof, DepartureClients, FixtureServers, Inventory, InventoryStep, LaunchClients,
    Native, ProbeFailure, ProbeOwner,
};

const UNAVAILABLE: Error = Error::Invalid("terminal_owner_unavailable");
const DENIED: Error = Error::Invalid("terminal_owner_denied");
const MISSING: Error = Error::Invalid("terminal_owner_missing");
const BUSY: Error = Error::Invalid("terminal_owner_busy");
const CAPACITY: Error = Error::Invalid("terminal_owner_capacity");
const STALE: Error = Error::Invalid("terminal_owner_stale");
const UNSUPPORTED: Error = Error::Invalid("terminal_owner_unsupported");
const NATIVE_BUDGET: Duration = Duration::from_secs(10);
const START_BUDGET: Duration = Duration::from_secs(60);
const MAX_AGE: Duration = Duration::from_secs(8 * 60 * 60);
const STOP_OBSERVATION: Duration = Duration::from_secs(5);
const PENDING: Error = Error::Invalid("terminal_owner_pending");
const CLEANUP_BACKOFF: Duration = Duration::from_millis(100);
const TICK: Duration = Duration::from_millis(10);
const DEPARTURE_SPACING: Duration = Duration::from_millis(250);
const DEPARTURE_ROUNDS: u8 = 7;
const FRAME: usize = 4096;
const CHECK_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
enum Selection {
    Default,
    Existing(SlotId),
    New,
    Observe,
    Takeover,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Claim {
    owner: [u8; 16],
    serial: u64,
    attachment: [u8; 16],
    source: [u8; 16],
    account: Account,
    slot: SlotId,
}

struct Principal {
    scope: Arc<Scope>,
    account: Account,
}

struct Scope {
    owner: [u8; 16],
    profile: String,
    server: Account,
    uid: u32,
    gid: u32,
    config: CommandConfig,
    stopping: AtomicBool,
    stop_turn: Mutex<()>,
    installs_done: AtomicBool,
    pause_reap: AtomicBool,
    launch_start_gate: Mutex<Option<(SlotId, BoundaryGate)>>,
    launch_child_gate: Mutex<Option<(SlotId, BoundaryGate)>>,
    launch_fixture: Mutex<Option<LaunchFixture>>,
    launch_observer: Mutex<Option<(SlotId, SyncSender<LaunchSettlement>)>>,
    install_gate: Mutex<Option<BoundaryGate>>,
    close_gate: Mutex<Option<BoundaryGate>>,
    departure_gate: Mutex<Option<DepartureGate>>,
    departure_observer: Mutex<Option<(SlotId, SyncSender<DepartureSettlement>)>>,
    lingering_fixture: Mutex<Option<LingeringFixture>>,
    verified_launch_gate: Mutex<Option<(SlotId, BoundaryGate)>>,
    pause_probe_reap: AtomicBool,
    fail_install: AtomicBool,
    worker_launches: AtomicUsize,
    monitor_turns: AtomicUsize,
    completed_detaches: AtomicUsize,
    departure_steps: AtomicUsize,
    pause_partial_at: AtomicUsize,
    partial_bytes: AtomicUsize,
}

impl Scope {
    fn stop_turn(&self) -> MutexGuard<'_, ()> {
        self.stop_turn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn request_stop(&self) {
        let _turn = self.stop_turn();
        self.stopping.store(true, Ordering::Release);
    }

    fn principal(self: &Arc<Self>, account: Account) -> Result<Principal> {
        if paths::checked_uid()? != self.uid
            // SAFETY: getegid only reads the current effective group.
            || unsafe { libc::getegid() } != self.gid
            || !self.config.terminal_allowed(&account)
            || self.stopping.load(Ordering::Acquire)
        {
            return Err(DENIED);
        }
        Ok(Principal {
            scope: self.clone(),
            account,
        })
    }
}

struct Source {
    id: [u8; 16],
    principal: Principal,
    fence: Mutex<bool>,
    next_issued: AtomicU64,
}

impl Source {
    fn lock(&self) -> MutexGuard<'_, bool> {
        self.fence.lock().unwrap_or_else(|error| {
            let mut guard = error.into_inner();
            *guard = false;
            guard
        })
    }

    fn retire(&self) {
        *self.lock() = false;
    }

    fn active(&self, guard: &MutexGuard<'_, bool>) -> bool {
        **guard
            && !self.principal.scope.stopping.load(Ordering::Acquire)
            && self
                .principal
                .scope
                .config
                .terminal_allowed(&self.principal.account)
    }

    fn live(&self) -> bool {
        self.active(&self.lock())
    }
}

struct Adapter {
    source: Arc<Source>,
    management: SyncSender<Manage>,
    io: SyncSender<Io>,
    pending: bool,
}

impl Adapter {
    fn start(
        &mut self,
        select: Selection,
        size: (u16, u16),
        deadline: Instant,
    ) -> Result<Receiver<Result<Claim>>> {
        if !self.source.live() {
            return Err(STALE);
        }
        if self.pending {
            return Err(BUSY);
        }
        let id = self.source.next_issued.load(Ordering::Acquire);
        if id == 0 {
            return Err(STALE);
        }
        let (reply, result) = sync_channel(1);
        let start = Start {
            source: self.source.clone(),
            id,
            selection: select,
            size,
            deadline: deadline.min(Instant::now() + START_BUDGET),
            reply,
        };
        send(&self.management, Manage::Start(start))?;
        self.pending = true;
        Ok(result)
    }

    fn joined(&mut self, result: Receiver<Result<Claim>>) -> Result<Claim> {
        let result = result.recv().map_err(|_| UNAVAILABLE)?;
        self.pending = false;
        result
    }

    fn effect(&self, claim: Claim, effect: Effect) -> Result<Receiver<Result<Applied>>> {
        if !self.source.live() {
            return Err(STALE);
        }
        let (reply, result) = sync_channel(1);
        send(
            &self.io,
            Io::Effect {
                source: self.source.clone(),
                claim,
                effect,
                reply,
            },
        )?;
        Ok(result)
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        self.source.retire();
    }
}

struct Start {
    source: Arc<Source>,
    id: u64,
    selection: Selection,
    size: (u16, u16),
    deadline: Instant,
    reply: SyncSender<Result<Claim>>,
}

enum Manage {
    Register {
        source: Arc<Source>,
        reply: SyncSender<Result<()>>,
    },
    Start(Start),
    Provision {
        source: Arc<Source>,
        default: bool,
        reply: SyncSender<Result<SlotId>>,
    },
}

enum Effect {
    Read,
    Write(Vec<u8>),
    Resize(u16, u16),
}

#[derive(Debug)]
enum Applied {
    Read(Vec<u8>),
    Complete,
    WouldBlock,
}

enum Io {
    Install(Box<Worker>, SyncSender<Result<Claim>>, Instant),
    Effect {
        source: Arc<Source>,
        claim: Claim,
        effect: Effect,
        reply: SyncSender<Result<Applied>>,
    },
}

struct Worker {
    claim: Claim,
    slot: Slot,
    source: Arc<Source>,
    attached: Instant,
    start_by: Instant,
    attachment: Attachment,
    pending_write: Option<(Vec<u8>, usize, SyncSender<Result<Applied>>)>,
    queued_resize: Option<ResizeRequest>,
}

struct BoundaryGate {
    reached: SyncSender<()>,
    proceed: Receiver<()>,
}

#[derive(Clone, Copy)]
enum DepartureBoundary {
    BeforeFirst,
    FirstChild,
    AfterFirst,
}

struct DepartureGate {
    slot: SlotId,
    round: u8,
    boundary: DepartureBoundary,
    reached: Option<SyncSender<DepartureReached>>,
    proceed: Receiver<()>,
}

struct DepartureReached {
    observed: Instant,
    deadline: Instant,
    child: Option<(u32, Instant)>,
}

struct ResizeRequest {
    rows: u16,
    cols: u16,
    reply: SyncSender<Result<Applied>>,
}

struct Monitor {
    source: Arc<Source>,
    slot: Slot,
    native: ClientProof,
    due: Instant,
    changed: bool,
}

struct PendingLaunch {
    worker: Worker,
    reply: SyncSender<Result<Claim>>,
    proof: ClientProof,
    inventory: Option<Inventory>,
    due: Instant,
    progress: DepartureProgress,
    parked: Option<Receiver<()>>,
    verified: bool,
}

impl PendingLaunch {
    fn slot(&self) -> Slot {
        self.worker.slot
    }

    fn owner(&self) -> ProbeOwner {
        ProbeOwner::Launch(
            self.slot().id,
            self.worker.claim.serial,
            self.progress.completed + 1,
        )
    }

    fn pause(&mut self, gate: &Mutex<Option<(SlotId, BoundaryGate)>>) {
        let mut gate = gate.lock().unwrap();
        if gate.as_ref().is_some_and(|(id, _)| *id == self.slot().id)
            && let Some((_, pause)) = gate.take()
        {
            let _ = pause.reached.try_send(());
            self.parked = Some(pause.proceed);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LaunchOutcome {
    Attached,
    Stale,
    Deadline,
    SlotChanged,
    WorkerExited,
    NativeFailure,
    SeventhEmpty,
    RetryCannotFit,
}

impl LaunchOutcome {
    fn failure(self) -> Option<(Error, bool)> {
        match self {
            Self::Attached => None,
            Self::Stale | Self::Deadline => Some((STALE, false)),
            _ => Some((UNAVAILABLE, true)),
        }
    }
}

struct LaunchFixture {
    slot: SlotId,
    serial: u64,
    empty_rounds: u8,
    fail_first_probe: bool,
    retry_gate: Option<BoundaryGate>,
}

#[derive(Debug)]
struct LaunchSettlement {
    outcome: LaunchOutcome,
    started: u8,
    completed: u8,
    retries_started: u8,
    completion_span: Option<Duration>,
}

#[derive(Clone, Copy)]
struct Departure {
    slot: Slot,
    quarantine: bool,
}

struct RecordedDeparture {
    event: Departure,
    prior: Option<ClientProof>,
    deadline: Instant,
    due: Instant,
    progress: DepartureProgress,
}

#[derive(Default)]
struct DepartureProgress {
    started: u8,
    completed: u8,
    first: Option<Instant>,
    last: Option<Instant>,
}

impl DepartureProgress {
    fn observe(&mut self, at: Instant) {
        self.completed += 1;
        self.first.get_or_insert(at);
        self.last = Some(at);
    }

    fn retry_due(&self, deadline: Instant) -> Option<Instant> {
        let due = self.last? + DEPARTURE_SPACING;
        (self.completed < DEPARTURE_ROUNDS && due < deadline).then_some(due)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DepartureOutcome {
    VerifiedEmpty,
    Unverified,
    CommandDeadline,
    DepartureDeadline,
    LingeringBudget,
}

#[derive(Debug)]
struct DepartureSettlement {
    outcome: DepartureOutcome,
    decided_at: Instant,
    attachment_charged: bool,
    started: u8,
    completed: u8,
    retries_started: u8,
    completion_span: Option<Duration>,
}

struct LingeringFixture {
    slot: SlotId,
    rounds: u8,
    retry_scheduled: bool,
}

impl Scope {
    fn take_lingering_sample(&self, slot: SlotId, round: u8) -> bool {
        let mut fixture = self.lingering_fixture.lock().unwrap();
        let Some(fixture) = fixture.as_mut().filter(|fixture| fixture.slot == slot) else {
            return false;
        };
        let bit = 1 << (round - 1);
        let selected = fixture.rounds & bit != 0;
        fixture.rounds &= !bit;
        selected
    }

    fn clear_departure_barrier(&self, slot: SlotId, round: u8) {
        let mut gate = self.departure_gate.lock().unwrap();
        if gate
            .as_ref()
            .is_some_and(|gate| (gate.slot, gate.round) == (slot, round))
        {
            gate.take();
        }
    }
}

struct ActiveDeparture {
    recorded: RecordedDeparture,
    inventory: Inventory,
}

struct PendingQuarantine {
    slot: Slot,
    departure: DepartureProof,
    retry_at: Instant,
}

#[derive(Clone, Copy)]
enum DepartureProof {
    NoAttachment,
    VerifiedDetach,
    UncertainDetach,
}

#[derive(Default)]
struct Reap {
    retry_at: Option<Instant>,
    lost: bool,
}

impl Reap {
    fn on_error(&mut self, error: &io::Error) {
        self.lost |= error.raw_os_error() == Some(libc::ECHILD);
        self.retry_at = Some(Instant::now() + CLEANUP_BACKOFF);
    }

    fn step(&mut self, operation: impl FnOnce() -> io::Result<Shutdown>) -> bool {
        if self.lost || self.retry_at.is_some_and(|next| Instant::now() < next) {
            return false;
        }
        match operation() {
            Ok(status) => status == Shutdown::Reaped,
            Err(error) => {
                self.on_error(&error);
                false
            }
        }
    }
}

struct RetiringAttachment {
    attachment: Attachment,
    departure: Departure,
    reap: Reap,
}

impl RetiringAttachment {
    fn new(mut attachment: Attachment, departure: Departure) -> Self {
        attachment.master.take();
        Self {
            attachment,
            departure,
            reap: Reap::default(),
        }
    }

    fn step(&mut self) -> bool {
        self.reap.step(|| match self.attachment.child.as_mut() {
            Some(child) => child.shutdown_step(),
            None => Ok(Shutdown::Reaped),
        })
    }

    fn finish(mut self) -> Departure {
        self.attachment.child.take();
        self.departure
    }
}

fn step_retirements(retiring: &mut Vec<RetiringAttachment>, completed: &mut VecDeque<Departure>) {
    completed.extend(
        retiring
            .extract_if(.., RetiringAttachment::step)
            .map(RetiringAttachment::finish),
    );
}

fn forward_departures(completed: &mut VecDeque<Departure>, receiver: &SyncSender<Departure>) {
    while let Some(event) = completed.pop_front() {
        if let Err(TrySendError::Full(event) | TrySendError::Disconnected(event)) =
            receiver.try_send(event)
        {
            completed.push_front(event);
            return;
        }
    }
}

struct Registered {
    source: Arc<Source>,
    last: u64,
}

struct Owner {
    scope: Arc<Scope>,
    management: SyncSender<Manage>,
    io: SyncSender<Io>,
    stopped: Receiver<()>,
    native_launches: Arc<AtomicUsize>,
}

impl Owner {
    fn new(
        lease: ProfileLease,
        material: &IdentityMaterial,
        daemon: &Path,
        tmux: &Path,
        servers: Arc<FixtureServers>,
    ) -> Result<Self> {
        Self::new_with_initialization(
            lease,
            material,
            daemon,
            tmux,
            servers,
            START_BUDGET + STOP_OBSERVATION,
            Control::recover,
        )
    }

    fn new_with_initialization(
        lease: ProfileLease,
        material: &IdentityMaterial,
        daemon: &Path,
        tmux: &Path,
        servers: Arc<FixtureServers>,
        observation: Duration,
        initialize: impl FnOnce(&mut Control) -> Result<()> + Send + 'static,
    ) -> Result<Self> {
        let uid = paths::checked_uid()?;
        // SAFETY: getegid only reads the current effective group.
        let gid = unsafe { libc::getegid() };
        paths::daemon(daemon)?;
        let checked = Native::new(lease.root(), tmux, servers)?;
        let config = CommandConfig::load(lease.root())?;
        let native_launches = checked.launches.clone();
        let scope = Arc::new(Scope {
            owner: random()?,
            profile: lease.profile_id().to_owned(),
            server: material.public_key().to_bytes(),
            uid,
            gid,
            config,
            stopping: AtomicBool::new(false),
            stop_turn: Mutex::new(()),
            installs_done: AtomicBool::new(false),
            pause_reap: AtomicBool::new(false),
            launch_start_gate: Mutex::new(None),
            launch_child_gate: Mutex::new(None),
            launch_fixture: Mutex::new(None),
            launch_observer: Mutex::new(None),
            install_gate: Mutex::new(None),
            close_gate: Mutex::new(None),
            departure_gate: Mutex::new(None),
            departure_observer: Mutex::new(None),
            lingering_fixture: Mutex::new(None),
            verified_launch_gate: Mutex::new(None),
            pause_probe_reap: AtomicBool::new(false),
            fail_install: AtomicBool::new(false),
            worker_launches: AtomicUsize::new(0),
            monitor_turns: AtomicUsize::new(0),
            completed_detaches: AtomicUsize::new(0),
            departure_steps: AtomicUsize::new(0),
            pause_partial_at: AtomicUsize::new(0),
            partial_bytes: AtomicUsize::new(0),
        });
        let (management, requests) = sync_channel(8);
        let (io, io_requests) = sync_channel(32);
        let (departed, departures) = sync_channel(8);
        let (ready, initialized) = sync_channel(1);
        let (done, stopped) = sync_channel(1);
        let registry = Registry::open(&lease, material, uid)?;
        let mut control = Control {
            registry,
            lease,
            checked,
            daemon: daemon.to_owned(),
            tmux: tmux.to_owned(),
            scope: scope.clone(),
            sources: HashMap::new(),
            charged: HashMap::new(),
            monitors: HashMap::new(),
            retiring: Vec::new(),
            waiting_departures: VecDeque::new(),
            active_departure: None,
            pending_launch: None,
            guarded_launch_departures: HashSet::new(),
            held_launch_departures: VecDeque::new(),
            next_departure_step: Instant::now(),
            pending_quarantines: VecDeque::new(),
            serial: 0,
            io: io.clone(),
        };
        thread::Builder::new()
            .name("terminal-private-control".into())
            .spawn(move || {
                let io_scope = control.scope.clone();
                let io_thread = thread::Builder::new()
                    .name("terminal-private-io".into())
                    .spawn(move || run_io(&io_scope, &io_requests, &departed));
                let mut ready = Some(ready);
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Err(error) = &io_thread {
                        return Err(Error::Io(io::Error::new(error.kind(), error.to_string())));
                    }
                    initialize(&mut control)?;
                    if control.scope.stopping.load(Ordering::Acquire)
                        || control.probe_pending()
                        || !control.retiring.is_empty()
                    {
                        return Err(UNAVAILABLE);
                    }
                    let ready = ready.take().ok_or(UNAVAILABLE)?;
                    if ready.try_send(Ok(())).is_ok() {
                        control.run(&requests, &departures);
                    }
                    Ok(())
                }));
                // A private control thread remains the shutdown keeper after the
                // caller's observation timeout. Release the lease before either
                // reporting a completed stop or finishing failed initialization.
                let clean = control.shutdown(&departures, io_thread);
                if let Some(ready) = ready {
                    let error = match outcome {
                        Ok(Err(error)) => error,
                        Ok(Ok(())) | Err(_) => UNAVAILABLE,
                    };
                    let _ = ready.try_send(Err(error));
                } else if clean && matches!(outcome, Ok(Ok(()))) {
                    let _ = done.try_send(());
                }
            })?;
        match initialized.recv_timeout(observation) {
            Ok(result) => result?,
            Err(RecvTimeoutError::Timeout) => {
                scope.request_stop();
                return Err(PENDING);
            }
            Err(RecvTimeoutError::Disconnected) => return Err(UNAVAILABLE),
        }
        Ok(Self {
            scope,
            management,
            io,
            stopped,
            native_launches,
        })
    }

    fn adapter(&self, account: Account) -> Result<Adapter> {
        let principal = self.scope.principal(account)?;
        let source = Arc::new(Source {
            id: random()?,
            principal,
            fence: Mutex::new(true),
            next_issued: AtomicU64::new(0),
        });
        let (reply, registered) = sync_channel(1);
        send(
            &self.management,
            Manage::Register {
                source: source.clone(),
                reply,
            },
        )?;
        match registered.recv_timeout(STOP_OBSERVATION) {
            Ok(result) => result?,
            Err(RecvTimeoutError::Timeout) => {
                source.retire();
                return Err(PENDING);
            }
            Err(RecvTimeoutError::Disconnected) => return Err(UNAVAILABLE),
        }
        Ok(Adapter {
            source,
            management: self.management.clone(),
            io: self.io.clone(),
            pending: false,
        })
    }

    fn provision(&self, adapter: &Adapter, default: bool) -> Result<SlotId> {
        let (reply, result) = sync_channel(1);
        send(
            &self.management,
            Manage::Provision {
                source: adapter.source.clone(),
                default,
                reply,
            },
        )?;
        result.recv().map_err(|_| UNAVAILABLE)?
    }

    fn stop(&self, observation: Duration) -> bool {
        self.scope.request_stop();
        self.stopped
            .recv_timeout(observation.min(STOP_OBSERVATION))
            .is_ok()
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.scope.request_stop();
    }
}

struct Control {
    // Fallback drop order matters: ProfileLease explicitly unlocks on drop.
    registry: Registry,
    lease: ProfileLease,
    checked: Native,
    daemon: PathBuf,
    tmux: PathBuf,
    scope: Arc<Scope>,
    sources: HashMap<[u8; 16], Registered>,
    charged: HashMap<SlotId, Account>,
    monitors: HashMap<SlotId, Monitor>,
    retiring: Vec<RetiringAttachment>,
    waiting_departures: VecDeque<RecordedDeparture>,
    active_departure: Option<ActiveDeparture>,
    pending_launch: Option<PendingLaunch>,
    // A failed launch has no monitor. Keep its exact slot guard until
    // departure settles, and keep the lease on an unresolved registry mismatch.
    guarded_launch_departures: HashSet<SlotId>,
    held_launch_departures: VecDeque<RecordedDeparture>,
    next_departure_step: Instant,
    pending_quarantines: VecDeque<PendingQuarantine>,
    serial: u64,
    io: SyncSender<Io>,
}

impl Control {
    fn run(&mut self, requests: &Receiver<Manage>, departures: &Receiver<Departure>) {
        while !self.scope.stopping.load(Ordering::Acquire) {
            self.advance_cleanup(departures);
            self.sources
                .retain(|_, registered| registered.source.live());
            if !self.probe_pending() {
                self.check_active();
            }
            match requests.recv_timeout(TICK) {
                Ok(Manage::Register { source, reply }) => {
                    let id = source.id;
                    let result = self.register(source);
                    let inserted = result.is_ok();
                    if reply.try_send(result).is_err() && inserted {
                        self.sources.remove(&id);
                    }
                }
                Ok(Manage::Start(start)) => self.start(start),
                Ok(Manage::Provision {
                    source,
                    default,
                    reply,
                }) => {
                    let _ = reply.try_send(self.provision(&source, default));
                }
                Err(RecvTimeoutError::Timeout) => (),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn advance_cleanup(&mut self, departures: &Receiver<Departure>) {
        if !self.scope.pause_reap.load(Ordering::Acquire) {
            let mut reaped = VecDeque::new();
            step_retirements(&mut self.retiring, &mut reaped);
            for event in reaped {
                self.record_departure(event, Instant::now());
            }
        }
        for event in departures.try_iter() {
            self.record_departure(event, Instant::now());
        }
        if let Some(index) = self
            .held_launch_departures
            .iter()
            .position(|recorded| self.slot_current(recorded.event.slot))
        {
            let recorded = self.held_launch_departures.remove(index).unwrap();
            self.waiting_departures.push_back(recorded);
        }
        let now = Instant::now();
        if let Some(candidate) = self.pending_launch.as_ref()
            && let Some(outcome) = self.launch_fence(candidate, now)
        {
            self.settle_pending_launch(outcome);
        }
        self.advance_departures(now);
    }

    fn probe_pending(&self) -> bool {
        self.checked.probe_pending()
            || self.pending_launch.is_some()
            || !self.held_launch_departures.is_empty()
            || !self.waiting_departures.is_empty()
            || self.active_departure.is_some()
            || !self.pending_quarantines.is_empty()
    }

    fn slot_current(&self, slot: Slot) -> bool {
        matches!(self.registry.ready(slot.account, Some(slot.id)), Ok(Some(current)) if current == slot)
    }

    fn changed_launch_departure(&self, slot: Slot) -> bool {
        self.guarded_launch_departures.contains(&slot.id) && !self.slot_current(slot)
    }

    fn record_departure(&mut self, mut event: Departure, now: Instant) {
        let monitor = self.monitors.remove(&event.slot.id);
        event.quarantine |= monitor.as_ref().is_some_and(|monitor| monitor.changed);
        let mismatched = monitor
            .as_ref()
            .is_some_and(|monitor| monitor.slot != event.slot);
        let recorded = RecordedDeparture {
            event,
            prior: monitor
                .filter(|_| !mismatched)
                .map(|monitor| monitor.native),
            deadline: now + NATIVE_BUDGET,
            due: now,
            progress: DepartureProgress::default(),
        };
        if self.changed_launch_departure(recorded.event.slot) {
            self.held_launch_departures.push_back(recorded);
        } else if mismatched {
            self.settle_departure(
                recorded,
                DepartureOutcome::Unverified,
                now.max(Instant::now()),
            );
        } else {
            self.waiting_departures.push_back(recorded);
        }
    }

    fn advance_departures(&mut self, now: Instant) {
        if self
            .pending_quarantines
            .front()
            .is_some_and(|pending| pending.retry_at <= now)
            && let Some(pending) = self.pending_quarantines.pop_front()
        {
            self.quarantine_departure(pending.slot, pending.departure);
        }
        // Persistent settlement may have consumed part of the native budget.
        let mut now = now.max(Instant::now());
        while let Some(index) = self
            .waiting_departures
            .iter()
            .position(|record| record.deadline <= now)
        {
            let expired = self.waiting_departures.remove(index).unwrap();
            self.settle_departure(expired, DepartureOutcome::DepartureDeadline, now);
            now = now.max(Instant::now());
        }

        let child = self
            .active_departure
            .as_ref()
            .and_then(|active| self.checked.inventory_child(active.inventory.owner));
        if self
            .active_departure
            .as_ref()
            .is_some_and(|active| self.changed_launch_departure(active.recorded.event.slot))
        {
            let recorded = self.end_observation();
            self.held_launch_departures.push_back(recorded);
            return;
        }
        if let Some(active) = self.active_departure.as_ref() {
            let expired = if now >= active.recorded.deadline {
                Some(DepartureOutcome::DepartureDeadline)
            } else if child.is_some_and(|(_, deadline)| now >= deadline) {
                Some(DepartureOutcome::CommandDeadline)
            } else {
                None
            };
            if let Some(outcome) = expired {
                let recorded = self.end_observation();
                self.settle_departure(recorded, outcome, now);
                return;
            }
        }

        if now < self.next_departure_step {
            return;
        }
        self.next_departure_step = now + TICK;

        // Finish an active observation or reap its failed child before reserving
        // any probe. Due departures take priority between launch rounds.
        if let Some(active) = self.active_departure.as_ref() {
            if !self.departure_parked(active, child) {
                self.advance_observation(now);
            }
        } else if let Some(owner) = self.checked.failed_probe_owner() {
            if !self.scope.pause_reap.load(Ordering::Acquire)
                && !self.scope.pause_probe_reap.load(Ordering::Acquire)
            {
                self.checked.reap_probe(owner);
            }
        } else if self
            .pending_launch
            .as_ref()
            .is_some_and(|candidate| candidate.inventory.is_some())
        {
            self.advance_pending_launch(now);
        } else if let Some(index) = self
            .waiting_departures
            .iter()
            .position(|record| record.due <= now)
        {
            let recorded = self.waiting_departures.remove(index).unwrap();
            let slot = recorded.event.slot;
            if self.changed_launch_departure(slot) {
                self.held_launch_departures.push_back(recorded);
                return;
            }
            let owner = ProbeOwner::Departure(slot.id, recorded.progress.completed + 1);
            match self.checked.reserve_inventory(slot, owner) {
                Ok(inventory) => {
                    self.active_departure = Some(ActiveDeparture {
                        recorded,
                        inventory,
                    });
                }
                Err(_) => self.settle_departure(
                    recorded,
                    DepartureOutcome::Unverified,
                    now.max(Instant::now()),
                ),
            }
        } else if self.pending_launch.is_some() {
            self.advance_pending_launch(now);
        }
    }

    fn advance_observation(&mut self, now: Instant) {
        let active = self.active_departure.as_mut().unwrap();
        let recorded = &mut active.recorded;
        let round = recorded.progress.completed + 1;
        let slot = recorded.event.slot.id;
        let was_started = active.inventory.started;
        self.scope.departure_steps.fetch_add(1, Ordering::Relaxed);
        let step = self.checked.advance_departure(
            &mut active.inventory,
            now,
            recorded.deadline,
            recorded.prior.as_ref(),
            || self.scope.take_lingering_sample(slot, round),
        );
        if !was_started && active.inventory.started {
            recorded.progress.started += 1;
        }
        if matches!(step, Ok(InventoryStep::Pending)) {
            return;
        }
        let mut recorded = self.end_observation();
        let (outcome, at) = match step {
            Ok(InventoryStep::Observed(clients, at)) => {
                recorded.progress.observe(at);
                match clients {
                    DepartureClients::Empty => (DepartureOutcome::VerifiedEmpty, at),
                    DepartureClients::Lingering => {
                        if let Some(due) = recorded.progress.retry_due(recorded.deadline) {
                            recorded.due = due;
                            self.waiting_departures.push_back(recorded);
                            if let Some(fixture) =
                                self.scope.lingering_fixture.lock().unwrap().as_mut()
                                && fixture.slot == slot
                            {
                                fixture.retry_scheduled = true;
                            }
                            return;
                        }
                        (DepartureOutcome::LingeringBudget, at)
                    }
                }
            }
            Err(ProbeFailure::InventoryDeadline(at)) => (DepartureOutcome::DepartureDeadline, at),
            Err(ProbeFailure::CommandDeadline(at)) if at >= recorded.deadline => {
                (DepartureOutcome::DepartureDeadline, at)
            }
            Err(ProbeFailure::CommandDeadline(at)) => (DepartureOutcome::CommandDeadline, at),
            Err(ProbeFailure::Unavailable(_)) => {
                (DepartureOutcome::Unverified, now.max(Instant::now()))
            }
            Ok(InventoryStep::Pending) => unreachable!(),
        };
        self.settle_departure(recorded, outcome, at);
    }

    fn departure_parked(&self, active: &ActiveDeparture, child: Option<(u32, Instant)>) -> bool {
        let mut gate = self
            .scope
            .departure_gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(barrier) = gate.as_mut() else {
            return false;
        };
        if (barrier.slot, barrier.round)
            != (
                active.recorded.event.slot.id,
                active.recorded.progress.completed + 1,
            )
        {
            return false;
        }
        if let Some(reached) = barrier.reached.as_ref() {
            let at_boundary = match barrier.boundary {
                DepartureBoundary::BeforeFirst => {
                    child.is_none() && active.inventory.before_first()
                }
                DepartureBoundary::FirstChild => child.is_some() && active.inventory.before_first(),
                DepartureBoundary::AfterFirst => {
                    child.is_none() && active.inventory.first_command_done()
                }
            };
            if !at_boundary {
                return false;
            }
            let _ = reached.try_send(DepartureReached {
                observed: Instant::now(),
                deadline: active.recorded.deadline,
                child,
            });
            barrier.reached = None;
        }
        if matches!(
            barrier.proceed.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ) {
            return true;
        }
        gate.take();
        false
    }

    fn end_observation(&mut self) -> RecordedDeparture {
        let active = self.active_departure.take().unwrap();
        let recorded = active.recorded;
        self.scope
            .clear_departure_barrier(recorded.event.slot.id, recorded.progress.completed + 1);
        self.checked.release_inventory(active.inventory.owner);
        recorded
    }

    fn shutdown(
        mut self,
        departures: &Receiver<Departure>,
        io_thread: io::Result<thread::JoinHandle<()>>,
    ) -> bool {
        self.scope.request_stop();
        self.scope.installs_done.store(true, Ordering::Release);
        if self.pending_launch.is_some() {
            self.settle_pending_launch(LaunchOutcome::Stale);
        }
        loop {
            self.advance_cleanup(departures);
            if io_thread.as_ref().map_or(true, |io| io.is_finished())
                && self.retiring.is_empty()
                && !self.probe_pending()
            {
                // Drain one final time after the I/O producer has stopped.
                self.advance_cleanup(departures);
                if !self.probe_pending() {
                    break;
                }
            }
            thread::sleep(TICK);
        }
        let clean = io_thread.is_ok_and(|io| io.join().is_ok());
        let Self {
            lease,
            mut registry,
            scope,
            ..
        } = self;
        let gate = scope
            .close_gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(gate) = gate {
            let _ = gate.reached.try_send(());
            while matches!(
                gate.proceed.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            ) {
                thread::sleep(CLEANUP_BACKOFF);
            }
        }
        while let Some(owned) = registry.try_close() {
            registry = owned;
            thread::sleep(CLEANUP_BACKOFF);
        }
        drop(lease);
        clean
    }

    fn check_active(&mut self) {
        self.scope.monitor_turns.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        if let Some(monitor) = self
            .monitors
            .values_mut()
            .filter(|value| value.source.live() && value.due <= now)
            .min_by_key(|value| value.due)
        {
            monitor.due = now + CHECK_INTERVAL;
            let live = || monitor.source.live();
            if self
                .checked
                .inventory(
                    monitor.slot,
                    Client::Worker(&monitor.native),
                    now + Duration::from_secs(6),
                    live,
                )
                .is_err()
                && live()
            {
                monitor.changed = true;
                monitor.source.retire();
            }
        }
    }

    fn recover(&mut self) -> Result<()> {
        if self.lease.profile_id() != self.scope.profile
            || self.lease.public_key().map(|key| key.to_bytes()) != Some(self.scope.server)
        {
            return Err(DENIED);
        }
        for mut slot in self.registry.slots()? {
            if self.scope.stopping.load(Ordering::Acquire) {
                return Err(STALE);
            }
            if self.checked.probe_pending() {
                return Err(UNAVAILABLE);
            }
            let deadline = Instant::now() + NATIVE_BUDGET;
            match slot.state {
                State::Prepared => self.quarantine(slot)?,
                State::Quarantined => (),
                State::Retiring => self.reclaim(slot, deadline)?,
                State::Provisioned | State::Ready => {
                    if self
                        .checked
                        .inventory(slot, Client::None, deadline, || true)
                        .is_err()
                    {
                        if self.checked.probe_pending() {
                            return Err(UNAVAILABLE);
                        }
                        self.quarantine(slot)?;
                        continue;
                    }
                    if slot.state == State::Provisioned {
                        slot = self.registry.transition(slot, State::Ready, slot.witness)?;
                    }
                    if !self.scope.config.terminal_allowed(&slot.account) {
                        slot = self
                            .registry
                            .transition(slot, State::Retiring, slot.witness)?;
                        self.reclaim(slot, deadline)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn reclaim(&self, slot: Slot, deadline: Instant) -> Result<()> {
        if self.checked.remove_retired(slot).is_ok() {
            return self.registry.retire(slot);
        }
        if self.checked.kill_verified(slot, deadline).is_err() {
            return self.quarantine(slot);
        }
        while Instant::now() < deadline {
            if self.checked.remove_retired(slot).is_ok() {
                return self.registry.retire(slot);
            }
            thread::sleep(TICK);
        }
        self.quarantine(slot)
    }

    fn quarantine(&self, slot: Slot) -> Result<()> {
        self.registry
            .transition(slot, State::Quarantined, slot.witness)
            .map(|_| ())
    }

    fn register(&mut self, source: Arc<Source>) -> Result<()> {
        if !Arc::ptr_eq(&self.scope, &source.principal.scope) || !source.live() {
            return Err(STALE);
        }
        if self.sources.len() >= 8
            || self
                .sources
                .values()
                .filter(|entry| entry.source.principal.account == source.principal.account)
                .count()
                >= 2
        {
            return Err(CAPACITY);
        }
        if self.sources.contains_key(&source.id) {
            return Err(STALE);
        }
        source.next_issued.store(1, Ordering::Release);
        self.sources
            .insert(source.id, Registered { source, last: 0 });
        Ok(())
    }

    fn provision(&mut self, source: &Source, default: bool) -> Result<SlotId> {
        if !source.live()
            || !self
                .sources
                .get(&source.id)
                .is_some_and(|registered| std::ptr::eq(registered.source.as_ref(), source))
        {
            return Err(STALE);
        }
        let account = source.principal.account;
        if !self.scope.config.terminal_allowed(&account) {
            return Err(DENIED);
        }
        if self.probe_pending() {
            return Err(UNAVAILABLE);
        }
        let slot = self
            .registry
            .prepare(random()?, account, random()?, default)?;
        let deadline = Instant::now() + NATIVE_BUDGET;
        let witness = match self.checked.provision_fixture(slot, deadline) {
            Ok(witness) => witness,
            Err(error) => {
                self.quarantine(slot)?;
                return Err(error);
            }
        };
        let slot = self
            .registry
            .transition(slot, State::Provisioned, Some(witness))?;
        self.registry
            .transition(slot, State::Ready, Some(witness))?;
        Ok(slot.id)
    }

    fn start(&mut self, request: Start) {
        match self.admit(&request) {
            Ok(candidate) => self.pending_launch = Some(candidate),
            Err(error) => {
                let _ = request.reply.try_send(Err(error));
            }
        }
    }

    fn install_verified_launch(&mut self, worker: Worker, reply: SyncSender<Result<Claim>>) {
        let deadline = worker.start_by;
        let install = Io::Install(Box::new(worker), reply, deadline);
        let result = if self.scope.fail_install.swap(false, Ordering::AcqRel) {
            Err(TrySendError::Full(install))
        } else {
            self.io.try_send(install)
        };
        if let Err(TrySendError::Full(message) | TrySendError::Disconnected(message)) = result
            && let Io::Install(worker, reply, _) = message
        {
            self.retiring.push(RetiringAttachment::new(
                worker.attachment,
                Departure {
                    slot: worker.slot,
                    quarantine: false,
                },
            ));
            let _ = reply.try_send(Err(CAPACITY));
        }
    }

    fn admit(&mut self, request: &Start) -> Result<PendingLaunch> {
        let start_by = request.deadline.min(Instant::now() + NATIVE_BUDGET);
        let source = &request.source;
        let registered = self.sources.get_mut(&source.id).ok_or(STALE)?;
        if !Arc::ptr_eq(&registered.source, source)
            || registered.last.checked_add(1) != Some(request.id)
        {
            return Err(STALE);
        }
        registered.last = request.id;
        source
            .next_issued
            .store(request.id.checked_add(1).unwrap_or(0), Ordering::Release);
        let live = || source.live() && Instant::now() < start_by;
        if !live() {
            return Err(STALE);
        }
        let selected = match request.selection {
            Selection::Default => None,
            Selection::Existing(slot) => Some(slot),
            Selection::New | Selection::Observe | Selection::Takeover => return Err(UNSUPPORTED),
        };
        let account = source.principal.account;
        let slot = self.registry.ready(account, selected)?.ok_or(MISSING)?;
        if self.charged.contains_key(&slot.id) {
            return Err(BUSY);
        }
        if self.charged.len() >= 8
            || self
                .charged
                .values()
                .filter(|owner| **owner == account)
                .count()
                >= 4
        {
            return Err(CAPACITY);
        }
        if self.probe_pending() {
            return Err(UNAVAILABLE);
        }
        let serial = self.serial.checked_add(1).ok_or(CAPACITY)?;
        let claim = Claim {
            owner: self.scope.owner,
            serial,
            attachment: random()?,
            source: source.id,
            account,
            slot: slot.id,
        };
        self.serial = serial;
        self.charged.insert(slot.id, account);
        let mut candidate = None;
        let result = self.launch(slot, claim, request.size, start_by, &live, &mut candidate);
        match result {
            Ok(proof) => {
                let mut candidate = PendingLaunch {
                    worker: Worker {
                        claim,
                        slot,
                        source: source.clone(),
                        attached: Instant::now(),
                        start_by,
                        attachment: candidate.take().ok_or(UNAVAILABLE)?,
                        pending_write: None,
                        queued_resize: None,
                    },
                    reply: request.reply.clone(),
                    proof,
                    inventory: None,
                    due: Instant::now(),
                    progress: DepartureProgress::default(),
                    parked: None,
                    verified: false,
                };
                candidate.pause(&self.scope.launch_start_gate);
                Ok(candidate)
            }
            Err(error) => {
                if let Some(attachment) = candidate {
                    self.guarded_launch_departures.insert(slot.id);
                    self.retiring.push(RetiringAttachment::new(
                        attachment,
                        Departure {
                            slot,
                            quarantine: live()
                                && matches!(error, Error::Invalid("terminal_owner_unavailable")),
                        },
                    ));
                } else if matches!(error, Error::Invalid("terminal_owner_unavailable")) && live() {
                    self.quarantine_departure(slot, DepartureProof::NoAttachment);
                } else {
                    self.charged.remove(&slot.id);
                }
                Err(error)
            }
        }
    }

    fn launch(
        &self,
        slot: Slot,
        claim: Claim,
        size: (u16, u16),
        deadline: Instant,
        live: &impl Fn() -> bool,
        custody: &mut Option<Attachment>,
    ) -> Result<ClientProof> {
        self.checked.inventory(slot, Client::None, deadline, live)?;
        if !live()
            || deadline.saturating_duration_since(Instant::now()) < STATUS_DEADLINE + EXEC_GRACE
        {
            return Err(STALE);
        }
        let socket = self.checked.socket(slot)?;
        let checked = CheckedLaunch::new(&self.daemon, &self.tmux, &socket, "shell")?;
        if !live() {
            return Err(STALE);
        }
        let attached = checked.launch_with(claim.serial, size.0, size.1, |failed| {
            self.scope.worker_launches.fetch_add(1, Ordering::Relaxed);
            *custody = Some(failed)
        })?;
        *custody = Some(attached);
        self.scope.worker_launches.fetch_add(1, Ordering::Release);
        if !live() {
            return Err(STALE);
        }
        ClientProof::of(custody.as_ref().ok_or(UNAVAILABLE)?)
    }

    fn launch_fence(&self, candidate: &PendingLaunch, now: Instant) -> Option<LaunchOutcome> {
        let source = &candidate.worker.source;
        let guard = source.lock();
        self.launch_fence_with_source(candidate, now, source.active(&guard))
    }

    fn launch_fence_with_source(
        &self,
        candidate: &PendingLaunch,
        now: Instant,
        source_active: bool,
    ) -> Option<LaunchOutcome> {
        let worker = &candidate.worker;
        if !source_active
            || !self
                .sources
                .get(&worker.source.id)
                .is_some_and(|registered| Arc::ptr_eq(&registered.source, &worker.source))
        {
            return Some(LaunchOutcome::Stale);
        }
        if now.max(Instant::now()) >= worker.start_by {
            return Some(LaunchOutcome::Deadline);
        }
        let slot_current = self.slot_current(worker.slot);
        let worker_live = slot_current && worker.native_live();
        if now.max(Instant::now()) >= worker.start_by {
            return Some(LaunchOutcome::Deadline);
        }
        if !slot_current {
            return Some(LaunchOutcome::SlotChanged);
        }
        if !worker_live {
            return Some(LaunchOutcome::WorkerExited);
        }
        None
    }

    fn advance_pending_launch(&mut self, now: Instant) {
        let Some(mut candidate) = self.pending_launch.take() else {
            return;
        };
        let outcome = self.step_launch(&mut candidate, now);
        self.pending_launch = Some(candidate);
        if let Some(outcome) = outcome {
            self.settle_pending_launch(outcome);
        }
    }

    fn step_launch(&self, candidate: &mut PendingLaunch, now: Instant) -> Option<LaunchOutcome> {
        if let Some(outcome) = self.launch_fence(candidate, now) {
            return Some(outcome);
        }
        if candidate.parked.as_ref().is_some_and(|proceed| {
            matches!(
                proceed.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            )
        }) || now < candidate.due
        {
            return None;
        }
        candidate.parked.take();
        if candidate.verified {
            return self
                .launch_fence(candidate, now)
                .or(Some(LaunchOutcome::Attached));
        }
        if candidate.inventory.is_none() {
            return match self
                .checked
                .reserve_inventory(candidate.slot(), candidate.owner())
            {
                Ok(inventory) => {
                    candidate.inventory = Some(inventory);
                    None
                }
                Err(_) => self
                    .launch_fence(candidate, now)
                    .or(Some(LaunchOutcome::NativeFailure)),
            };
        }
        let inject_failure = self
            .scope
            .launch_fixture
            .lock()
            .unwrap()
            .as_mut()
            .is_some_and(|fixture| {
                fixture.slot == candidate.slot().id
                    && fixture.serial == candidate.worker.claim.serial
                    && std::mem::take(&mut fixture.fail_first_probe)
            });
        let inventory = candidate.inventory.as_mut().unwrap();
        let started = inventory.started;
        if inject_failure {
            self.checked.fail_next_probe.store(true, Ordering::Release);
        }
        let step = self.checked.advance_launch(
            inventory,
            now,
            candidate.worker.start_by,
            &candidate.proof,
        );
        if inject_failure {
            self.checked.fail_next_probe.store(false, Ordering::Release);
        }
        let first_command = !started && inventory.started;
        if first_command {
            candidate.progress.started += 1;
        }
        if matches!(step, Ok(InventoryStep::Pending)) {
            if first_command && candidate.progress.started == 1 {
                candidate.pause(&self.scope.launch_child_gate);
            }
            return None;
        }
        self.checked
            .release_inventory(candidate.inventory.take().unwrap().owner);
        let decision_time = match &step {
            Ok(InventoryStep::Observed(_, at))
            | Err(ProbeFailure::CommandDeadline(at) | ProbeFailure::InventoryDeadline(at)) => *at,
            _ => now,
        };
        if let Some(outcome) = self.launch_fence(candidate, decision_time) {
            return Some(outcome);
        }
        let Ok(InventoryStep::Observed(clients, at)) = step else {
            return Some(LaunchOutcome::NativeFailure);
        };
        // Consume the round's fixture bit on a valid sample, even if tmux
        // already reported empty without the fixture.
        let hide_exact = self.take_empty_launch_sample(candidate);
        candidate.progress.observe(at);
        if clients == LaunchClients::Exact && !hide_exact {
            candidate.verified = true;
            candidate.pause(&self.scope.verified_launch_gate);
            if candidate.parked.is_some() {
                return None;
            }
            return self
                .launch_fence(candidate, at)
                .or(Some(LaunchOutcome::Attached));
        }
        self.schedule_launch_retry(candidate)
    }

    fn schedule_launch_retry(&self, candidate: &mut PendingLaunch) -> Option<LaunchOutcome> {
        if candidate.progress.completed == DEPARTURE_ROUNDS {
            return Some(LaunchOutcome::SeventhEmpty);
        }
        let Some(due) = candidate.progress.retry_due(candidate.worker.start_by) else {
            return Some(LaunchOutcome::RetryCannotFit);
        };
        candidate.due = due;
        let gate = self
            .scope
            .launch_fixture
            .lock()
            .unwrap()
            .as_mut()
            .filter(|fixture| {
                fixture.slot == candidate.slot().id
                    && fixture.serial == candidate.worker.claim.serial
            })
            .and_then(|fixture| fixture.retry_gate.take());
        if let Some(gate) = gate {
            let _ = gate.reached.try_send(());
            candidate.parked = Some(gate.proceed);
        }
        None
    }

    fn take_empty_launch_sample(&self, candidate: &PendingLaunch) -> bool {
        let mut fixture = self.scope.launch_fixture.lock().unwrap();
        let Some(fixture) = fixture.as_mut().filter(|fixture| {
            fixture.slot == candidate.slot().id && fixture.serial == candidate.worker.claim.serial
        }) else {
            return false;
        };
        let bit = 1 << candidate.progress.completed;
        let selected = fixture.empty_rounds & bit != 0;
        fixture.empty_rounds &= !bit;
        selected
    }

    fn settle_pending_launch(&mut self, outcome: LaunchOutcome) {
        let mut candidate = self.pending_launch.take().unwrap();
        if let Some(inventory) = candidate.inventory.take() {
            self.checked.release_inventory(inventory.owner);
        }
        let scope = self.scope.clone();
        let source = candidate.worker.source.clone();
        let _turn = scope.stop_turn();
        let source_fence = source.lock();
        let outcome = self
            .launch_fence_with_source(&candidate, Instant::now(), source.active(&source_fence))
            .unwrap_or(outcome);
        let slot = candidate.slot();
        let progress = &candidate.progress;
        let report = LaunchSettlement {
            outcome,
            started: progress.started,
            completed: progress.completed,
            retries_started: progress.started.saturating_sub(1),
            completion_span: progress
                .first
                .zip(progress.last)
                .map(|(first, last)| last.duration_since(first)),
        };
        match outcome.failure() {
            Some((error, quarantine)) => {
                self.guarded_launch_departures.insert(slot.id);
                self.retiring.push(RetiringAttachment::new(
                    candidate.worker.attachment,
                    Departure { slot, quarantine },
                ));
                let _ = candidate.reply.try_send(Err(error));
            }
            None => {
                let (worker, reply) = self.accept_launch(candidate);
                self.install_verified_launch(worker, reply);
            }
        }
        let mut observer = self.scope.launch_observer.lock().unwrap();
        if observer.as_ref().is_some_and(|(id, _)| *id == slot.id)
            && let Some((_, sender)) = observer.take()
        {
            let _ = sender.try_send(report);
        }
    }

    fn accept_launch(
        &mut self,
        mut candidate: PendingLaunch,
    ) -> (Worker, SyncSender<Result<Claim>>) {
        let now = Instant::now();
        self.monitors.insert(
            candidate.slot().id,
            Monitor {
                source: candidate.worker.source.clone(),
                native: candidate.proof,
                slot: candidate.worker.slot,
                due: now + CHECK_INTERVAL,
                changed: false,
            },
        );
        candidate.worker.attached = now;
        (candidate.worker, candidate.reply)
    }

    fn settle_departure(
        &mut self,
        recorded: RecordedDeparture,
        outcome: DepartureOutcome,
        decided_at: Instant,
    ) {
        let RecordedDeparture {
            event, progress, ..
        } = &recorded;
        self.scope
            .clear_departure_barrier(event.slot.id, progress.completed + 1);
        if self.changed_launch_departure(event.slot) {
            self.held_launch_departures.push_back(recorded);
            return;
        }
        if outcome != DepartureOutcome::VerifiedEmpty {
            self.quarantine_departure(event.slot, DepartureProof::UncertainDetach);
        } else if event.quarantine {
            self.quarantine_departure(event.slot, DepartureProof::VerifiedDetach);
        } else {
            self.finish_departure(event.slot);
        }

        // The one-shot reports the first terminal settlement. A persistence
        // retry can still be pending, so the fixture checks durable state after Stop.
        let mut observer = self.scope.departure_observer.lock().unwrap();
        if observer
            .as_ref()
            .is_some_and(|(slot, _)| *slot == event.slot.id)
            && let Some((_, observe)) = observer.take()
        {
            let _ = observe.try_send(DepartureSettlement {
                outcome,
                decided_at,
                attachment_charged: self.charged.contains_key(&event.slot.id),
                started: progress.started,
                completed: progress.completed,
                retries_started: progress.started.saturating_sub(1),
                completion_span: progress
                    .first
                    .zip(progress.last)
                    .filter(|(first, last)| first != last)
                    .map(|(first, last)| last.duration_since(first)),
            });
        }
    }

    fn quarantine_departure(&mut self, slot: Slot, departure: DepartureProof) {
        if self.changed_launch_departure(slot) || self.quarantine(slot).is_err() {
            self.pending_quarantines.push_back(PendingQuarantine {
                slot,
                departure,
                retry_at: Instant::now() + CLEANUP_BACKOFF,
            });
            return;
        }
        self.guarded_launch_departures.remove(&slot.id);
        match departure {
            DepartureProof::NoAttachment => {
                self.charged.remove(&slot.id);
            }
            DepartureProof::VerifiedDetach => self.finish_departure(slot),
            DepartureProof::UncertainDetach => (),
        }
    }

    fn finish_departure(&mut self, slot: Slot) {
        self.guarded_launch_departures.remove(&slot.id);
        self.charged.remove(&slot.id);
        self.scope
            .completed_detaches
            .fetch_add(1, Ordering::Release);
    }
}

fn run_io(scope: &Scope, requests: &Receiver<Io>, departed: &SyncSender<Departure>) {
    let mut active = HashMap::<SlotId, Worker>::new();
    let mut retiring = Vec::<RetiringAttachment>::new();
    let mut departures = VecDeque::new();
    loop {
        let expired: Vec<SlotId> = active
            .values()
            .filter(|worker| !worker.live())
            .map(|worker| worker.slot.id)
            .collect();
        for id in expired {
            if let Some(mut worker) = active.remove(&id) {
                worker.cancel_effects();
                retiring.push(worker.retiring());
            }
        }
        if !scope.pause_reap.load(Ordering::Acquire) {
            step_retirements(&mut retiring, &mut departures);
        }
        forward_departures(&mut departures, departed);
        for worker in active.values_mut() {
            worker.advance();
        }
        // Control sets installs_done only after the last possible install send.
        if scope.installs_done.load(Ordering::Acquire)
            && active.is_empty()
            && retiring.is_empty()
            && departures.is_empty()
        {
            match requests.try_recv() {
                Ok(Io::Install(worker, reply, _)) => {
                    let _ = reply.send(Err(STALE));
                    retiring.push(worker.retiring());
                }
                Ok(Io::Effect { reply, .. }) => {
                    let _ = reply.send(Err(STALE));
                }
                Err(_) => break,
            }
            continue;
        }
        match requests.recv_timeout(TICK) {
            Ok(Io::Install(worker, reply, deadline)) => {
                let gate = scope
                    .install_gate
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                if let Some(gate) = gate {
                    let _ = gate.reached.try_send(());
                    let _ = gate
                        .proceed
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()));
                }
                if let Some(worker) = install(scope, *worker, &reply, deadline, &mut active) {
                    retiring.push(worker.retiring());
                }
            }
            Ok(Io::Effect {
                source,
                claim,
                effect,
                reply,
            }) => match active.get_mut(&claim.slot) {
                Some(worker) if worker.claim == claim && Arc::ptr_eq(&source, &worker.source) => {
                    worker.effect(effect, reply)
                }
                _ => {
                    let _ = reply.send(Err(STALE));
                }
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                if active.is_empty() && retiring.is_empty() && departures.is_empty() {
                    break;
                }
                thread::sleep(TICK);
            }
        }
    }
}

fn install(
    scope: &Scope,
    worker: Worker,
    reply: &SyncSender<Result<Claim>>,
    deadline: Instant,
    active: &mut HashMap<SlotId, Worker>,
) -> Option<Worker> {
    let source = worker.source.clone();
    let _turn = scope.stop_turn();
    let guard = source.lock();
    let id = worker.slot.id;
    if source.active(&guard)
        && worker.native_live()
        && Instant::now() < deadline
        && let Entry::Vacant(slot) = active.entry(id)
    {
        let claim = worker.claim;
        slot.insert(worker);
        // A one-use buffered reply keeps acknowledgement inside the effect turn
        // without blocking. A vanished receiver leaves the worker in our custody.
        return match reply.try_send(Ok(claim)) {
            Ok(()) => None,
            Err(_) => active.remove(&id),
        };
    }
    let _ = reply.try_send(Err(STALE));
    Some(worker)
}

impl Worker {
    fn retiring(self) -> RetiringAttachment {
        RetiringAttachment::new(
            self.attachment,
            Departure {
                slot: self.slot,
                quarantine: false,
            },
        )
    }

    fn live(&self) -> bool {
        self.source.live() && self.native_live()
    }

    fn native_live(&self) -> bool {
        self.attached.elapsed() < MAX_AGE
            && self
                .attachment
                .child
                .as_ref()
                .is_some_and(|child| matches!(child.waitable(), Ok(false)))
    }

    fn effect(&mut self, effect: Effect, reply: SyncSender<Result<Applied>>) {
        let _turn = self.source.principal.scope.stop_turn();
        let mut guard = self.source.lock();
        if !self.source.active(&guard) || self.attached.elapsed() >= MAX_AGE {
            let _ = reply.send(Err(STALE));
            return;
        }
        let result = match effect {
            Effect::Write(bytes)
                if self.pending_write.is_none()
                    && self.queued_resize.is_none()
                    && !bytes.is_empty()
                    && bytes.len() <= FRAME =>
            {
                self.pending_write = Some((bytes, 0, reply));
                return;
            }
            Effect::Write(_) => Err(CAPACITY),
            Effect::Resize(rows, cols)
                if self.pending_write.is_some() && self.queued_resize.is_none() =>
            {
                self.queued_resize = Some(ResizeRequest { rows, cols, reply });
                return;
            }
            Effect::Resize(_, _) if self.queued_resize.is_some() => Err(CAPACITY),
            Effect::Resize(rows, cols) => self
                .attachment
                .resize(self.claim.serial, rows, cols)
                .map(|()| Applied::Complete),
            Effect::Read => {
                let mut buffer = vec![0; FRAME];
                match self.attachment.read(&mut buffer) {
                    Ok(ReadStatus::Data(count)) => {
                        buffer.truncate(count);
                        Ok(Applied::Read(buffer))
                    }
                    Ok(ReadStatus::WouldBlock) => Ok(Applied::WouldBlock),
                    Err(_) | Ok(ReadStatus::Hangup) => {
                        *guard = false;
                        Err(UNAVAILABLE)
                    }
                }
            }
        };
        let _ = reply.send(result);
    }

    fn cancel_effects(&mut self) {
        if let Some((_, _, reply)) = self.pending_write.take() {
            let _ = reply.send(Err(STALE));
        }
        if let Some(ResizeRequest { reply, .. }) = self.queued_resize.take() {
            let _ = reply.send(Err(STALE));
        }
    }

    fn advance(&mut self) {
        let _turn = self.source.principal.scope.stop_turn();
        let mut guard = self.source.lock();
        if !self.source.active(&guard) || self.attached.elapsed() >= MAX_AGE {
            return;
        }
        if let Some((bytes, offset, _)) = self.pending_write.as_mut() {
            // Qualification can cap the first real syscall and pause its retry without
            // replacing the PTY. Normal attachment frames use the entire remaining slice.
            let scope = &self.source.principal.scope;
            let test_limit = scope.pause_partial_at.load(Ordering::Acquire);
            if test_limit != 0 && *offset >= test_limit {
                return;
            }
            let end = if test_limit == 0 {
                bytes.len()
            } else {
                bytes.len().min(test_limit)
            };
            let result = match self
                .attachment
                .write(self.claim.serial, &bytes[*offset..end])
            {
                Ok(WriteStatus::Partial(count)) => {
                    *offset += count;
                    scope.partial_bytes.store(*offset, Ordering::Release);
                    return;
                }
                Ok(WriteStatus::WouldBlock) => return,
                Ok(WriteStatus::Complete) if end < bytes.len() => {
                    *offset = end;
                    scope.partial_bytes.store(end, Ordering::Release);
                    return;
                }
                Ok(WriteStatus::Complete) => Ok(Applied::Complete),
                Err(_) | Ok(WriteStatus::Hangup) => {
                    *guard = false;
                    Err(UNAVAILABLE)
                }
            };
            if let Some((_, _, reply)) = self.pending_write.take() {
                let _ = reply.send(result);
            }
        }
        if !*guard {
            return;
        }
        if let Some(ResizeRequest { rows, cols, reply }) = self.queued_resize.take() {
            let _ = reply.send(
                self.attachment
                    .resize(self.claim.serial, rows, cols)
                    .map(|()| Applied::Complete),
            );
        }
    }
}

fn random() -> Result<[u8; 16]> {
    let mut value = [0; 16];
    getrandom::fill(&mut value).map_err(|_| UNAVAILABLE)?;
    Ok(value)
}

fn send<T>(queue: &SyncSender<T>, message: T) -> Result<()> {
    queue.try_send(message).map_err(|error| match error {
        TrySendError::Full(_) => CAPACITY,
        TrySendError::Disconnected(_) => UNAVAILABLE,
    })
}
