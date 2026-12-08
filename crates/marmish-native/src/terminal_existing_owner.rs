//! Linux qualification owner for an already provisioned, private tmux slot.
#[path = "terminal_existing_owner_store.rs"]
mod store;
#[path = "terminal_existing_owner_tests.rs"]
mod tests;
#[path = "terminal_existing_owner_tmux.rs"]
mod tmux;

use super::{
    Attachment, CheckedLaunch, EXEC_GRACE, ReadStatus, STATUS_DEADLINE, Shutdown, WriteStatus,
    paths,
};
use crate::command_config::CommandConfig;
use crate::identity::{IdentityMaterial, ProfileLease};
use crate::{Error, Result};
use std::collections::{HashMap, hash_map::Entry};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
};
use std::thread;
use std::time::{Duration, Instant};
use store::{Account, Registry, Slot, SlotId, State};
use tmux::{Client, ClientProof, FixtureServers, Native};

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
const TICK: Duration = Duration::from_millis(10);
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
    pause_after_launch: AtomicBool,
    install_gate: Mutex<Option<InstallGate>>,
    worker_launches: AtomicUsize,
    completed_detaches: AtomicUsize,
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

struct InstallGate {
    reached: SyncSender<()>,
    proceed: Receiver<()>,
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

struct Departure {
    slot: Slot,
    quarantine: bool,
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
        let uid = paths::checked_uid()?;
        // SAFETY: getegid only reads the current effective group.
        let gid = unsafe { libc::getegid() };
        paths::daemon(daemon)?;
        let checked = Native::new(lease.root(), tmux, servers)?;
        let config = CommandConfig::load(lease.root())?;
        let registry = Registry::open(&lease, material, uid)?;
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
            pause_after_launch: AtomicBool::new(false),
            install_gate: Mutex::new(None),
            worker_launches: AtomicUsize::new(0),
            completed_detaches: AtomicUsize::new(0),
            pause_partial_at: AtomicUsize::new(0),
            partial_bytes: AtomicUsize::new(0),
        });
        let (management, requests) = sync_channel(8);
        let (io, io_requests) = sync_channel(32);
        let (departed, departures) = sync_channel(8);
        let (ready, initialized) = sync_channel(1);
        let (done, stopped) = sync_channel(1);
        let io_scope = scope.clone();
        let io_thread = thread::Builder::new()
            .name("terminal-private-io".into())
            .spawn(move || run_io(&io_scope, &io_requests, &departed))?;
        let mut control = Control {
            lease,
            registry,
            checked,
            daemon: daemon.to_owned(),
            tmux: tmux.to_owned(),
            scope: scope.clone(),
            sources: HashMap::new(),
            charged: HashMap::new(),
            monitors: HashMap::new(),
            serial: 0,
            io: io.clone(),
        };
        let spawned = thread::Builder::new()
            .name("terminal-private-control".into())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    control.run(&requests, &departures, ready)
                }));
                // A private control thread remains the shutdown keeper after the observation
                // timeout. Its lease outlives all admitted children and the I/O actor.
                control.shutdown(&departures);
                let io_result = io_thread.join();
                drop(control);
                if outcome.is_ok() && io_result.is_ok() {
                    let _ = done.send(());
                }
            });
        if let Err(error) = spawned {
            scope.request_stop();
            scope.installs_done.store(true, Ordering::Release);
            return Err(error.into());
        }
        initialized.recv().map_err(|_| UNAVAILABLE)??;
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
        registered.recv().map_err(|_| UNAVAILABLE)??;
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
    lease: ProfileLease,
    registry: Registry,
    checked: Native,
    daemon: PathBuf,
    tmux: PathBuf,
    scope: Arc<Scope>,
    sources: HashMap<[u8; 16], Registered>,
    charged: HashMap<SlotId, Account>,
    monitors: HashMap<SlotId, Monitor>,
    serial: u64,
    io: SyncSender<Io>,
}

