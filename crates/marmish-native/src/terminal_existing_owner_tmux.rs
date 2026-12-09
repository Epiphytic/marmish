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
use std::process::{Child, Command, Stdio};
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
    failed_probe: Mutex<Option<(ChildState, Reap)>>,
    servers: Arc<FixtureServers>,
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
            failed_probe: Mutex::new(None),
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
        let sessions = self.read_if_live(&socket, &[
            "list-sessions", "-F", "#{session_name}|#{session_id}|#{session_created}|#{@marmish-owner-marker}|#{pid}|#{session_windows}",
        ], deadline, &live)?;
        let [name, session, created, marker, server, windows] = single_row::<6>(&sessions)?;
        if name != "shell" || marker != hex::encode(slot.marker) || windows != "1" {
            return Err(UNAVAILABLE);
        }
        let session_id = native_id(session, '$')?;
        let panes = self.read_if_live(
            &socket,
            &[
                "list-panes",
                "-a",
                "-F",
                "#{session_id}|#{window_id}|#{pane_id}|#{pane_pid}|#{window_panes}",
            ],
            deadline,
            &live,
        )?;
        let [pane_session, window, pane, pane_process, pane_count] = single_row::<5>(&panes)?;
        if pane_session != session || pane_count != "1" {
            return Err(UNAVAILABLE);
        }
        let clients = self.read_if_live(
            &socket,
            &[
                "list-clients",
                "-F",
                "#{session_id}|#{client_pid}|#{client_tty}",
            ],
            deadline,
            &live,
        )?;
        match client {
            Client::None if clients.is_empty() => (),
            Client::Worker(worker) => {
                let [client_session, pid, tty] = single_row::<3>(&clients)?;
                if client_session != session
                    || pid.parse::<i32>().ok() != Some(worker.pid)
                    || worker.tty != tty.as_bytes()
                {
                    return Err(UNAVAILABLE);
                }
            }
            _ => return Err(UNAVAILABLE),
        }
        if self.nodes(&socket)? != (directory, socket_node) || !live() || Instant::now() >= deadline
        {
            return Err(UNAVAILABLE);
        }
        let witness = Witness {
            boot: self.boot,
            namespace: self.namespace,
            directory,
            socket: socket_node,
            server: self.process(server)?,
            pane: self.process(pane_process)?,
            session: session_id,
            created: created.parse().map_err(|_| UNAVAILABLE)?,
            window: native_id(window, '@')?,
            pane_id: native_id(pane, '%')?,
        };
        if slot.witness.is_some_and(|expected| expected != witness) {
            return Err(UNAVAILABLE);
        }
        Ok(witness)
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
        // Keep the single reservation locked until this child is exactly reaped
        // or placed into deferred cleanup. The owner never starts a second probe
        // over a failed child's still-occupied reservation.
        let mut reserved = self.failed_probe.lock().map_err(|_| UNAVAILABLE)?;
        if reserved.is_some() {
            return Err(UNAVAILABLE);
        }
        let child = ChildState::new(
            self.command(socket, no_start)?
                .args(arguments)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?,
        );
        let (child, reap) = reserved.insert((child, Reap::default()));
        self.launches.fetch_add(1, Ordering::Relaxed);
        if self.fail_next_probe.swap(false, Ordering::AcqRel) {
            child.child.stdout.take();
            return Err(UNAVAILABLE);
        }
        let output = child
            .child
            .stdout
            .take()
            .ok_or(UNAVAILABLE)
            .and_then(|stdout| bounded_output(stdout, deadline));
        if output.is_ok() {
            while Instant::now() < deadline {
                match child.child.try_wait() {
                    Ok(Some(status)) => {
                        reserved.take();
                        return if status.success() {
                            output
                        } else {
                            Err(UNAVAILABLE)
                        };
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(2)),
                    Err(error) => {
                        reap.on_error(&error);
                        break;
                    }
                }
            }
        }
        Err(UNAVAILABLE)
    }

    pub(super) fn probe_pending(&self) -> bool {
        self.failed_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    pub(super) fn reap_probe(&self) {
        let mut pending = self
            .failed_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((child, reap)) = pending.as_mut()
            && reap.step(|| child.shutdown_step())
        {
            pending.take();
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

fn bounded_output(mut stdout: impl Read + AsRawFd, deadline: Instant) -> Result<Vec<u8>> {
    let fd = stdout.as_raw_fd();
    // SAFETY: fd is the open, private child stdout pipe.
    if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
        return Err(UNAVAILABLE);
    }
    let mut output = Vec::new();
    let mut chunk = [0; 1024];
    while Instant::now() < deadline {
        match stdout.read(&mut chunk) {
            Ok(0) => return Ok(output),
            Ok(count) if output.len() + count <= MAX_OUTPUT => {
                output.extend_from_slice(&chunk[..count])
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let mut ready = super::super::poll_descriptor(fd, libc::POLLIN);
                super::super::poll_fds(std::slice::from_mut(&mut ready), deadline)?;
            }
            _ => return Err(UNAVAILABLE),
        }
    }
    Err(UNAVAILABLE)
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
