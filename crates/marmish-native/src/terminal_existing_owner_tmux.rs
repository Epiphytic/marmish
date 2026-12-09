//! Fixed operations for the test-only existing-session owner.
use super::store::{Process, Slot, SlotId, Witness};
use super::{Attachment, ChildState, Reap, UNAVAILABLE, paths};
use crate::{Error, Result};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::{
    ffi::OsStrExt,
    fs::{DirBuilderExt, FileTypeExt, MetadataExt},
};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

const MAX_OUTPUT: usize = 4096;
const PROBE: Duration = Duration::from_secs(2);

pub(super) struct Native {
    tmux: PathBuf,
    root: PathBuf,
    root_node: (u64, u64),
    uid: u32,
    boot: [u8; 16],
    namespace: (u64, u64),
    pub launches: Arc<AtomicUsize>,
    pub(super) fail_next_probe: AtomicBool,
    probe: Mutex<ProbeReservation>,
    servers: Arc<FixtureServers>,
}

const INVENTORY: [&[&str]; 3] = [
    &[
        "list-sessions",
        "-F",
        "#{session_name}|#{session_id}|#{session_created}|#{@marmish-owner-marker}|#{pid}|#{session_windows}",
    ],
    &[
        "list-panes",
        "-a",
        "-F",
        "#{session_id}|#{window_id}|#{pane_id}|#{pane_pid}|#{window_panes}",
    ],
    &[
        "list-clients",
        "-F",
        "#{session_id}|#{client_pid}|#{client_tty}",
    ],
];