impl Control {
    fn run(
        &mut self,
        requests: &Receiver<Manage>,
        departures: &Receiver<Departure>,
        ready: SyncSender<Result<()>>,
    ) {
        let result = self.recover();
        let failed = result.is_err();
        let orphaned = ready.send(result).is_err();
        if failed || orphaned {
            self.scope.request_stop();
        }
        while !self.scope.stopping.load(Ordering::Acquire) {
            while let Ok(departure) = departures.try_recv() {
                self.departed(departure);
            }
            self.sources
                .retain(|_, registered| registered.source.live());
            self.check_active();
            match requests.recv_timeout(TICK) {
                Ok(Manage::Register { source, reply }) => {
                    let _ = reply.send(self.register(source));
                }
                Ok(Manage::Start(start)) => self.start(start),
                Ok(Manage::Provision {
                    source,
                    default,
                    reply,
                }) => {
                    let _ = reply.send(self.provision(&source, default));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => (),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn shutdown(&mut self, departures: &Receiver<Departure>) {
        self.scope.request_stop();
        self.scope.installs_done.store(true, Ordering::Release);
        for departure in departures {
            self.departed(departure);
        }
    }

    fn check_active(&mut self) {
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
        if !source.live() || !self.sources.contains_key(&source.id) {
            return Err(STALE);
        }
        let account = source.principal.account;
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
            Ok(worker) => {
                let deadline = worker.start_by;
                if let Err(error) =
                    self.io
                        .try_send(Io::Install(Box::new(worker), request.reply, deadline))
                {
                    let message = match error {
                        TrySendError::Full(value) | TrySendError::Disconnected(value) => value,
                    };
                    if let Io::Install(mut worker, reply, _) = message {
                        reap(&mut worker.attachment);
                        self.departed(Departure {
                            slot: worker.slot,
                            quarantine: false,
                        });
                        let _ = reply.send(Err(CAPACITY));
                    }
                }
            }
            Err(error) => {
                let _ = request.reply.send(Err(error));
            }
        }
    }

    fn admit(&mut self, request: &Start) -> Result<Worker> {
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
            Ok(native) => {
                self.monitors.insert(
                    slot.id,
                    Monitor {
                        source: source.clone(),
                        native,
                        slot,
                        due: Instant::now() + CHECK_INTERVAL,
                        changed: false,
                    },
                );
                let attachment = candidate.take().ok_or(UNAVAILABLE)?;
                Ok(Worker {
                    claim,
                    slot,
                    source: source.clone(),
                    attached: Instant::now(),
                    start_by,
                    attachment,
                    pending_write: None,
                    queued_resize: None,
                })
            }
            Err(error) => {
                if let Some(mut attachment) = candidate {
                    reap(&mut attachment);
                    self.departed(Departure {
                        slot,
                        quarantine: live()
                            && matches!(error, Error::Invalid("terminal_owner_unavailable")),
                    });
                } else if matches!(error, Error::Invalid("terminal_owner_unavailable")) && live() {
                    if self.quarantine(slot).is_ok() {
                        self.charged.remove(&slot.id);
                    }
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
        while self.scope.pause_after_launch.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(TICK);
        }
        if !live() {
            return Err(STALE);
        }
        let native = ClientProof::of(custody.as_ref().ok_or(UNAVAILABLE)?)?;
        self.checked
            .inventory(slot, Client::Worker(&native), deadline, live)?;
        if !live() {
            return Err(STALE);
        }
        Ok(native)
    }

    fn departed(&mut self, event: Departure) {
        let slot = event.slot;
        let changed = self
            .monitors
            .remove(&slot.id)
            .is_some_and(|monitor| monitor.changed);
        let deadline = Instant::now() + NATIVE_BUDGET;
        if self
            .checked
            .inventory(slot, Client::None, deadline, || true)
            .is_ok()
        {
            if !(event.quarantine || changed) || self.quarantine(slot).is_ok() {
                self.charged.remove(&slot.id);
                self.scope
                    .completed_detaches
                    .fetch_add(1, Ordering::Release);
            }
        } else {
            // Keep the uncertain attachment charge until this owner stops. The persistent
            // slot stays quarantined even when a future owner obtains a fresh lease.
            let _ = self.quarantine(slot);
        }
    }
}

fn run_io(scope: &Scope, requests: &Receiver<Io>, departed: &SyncSender<Departure>) {
    let mut active = HashMap::<SlotId, Worker>::new();
    let mut retiring = Vec::new();
    loop {
        let expired: Vec<SlotId> = active
            .values()
            .filter(|worker| !worker.live())
            .map(|worker| worker.slot.id)
            .collect();
        for id in expired {
            if let Some(mut worker) = active.remove(&id) {
                worker.cancel_effects();
                retiring.push(worker);
            }
        }
        retiring.retain_mut(|worker: &mut Worker| {
            if !scope.pause_reap.load(Ordering::Acquire)
                && matches!(
                    worker.attachment.shutdown(Instant::now() + TICK),
                    Ok(Shutdown::Reaped)
                )
            {
                let _ = departed.send(Departure {
                    slot: worker.slot,
                    quarantine: false,
                });
                false
            } else {
                true
            }
        });
        for worker in active.values_mut() {
            worker.advance();
        }
        // Control sets installs_done only after the last possible install send.
        if scope.installs_done.load(Ordering::Acquire) && active.is_empty() && retiring.is_empty() {
            match requests.try_recv() {
                Ok(Io::Install(worker, reply, _)) => {
                    let _ = reply.send(Err(STALE));
                    retiring.push(*worker);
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
                    retiring.push(worker);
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
                if active.is_empty() && retiring.is_empty() {
                    break;
                }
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

fn reap(attachment: &mut Attachment) {
    while !matches!(
        attachment.shutdown(Instant::now() + TICK),
        Ok(Shutdown::Reaped)
    ) {
        thread::sleep(TICK);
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