#[derive(Default)]
struct ProbeReservation {
    owner: Option<ProbeOwner>,
    child: Option<ProbeChild>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProbeOwner {
    Standalone,
    Departure(SlotId, u8),
    Launch(SlotId, u64, u8),
}

struct ProbeChild {
    owner: ProbeOwner,
    child: ChildState,
    pipe: Option<ChildStdout>,
    output: Vec<u8>,
    deadline: Instant,
    failed: bool,
    reap: Reap,
}

impl ProbeChild {
    fn advance(&mut self, now: Instant) -> Option<ProbeResult<Vec<u8>>> {
        let now = now.max(Instant::now());
        if now >= self.deadline {
            self.fail();
            return Some(Err(ProbeFailure::CommandDeadline(now)));
        }
        if let Some(pipe) = self.pipe.as_mut() {
            let mut chunk = [0; 1024];
            match pipe.read(&mut chunk) {
                Ok(0) => self.pipe = None,
                Ok(count) if self.output.len() + count <= MAX_OUTPUT => {
                    self.output.extend_from_slice(&chunk[..count]);
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                _ => {
                    self.fail();
                    return Some(Err(ProbeFailure::Unavailable(UNAVAILABLE)));
                }
            }
            return None;
        }
        match self.child.child.try_wait() {
            Ok(Some(status)) if status.success() => Some(Ok(std::mem::take(&mut self.output))),
            Ok(Some(_)) => Some(Err(ProbeFailure::Unavailable(UNAVAILABLE))),
            Ok(None) => None,
            Err(error) => {
                self.reap.on_error(&error);
                self.fail();
                Some(Err(ProbeFailure::Unavailable(UNAVAILABLE)))
            }
        }
    }

    fn fail(&mut self) {
        self.pipe = None;
        self.failed = true;
    }
}

#[derive(Debug)]
pub(super) enum ProbeFailure {
    Unavailable(Error),
    CommandDeadline(Instant),
    InventoryDeadline(Instant),
}

type ProbeResult<T> = std::result::Result<T, ProbeFailure>;

impl From<Error> for ProbeFailure {
    fn from(error: Error) -> Self {
        Self::Unavailable(error)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DepartureClients {
    Empty,
    Lingering,
}

pub(super) enum InventoryStep<T> {
    Pending,
    Observed(T, Instant),
}

pub(super) struct Inventory {
    pub(super) owner: ProbeOwner,
    slot: Slot,
    expected: Witness,
    socket: PathBuf,
    rows: Vec<Vec<u8>>,
    pub(super) started: bool,
}

impl Inventory {
    pub(super) fn before_first(&self) -> bool {
        self.rows.is_empty()
    }

    pub(super) fn first_command_done(&self) -> bool {
        self.rows.len() == 1
    }
}

#[derive(Clone, Copy)]
pub(super) enum Client<'a> {
    None,
    Worker(&'a ClientProof),
}

pub(super) struct ClientProof {
    pid: i32,
    tty: Vec<u8>,
}

impl ClientProof {
    fn verify(&self, session: &str, clients: &[u8]) -> Result<()> {
        let [client_session, pid, tty] = single_row::<3>(clients)?;
        if client_session != session
            || pid.parse::<i32>().ok() != Some(self.pid)
            || self.tty != tty.as_bytes()
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }

    fn fixture_row(&self, session: &str) -> Vec<u8> {
        let mut row = format!("{session}|{}|", self.pid).into_bytes();
        row.extend_from_slice(&self.tty);
        row.push(b'\n');
        row
    }

    pub fn of(worker: &Attachment) -> Result<Self> {
        let child = worker.child.as_ref().ok_or(UNAVAILABLE)?;
        let master = worker.master.as_ref().ok_or(UNAVAILABLE)?;
        if child.waitable()? {
            return Err(UNAVAILABLE);
        }
        Ok(Self {
            pid: child.pid,
            tty: worker_tty(master)?,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum LaunchClients {
    Empty,
    Exact,
}

fn launch_clients(session: &str, clients: &[u8], candidate: &ClientProof) -> Result<LaunchClients> {
    if clients.is_empty() {
        return Ok(LaunchClients::Empty);
    }
    candidate.verify(session, clients)?;
    Ok(LaunchClients::Exact)
}

#[test]
fn launch_inventory_classifies_only_empty_or_exact_client() {
    let candidate = ClientProof {
        pid: 123,
        tty: b"/dev/pts/4".to_vec(),
    };
    let matching = b"$2|123|/dev/pts/4\n";
    assert_eq!(
        launch_clients("$2", b"", &candidate).unwrap(),
        LaunchClients::Empty
    );
    assert_eq!(
        launch_clients("$2", matching, &candidate).unwrap(),
        LaunchClients::Exact
    );
    for invalid in [
        b"\n".as_slice(),
        b"$3|123|/dev/pts/4\n",
        b"$2|324|/dev/pts/4\n",
        b"$2|123|/dev/pts/5\n",
        b"$2|123|/dev/pts/4\n$2|123|/dev/pts/4\n",
        b"$2|123",
    ] {
        assert!(launch_clients("$2", invalid, &candidate).is_err());
    }
}

fn departure_clients(
    session: &str,
    clients: &[u8],
    prior: Option<&ClientProof>,
) -> Result<DepartureClients> {
    if clients.is_empty() {
        return Ok(DepartureClients::Empty);
    }
    prior.ok_or(UNAVAILABLE)?.verify(session, clients)?;
    Ok(DepartureClients::Lingering)
}

#[test]
fn departure_clients_requires_an_exact_single_proven_row() {
    let prior = ClientProof {
        pid: 57,
        tty: b"/dev/pts/9".to_vec(),
    };
    let matching = prior.fixture_row("$3");
    assert_eq!(
        departure_clients("$3", &matching, Some(&prior)).unwrap(),
        DepartureClients::Lingering
    );
    assert_eq!(
        departure_clients("$3", b"", None).unwrap(),
        DepartureClients::Empty
    );
    for wrong in [
        b"$2|57|/dev/pts/9\n".as_slice(),
        b"$3|58|/dev/pts/9\n",
        b"$3|57|/dev/pts/8\n",
        b"$3|57|/dev/pts/9\n$3|57|/dev/pts/9\n",
        b"$3|57|/dev/pts/9",
        b"$3|57|/dev/pts/9|extra\n",
        b"$3|x|/dev/pts/9\n",
        b"\n",
        b"\xff\n",
    ] {
        assert!(departure_clients("$3", wrong, Some(&prior)).is_err());
    }
    assert!(departure_clients("$3", &matching, None).is_err());
}

#[derive(Default)]
pub(super) struct FixtureServers(Mutex<HashMap<SlotId, Child>>);

impl FixtureServers {
    fn add(&self, slot: SlotId, child: Child) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(slot, child);
    }

    pub(super) fn reap(&self, slot: SlotId) -> Result<()> {
        let mut servers = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(child) = servers.get_mut(&slot) {
            if child.try_wait()?.is_none() {
                return Err(UNAVAILABLE);
            }
            servers.remove(&slot);
        }
        Ok(())
    }
}

impl Drop for FixtureServers {
    fn drop(&mut self) {
        let servers = self
            .0
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for child in servers.values_mut() {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl Native {
    pub fn new(root: &Path, tmux: &Path, servers: Arc<FixtureServers>) -> Result<Self> {
        let uid = paths::checked_uid()?;
        crate::identity::check_dir(root)?;
        let root_stat = fs::symlink_metadata(root)?;
        let boot = read_bounded(Path::new("/proc/sys/kernel/random/boot_id"), 64)?;
        let boot = std::str::from_utf8(&boot).map_err(|_| UNAVAILABLE)?;
        let boot = boot.strip_suffix('\n').ok_or(UNAVAILABLE)?.replace('-', "");
        let boot = hex::decode(boot).map_err(|_| UNAVAILABLE)?;
        let namespace = fs::metadata("/proc/self/ns/pid")?;
        Ok(Self {
            tmux: paths::tmux(tmux, uid)?,
            root: root.to_owned(),
            root_node: (root_stat.dev(), root_stat.ino()),
            uid,
            boot: boot.try_into().map_err(|_| UNAVAILABLE)?,
            namespace: (namespace.dev(), namespace.ino()),
            launches: Arc::new(AtomicUsize::new(0)),
            fail_next_probe: AtomicBool::new(false),
            probe: Mutex::new(ProbeReservation::default()),
            servers,
        })
    }

    pub fn socket(&self, slot: Slot) -> Result<PathBuf> {
        let socket = self.root.join("t").join(hex::encode(slot.id)).join("s");
        if socket.as_os_str().as_bytes().len() > 103 {
            return Err(UNAVAILABLE);
        }
        Ok(socket)
    }

    pub fn provision_fixture(&self, slot: Slot, deadline: Instant) -> Result<Witness> {
        let socket = self.socket(slot)?;
        let directory = socket.parent().ok_or(UNAVAILABLE)?;
        let parent = directory.parent().ok_or(UNAVAILABLE)?;
        self.check_credentials()?;
        match fs::DirBuilder::new().mode(0o700).create(parent) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.into()),
        }
        self.checked_directory(parent)?;
        fs::DirBuilder::new().mode(0o700).create(directory)?;
        self.checked_directory(directory)?;
        let mut server = self.command(&socket, false)?;
        let child = server
            .arg("-D")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        self.launches.fetch_add(1, Ordering::Relaxed);
        self.servers.add(slot.id, child);
        while self.nodes(&socket).is_err() {
            if Instant::now() >= deadline {
                return Err(UNAVAILABLE);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let marker = hex::encode(slot.marker);
        self.run(
            &socket,
            true,
            &[
                "new-session",
                "-d",
                "-s",
                "shell",
                "-x",
                "80",
                "-y",
                "24",
                "/bin/sh",
                ";",
                "set-option",
                "-t",
                "shell",
                "@marmish-owner-marker",
                &marker,
                ";",
                "set-option",
                "-t",
                "shell",
                "status",
                "off",
                ";",
                "set-option",
                "-s",
                "exit-empty",
                "on",
            ],
            deadline,
        )?;
        self.inventory(slot, Client::None, deadline, || true)
    }

    pub fn inventory(
        &self,
        slot: Slot,
        client: Client<'_>,
        deadline: Instant,
        live: impl Fn() -> bool,
    ) -> Result<Witness> {
        self.check_credentials()?;
        let socket = self.socket(slot)?;
        let (directory, socket_node) = self.nodes(&socket)?;
        let sessions = self.read_if_live(&socket, INVENTORY[0], deadline, &live)?;
        session_row(slot, &sessions)?;
        let panes = self.read_if_live(&socket, INVENTORY[1], deadline, &live)?;
        pane_row(&sessions, &panes)?;
        let clients = self.read_if_live(&socket, INVENTORY[2], deadline, &live)?;
        let (witness, session) =
            self.inventory_witness(slot, (directory, socket_node), [&sessions, &panes])?;
        match client {
            Client::None if clients.is_empty() => (),
            Client::Worker(worker) => worker.verify(session, &clients)?,
            _ => return Err(UNAVAILABLE),
        }
        if self.nodes(&socket)? != (directory, socket_node) || !live() || Instant::now() >= deadline
        {
            return Err(UNAVAILABLE);
        }
        Ok(witness)
    }

    fn inventory_witness<'a>(
        &self,
        slot: Slot,
        (directory, socket): ((u64, u64), (u64, u64)),
        [sessions, panes]: [&'a [u8]; 2],
    ) -> Result<(Witness, &'a str)> {
        let [_, session, created, _, server, _] = session_row(slot, sessions)?;
        let [_, window, pane, pane_process, _] = pane_row(sessions, panes)?;
        let witness = Witness {
            boot: self.boot,
            namespace: self.namespace,
            directory,
            socket,
            server: self.process(server)?,
            pane: self.process(pane_process)?,
            session: native_id(session, '$')?,
            created: created.parse().map_err(|_| UNAVAILABLE)?,
            window: native_id(window, '@')?,
            pane_id: native_id(pane, '%')?,
        };
        if slot.witness.is_some_and(|expected| expected != witness) {
            return Err(UNAVAILABLE);
        }
        Ok((witness, session))
    }

    pub(super) fn reserve_inventory(&self, slot: Slot, owner: ProbeOwner) -> Result<Inventory> {
        let expected = slot.witness.ok_or(UNAVAILABLE)?;
        let socket = self.socket(slot)?;
        let mut probe = self.probe.lock().map_err(|_| UNAVAILABLE)?;
        if probe.owner.is_some() || probe.child.is_some() {
            return Err(UNAVAILABLE);
        }
        probe.owner = Some(owner);
        Ok(Inventory {
            owner,
            slot,
            expected,
            socket,
            rows: Vec::with_capacity(INVENTORY.len()),
            started: false,
        })
    }

    pub(super) fn inventory_child(&self, owner: ProbeOwner) -> Option<(u32, Instant)> {
        let probe = self.probe.lock().ok()?;
        let child = probe.child.as_ref().filter(|child| child.owner == owner)?;
        Some((child.child.child.id(), child.deadline))
    }

    pub(super) fn advance_departure(
        &self,
        inventory: &mut Inventory,
        now: Instant,
        deadline: Instant,
        prior: Option<&ClientProof>,
        inject_lingering: impl FnOnce() -> bool,
    ) -> ProbeResult<InventoryStep<DepartureClients>> {
        self.advance_inventory(inventory, now, deadline, |session, clients| {
            if clients.is_empty()
                && let Some(prior) = prior
                && inject_lingering()
            {
                return departure_clients(session, &prior.fixture_row(session), Some(prior));
            }
            departure_clients(session, clients, prior)
        })
    }

    pub(super) fn advance_launch(
        &self,
        inventory: &mut Inventory,
        now: Instant,
        deadline: Instant,
        candidate: &ClientProof,
    ) -> ProbeResult<InventoryStep<LaunchClients>> {
        self.advance_inventory(inventory, now, deadline, |session, clients| {
            launch_clients(session, clients, candidate)
        })
    }

    fn advance_inventory<T>(
        &self,
        inventory: &mut Inventory,
        now: Instant,
        deadline: Instant,
        classify: impl FnOnce(&str, &[u8]) -> Result<T>,
    ) -> ProbeResult<InventoryStep<T>> {
        let mut probe = self.probe.lock().map_err(|_| UNAVAILABLE)?;
        let now = now.max(Instant::now());
        if now >= deadline {
            return Err(ProbeFailure::InventoryDeadline(now));
        }
        if probe.owner != Some(inventory.owner) {
            return Err(UNAVAILABLE.into());
        }
        let stage = inventory.rows.len();
        let nodes = (inventory.expected.directory, inventory.expected.socket);
        if probe.child.is_none() {
            self.check_credentials()?;
            if self.nodes(&inventory.socket)? != nodes {
                return Err(UNAVAILABLE.into());
            }
            let mut command = self.command(&inventory.socket, true)?;
            command.args(INVENTORY[stage]);
            let now = now.max(Instant::now());
            if now >= deadline {
                return Err(ProbeFailure::InventoryDeadline(now));
            }
            let launched = self.spawn_probe(
                &mut probe,
                command,
                Stdio::null(),
                (now + PROBE).min(deadline),
            );
            inventory.started |= probe.child.is_some();
            launched?;
            return Ok(InventoryStep::Pending);
        }
        let Some(output) = Self::advance_probe(&mut probe, now) else {
            return Ok(InventoryStep::Pending);
        };
        inventory.rows.push(output?);
        match stage {
            0 => {
                session_row(inventory.slot, &inventory.rows[0])?;
            }
            1 => {
                pane_row(&inventory.rows[0], &inventory.rows[1])?;
            }
            _ => {
                self.check_credentials()?;
                if self.nodes(&inventory.socket)? != nodes {
                    return Err(UNAVAILABLE.into());
                }
                let (_, session) = self.inventory_witness(
                    inventory.slot,
                    nodes,
                    [&inventory.rows[0], &inventory.rows[1]],
                )?;
                let observed = classify(session, &inventory.rows[2]);
                self.check_credentials()?;
                if self.nodes(&inventory.socket)? != nodes {
                    return Err(UNAVAILABLE.into());
                }
                let observed_at = now.max(Instant::now());
                if observed_at >= deadline {
                    return Err(ProbeFailure::InventoryDeadline(observed_at));
                }
                return Ok(InventoryStep::Observed(observed?, observed_at));
            }
        }
        Ok(InventoryStep::Pending)
    }

    pub(super) fn release_inventory(&self, owner: ProbeOwner) {
        let mut probe = self
            .probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if probe.owner != Some(owner) {
            return;
        }
        probe.owner = None;
        if let Some(child) = probe.child.as_mut().filter(|child| child.owner == owner) {
            child.fail();
        }
    }

    pub fn kill_verified(&self, slot: Slot, deadline: Instant) -> Result<()> {
        let proof = self.inventory(slot, Client::None, deadline, || true)?;
        let target = format!("${}", proof.session);
        self.run(
            &self.socket(slot)?,
            true,
            &["kill-session", "-t", &target],
            deadline,
        )?;
        Ok(())
    }

    pub fn remove_retired(&self, slot: Slot) -> Result<()> {
        self.check_credentials()?;
        let proof = slot.witness.ok_or(UNAVAILABLE)?;
        if (proof.boot, proof.namespace) != (self.boot, self.namespace) {
            return Err(UNAVAILABLE);
        }
        // A dead or reused server PID is not proof by itself. An exact checked
        // directory and a missing or positively disconnected exact socket are also required.
        self.servers.reap(slot.id)?;
        match self.process(&proof.server.pid.to_string()) {
            Ok(current) if current != proof.server => (),
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => (),
            _ => return Err(UNAVAILABLE),
        }
        let socket = self.socket(slot)?;
        let directory = socket.parent().ok_or(UNAVAILABLE)?;
        if self.checked_directory(directory)? != proof.directory {
            return Err(UNAVAILABLE);
        }
        match fs::symlink_metadata(&socket) {
            Ok(metadata) => {
                if (metadata.dev(), metadata.ino()) != proof.socket
                    || !metadata.file_type().is_socket()
                    || metadata.uid() != self.uid
                    || !socket_refused(&socket)?
                    || self.nodes(&socket)? != (proof.directory, proof.socket)
                {
                    return Err(UNAVAILABLE);
                }
                fs::remove_file(&socket)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
        fs::remove_dir(directory)?;
        Ok(())
    }

    fn read_if_live(
        &self,
        socket: &Path,
        arguments: &[&str],
        deadline: Instant,
        live: &impl Fn() -> bool,
    ) -> Result<Vec<u8>> {
        if !live() {
            return Err(UNAVAILABLE);
        }
        self.run(socket, true, arguments, deadline)
    }

    fn check_credentials(&self) -> Result<()> {
        crate::identity::check_dir(&self.root)?;
        let root = fs::symlink_metadata(&self.root)?;
        if (root.dev(), root.ino()) != self.root_node
            || paths::checked_uid()? != self.uid
            || paths::tmux(&self.tmux, self.uid)? != self.tmux
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }

    fn checked_directory(&self, directory: &Path) -> Result<(u64, u64)> {
        let entry = fs::symlink_metadata(directory)?;
        if !entry.is_dir() || entry.uid() != self.uid || entry.mode() & 0o7777 != 0o700 {
            return Err(UNAVAILABLE);
        }
        Ok((entry.dev(), entry.ino()))
    }

    fn nodes(&self, socket: &Path) -> Result<((u64, u64), (u64, u64))> {
        let slot = socket.parent().ok_or(UNAVAILABLE)?;
        self.checked_directory(slot.parent().ok_or(UNAVAILABLE)?)?;
        let directory = self.checked_directory(slot)?;
        paths::socket(socket, self.uid)?;
        let node = fs::symlink_metadata(socket)?;
        if !node.file_type().is_socket() || node.uid() != self.uid {
            return Err(UNAVAILABLE);
        }
        Ok((directory, (node.dev(), node.ino())))
    }

    fn process(&self, pid: &str) -> Result<Process> {
        let pid: i32 = pid.parse().map_err(|_| UNAVAILABLE)?;
        if pid <= 0 {
            return Err(UNAVAILABLE);
        }
        let path = Path::new("/proc").join(pid.to_string());
        if fs::symlink_metadata(&path)?.uid() != self.uid {
            return Err(UNAVAILABLE);
        }
        let stat = read_bounded(&path.join("stat"), MAX_OUTPUT)?;
        let stat = std::str::from_utf8(&stat).map_err(|_| UNAVAILABLE)?;
        let (reported, fields) = stat.rsplit_once(") ").ok_or(UNAVAILABLE)?;
        if !reported.starts_with(&format!("{pid} (")) {
            return Err(UNAVAILABLE);
        }
        let started = fields
            .split_ascii_whitespace()
            .nth(19)
            .ok_or(UNAVAILABLE)?
            .parse()
            .map_err(|_| UNAVAILABLE)?;
        if started == 0 {
            return Err(UNAVAILABLE);
        }
        Ok(Process { pid, started })
    }

    pub(super) fn run(
        &self,
        socket: &Path,
        no_start: bool,
        arguments: &[&str],
        deadline: Instant,
    ) -> Result<Vec<u8>> {
        self.check_credentials()?;
        let deadline = deadline.min(Instant::now() + PROBE);
        if Instant::now() >= deadline {
            return Err(UNAVAILABLE);
        }
        let mut probe = self.probe.lock().map_err(|_| UNAVAILABLE)?;
        if probe.owner.is_some() || probe.child.is_some() {
            return Err(UNAVAILABLE);
        }
        let mut command = self.command(socket, no_start)?;
        command.args(arguments);
        self.spawn_probe(&mut probe, command, Stdio::null(), deadline)?;
        loop {
            if let Some(result) = Self::advance_probe(&mut probe, Instant::now()) {
                return result.map_err(|failure| match failure {
                    ProbeFailure::Unavailable(error) => error,
                    _ => UNAVAILABLE,
                });
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn spawn_probe(
        &self,
        probe: &mut ProbeReservation,
        mut command: Command,
        stdin: Stdio,
        deadline: Instant,
    ) -> Result<()> {
        let child = ChildState::new(
            command
                .stdin(stdin)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?,
        );
        let running = probe.child.insert(ProbeChild {
            owner: probe.owner.unwrap_or(ProbeOwner::Standalone),
            child,
            pipe: None,
            output: Vec::with_capacity(MAX_OUTPUT),
            deadline,
            failed: true,
            reap: Reap::default(),
        });
        self.launches.fetch_add(1, Ordering::Relaxed);
        let stdout = running.child.child.stdout.take().ok_or(UNAVAILABLE)?;
        if self.fail_next_probe.swap(false, Ordering::AcqRel) {
            return Err(UNAVAILABLE);
        }
        // SAFETY: fd belongs to the owned child stdout pipe.
        if unsafe { libc::fcntl(stdout.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err(UNAVAILABLE);
        }
        running.pipe = Some(stdout);
        running.failed = false;
        Ok(())
    }

    fn advance_probe(probe: &mut ProbeReservation, now: Instant) -> Option<ProbeResult<Vec<u8>>> {
        let child = probe.child.as_mut()?;
        let result = child.advance(now)?;
        if !child.failed {
            probe.child.take();
        }
        Some(result)
    }

    pub(super) fn probe_pending(&self) -> bool {
        let probe = self
            .probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        probe.owner.is_some() || probe.child.is_some()
    }

    pub(super) fn failed_probe_owner(&self) -> Option<ProbeOwner> {
        let probe = self.probe.lock().ok()?;
        probe
            .child
            .as_ref()
            .filter(|child| child.failed)
            .map(|child| child.owner)
    }

    pub(super) fn reap_probe(&self, owner: ProbeOwner) {
        let mut probe = self
            .probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(child) = probe.child.as_mut()
            && child.owner == owner
            && child.failed
            && child.reap.step(|| child.child.shutdown_step())
        {
            probe.child.take();
        }
    }

    fn command(&self, socket: &Path, no_start: bool) -> Result<Command> {
        self.check_credentials()?;
        let user = paths::user(self.uid)?;
        let mut command = Command::new(&self.tmux);
        command.arg("-u");
        if no_start {
            command.arg("-N");
        }
        command
            .arg("-S")
            .arg(socket)
            .args(["-f", "/dev/null"])
            .env_clear()
            .env("HOME", user.home)
            .env("USER", user.name)
            .env("PATH", "/usr/bin:/bin")
            .env("LC_ALL", "C.UTF-8")
            .env("TERM", "xterm-256color");
        Ok(command)
    }
}

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?
        .take((limit + 1) as u64)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(UNAVAILABLE);
    }
    Ok(data)
}

fn session_row(slot: Slot, input: &[u8]) -> Result<[&str; 6]> {
    let row = single_row::<6>(input)?;
    let [name, session, _, marker, _, windows] = row;
    if name != "shell" || marker != hex::encode(slot.marker) || windows != "1" {
        return Err(UNAVAILABLE);
    }
    native_id(session, '$')?;
    Ok(row)
}

fn pane_row<'a>(sessions: &[u8], panes: &'a [u8]) -> Result<[&'a str; 5]> {
    let row = single_row::<5>(panes)?;
    let [session, _, _, _, count] = row;
    if session != single_row::<6>(sessions)?[1] || count != "1" {
        return Err(UNAVAILABLE);
    }
    Ok(row)
}

fn single_row<const N: usize>(input: &[u8]) -> Result<[&str; N]> {
    let row = std::str::from_utf8(input)
        .map_err(|_| UNAVAILABLE)?
        .strip_suffix('\n')
        .ok_or(UNAVAILABLE)?;
    if row.chars().any(char::is_control) {
        return Err(UNAVAILABLE);
    }
    row.split('|')
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| UNAVAILABLE)
}

fn native_id(value: &str, prefix: char) -> Result<u32> {
    let number = value.strip_prefix(prefix).ok_or(UNAVAILABLE)?;
    let id: u32 = number.parse().map_err(|_| UNAVAILABLE)?;
    if number != id.to_string() {
        return Err(UNAVAILABLE);
    }
    Ok(id)
}

fn worker_tty(master: &File) -> Result<Vec<u8>> {
    let mut buffer = [0_i8; 128];
    // SAFETY: buffer is writable and master is the attachment's live PTY.
    if unsafe { libc::ptsname_r(master.as_raw_fd(), buffer.as_mut_ptr(), buffer.len()) } != 0 {
        return Err(UNAVAILABLE);
    }
    // SAFETY: successful ptsname_r wrote a NUL-terminated path to this buffer.
    let name = unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr()) };
    Ok(name.to_bytes().to_owned())
}

fn socket_refused(path: &Path) -> Result<bool> {
    // SAFETY: constants are valid socket parameters; no pointer arguments.
    let descriptor = unsafe {
        libc::socket(
            libc::AF_UNIX,
            libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
        )
    };
    if descriptor < 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: a successful socket call transfers exactly one new descriptor.
    let descriptor = unsafe { OwnedFd::from_raw_fd(descriptor) };
    // SAFETY: zero is the default for all sockaddr_un fields.
    let mut address = unsafe { std::mem::zeroed::<libc::sockaddr_un>() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let name = path.as_os_str().as_bytes();
    if name.len() >= address.sun_path.len() {
        return Err(UNAVAILABLE);
    }
    for (destination, source) in address.sun_path.iter_mut().zip(name) {
        *destination = *source as libc::c_char;
    }
    let size = std::mem::offset_of!(libc::sockaddr_un, sun_path) + name.len() + 1;
    // SAFETY: address is initialized through size bytes and the descriptor is live.
    let outcome = unsafe {
        libc::connect(
            descriptor.as_raw_fd(),
            (&raw const address).cast(),
            size as libc::socklen_t,
        )
    };
    Ok(outcome == -1 && io::Error::last_os_error().kind() == io::ErrorKind::ConnectionRefused)
}

#[cfg(test)]
mod probe_tests {
    use super::*;
    use std::os::unix::process::CommandExt;

    #[derive(Clone, Copy)]
    enum Case {
        Exact,
        Excess,
        Nonzero,
        Unfinished,
    }

    fn fixture_command(case: Case) -> Result<(Command, Stdio)> {
        let shell = fs::canonicalize("/bin/sh")?;
        let metadata = fs::symlink_metadata(&shell)?;
        if !shell.is_absolute()
            || !metadata.is_file()
            || metadata.uid() != 0
            || metadata.mode() & 0o022 != 0
        {
            return Err(UNAVAILABLE);
        }
        let (program, stdin) = match case {
            Case::Exact => ("printf '%4096s' ''", Stdio::null()),
            Case::Excess => ("printf '%4097s' ''", Stdio::null()),
            Case::Nonzero => ("exit 7", Stdio::null()),
            Case::Unfinished => ("read -r line", Stdio::piped()),
        };
        let mut command = Command::new(shell);
        command.args(["-c", program]).env_clear().current_dir("/");
        // SAFETY: close_range and last_os_error use no application state in the
        // post-fork child. CLOEXEC keeps Rust's exec error pipe available until exec.
        unsafe {
            command.pre_exec(|| {
                if libc::syscall(
                    libc::SYS_close_range,
                    3_u32,
                    u32::MAX,
                    libc::CLOSE_RANGE_CLOEXEC,
                ) == 0
                {
                    Ok(())
                } else {
                    Err(io::Error::last_os_error())
                }
            });
        }
        Ok((command, stdin))
    }

    #[test]
    #[ignore = "requires a checked Linux shell and tmux path on a nonroot fixture"]
    fn existing_owner_probe_obeys_output_and_exit_boundaries() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let tmux = std::env::var_os("MARMISH_TEST_TMUX").unwrap_or_else(|| "/usr/bin/tmux".into());
        let native = Native::new(root.path(), Path::new(&tmux), Arc::default()).unwrap();

        for case in [Case::Exact, Case::Excess, Case::Nonzero, Case::Unfinished] {
            let (command, stdin) = fixture_command(case).unwrap();
            let start = Instant::now();
            let deadline = start + PROBE;
            let mut probe = native.probe.lock().unwrap();
            native
                .spawn_probe(&mut probe, command, stdin, deadline)
                .unwrap();
            let result = loop {
                let now = if matches!(case, Case::Unfinished) {
                    assert!(Native::advance_probe(&mut probe, start).is_none());
                    deadline
                } else {
                    Instant::now()
                };
                if let Some(result) = Native::advance_probe(&mut probe, now) {
                    break result;
                }
                std::thread::sleep(Duration::from_millis(2));
            };
            match case {
                Case::Exact => {
                    assert_eq!(result.unwrap(), vec![b' '; MAX_OUTPUT]);
                    assert!(probe.child.is_none());
                }
                Case::Nonzero => {
                    assert!(result.is_err());
                    assert!(probe.child.is_none());
                }
                Case::Excess | Case::Unfinished => {
                    assert!(result.is_err());
                    let failed = probe.child.as_mut().unwrap();
                    assert!(failed.failed);
                    assert!(failed.pipe.is_none());
                    assert!(failed.output.len() <= MAX_OUTPUT);
                    if matches!(case, Case::Unfinished) {
                        assert!(!failed.child.waitable().unwrap());
                        assert!(failed.child.child.stdin.take().is_some());
                    }
                }
            }
            drop(probe);
            let until = Instant::now() + PROBE;
            while native.probe_pending() {
                assert!(Instant::now() < until);
                native.reap_probe(ProbeOwner::Standalone);
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}
