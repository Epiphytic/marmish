use super::*;
use crate::identity::BackendChoice;
use crate::native_setup::{SetupOptions, SetupRole};
use nostr::key::Keys;
use nostr::nips::nip19::ToBech32;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

const WAIT: Duration = Duration::from_secs(8);

struct Fixture {
    servers: Arc<FixtureServers>,
    base: tempfile::TempDir,
    daemon: PathBuf,
    tmux: PathBuf,
    accounts: [Account; 3],
}

impl Fixture {
    async fn new() -> Self {
        let daemon = PathBuf::from(
            std::env::var_os("MARMISH_TEST_DAEMON").expect("checked executable required"),
        );
        paths::daemon(&daemon).unwrap();
        let tmux = PathBuf::from(
            std::env::var_os("MARMISH_TEST_TMUX").unwrap_or_else(|| "/usr/bin/tmux".into()),
        );
        let base = tempfile::Builder::new()
            .prefix("mto-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap();
        let keys = [Keys::generate(), Keys::generate(), Keys::generate()];
        let accounts = keys.each_ref().map(|key| key.public_key().to_bytes());
        crate::native_setup::run(SetupOptions {
            state_dir: base.path().into(),
            identity: "t".into(),
            backend: BackendChoice::File,
            helper: PathBuf::new(),
            interactive: false,
            role: Some(SetupRole::Server),
            relays: Some(vec!["wss://127.0.0.1:9/".into()]),
            tor: Some("off".into()),
            grants: keys
                .iter()
                .map(|key| key.public_key().to_bech32().unwrap())
                .collect(),
            revoke: vec![],
            trust: vec![],
            untrust: vec![],
            update: false,
            no_grants: false,
            debug: false,
        })
        .await
        .unwrap();
        let fixture = Self {
            base,
            daemon,
            tmux,
            accounts,
            servers: Arc::new(FixtureServers::default()),
        };
        fixture.grant(&accounts[..2]);
        fixture
    }

    fn grant(&self, accounts: &[Account]) {
        let lease = ProfileLease::acquire(self.base.path(), "t").unwrap();
        let path = lease.root().join("config.json");
        let mut config: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        config["terminal"] =
            serde_json::json!({"clients": accounts.iter().map(hex::encode).collect::<Vec<_>>()});
        fs::write(path, serde_json::to_vec(&config).unwrap()).unwrap();
    }

    fn identity(&self) -> (ProfileLease, IdentityMaterial) {
        let mut profile = ProfileLease::acquire(self.base.path(), "t").unwrap();
        let material = profile
            .prepare(BackendChoice::File, Path::new(""), Instant::now() + WAIT)
            .unwrap();
        (profile, material)
    }

    fn owner(&self) -> Owner {
        let (lease, material) = self.identity();
        Owner::new(
            lease,
            &material,
            &self.daemon,
            &self.tmux,
            self.servers.clone(),
        )
        .unwrap()
    }
}

#[test]
fn core_tests_existing_owner_registry() {
    let root = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let uid = paths::checked_uid().unwrap();
    let key = [12; 32];
    let profile = "00112233445566778899aabbccddeeff";
    let mut registry = Registry::open_at(root.path(), profile, [13; 32], &key, uid).unwrap();
    let mut slots = Vec::new();
    for index in 0..16_u8 {
        slots.push(
            registry
                .prepare(
                    [index; 16],
                    [index / 4; 32],
                    [index + 1; 16],
                    index % 4 == 0,
                )
                .unwrap(),
        );
    }
    assert!(matches!(
        registry.prepare([17; 16], [10; 32], [19; 16], false),
        Err(Error::Invalid("terminal_owner_capacity"))
    ));
    assert!(registry.ready([0; 32], None).unwrap().is_none());
    let proof = store::Witness {
        boot: [5; 16],
        namespace: (1, 2),
        directory: (1, 3),
        socket: (1, 4),
        server: store::Process {
            pid: 12,
            started: 5,
        },
        pane: store::Process {
            pid: 13,
            started: 6,
        },
        session: 7,
        created: 1024,
        window: 8,
        pane_id: 9,
    };
    assert!(
        registry
            .transition(slots[0], State::Ready, Some(proof))
            .is_err()
    );
    let provisioned = registry
        .transition(slots[0], State::Provisioned, Some(proof))
        .unwrap();
    let uncertain = registry
        .transition(slots[1], State::Quarantined, None)
        .unwrap();
    drop(registry);
    assert!(Registry::open_at(root.path(), profile, [13; 32], &[29; 32], uid).is_err());
    assert!(Registry::open_at(root.path(), profile, [14; 32], &key, uid).is_err());
    assert!(matches!(
        Registry::open_at(root.path(), profile, [13; 32], &key, uid + 1),
        Err(Error::Storage("terminal_owner_binding"))
    ));
    let registry = Registry::open_at(root.path(), profile, [13; 32], &key, uid).unwrap();
    assert_eq!(registry.slots().unwrap()[0], provisioned);
    assert_eq!(registry.slots().unwrap()[1], uncertain);
    let ready = registry
        .transition(provisioned, State::Ready, Some(proof))
        .unwrap();
    assert_eq!(registry.ready([0; 32], None).unwrap(), Some(ready));
    assert_eq!(registry.ready([1; 32], Some(ready.id)).unwrap(), None);
    assert_eq!(registry.ready([1; 32], Some([99; 16])).unwrap(), None);
    assert!(registry.retire(ready).is_err());
    let retiring = registry
        .transition(ready, State::Retiring, Some(proof))
        .unwrap();
    drop(registry);
    let registry = Registry::open_at(root.path(), profile, [13; 32], &key, uid).unwrap();
    assert_eq!(registry.slots().unwrap()[0], retiring);
    registry.retire(retiring).unwrap();
    registry.set_fixture_version(3).unwrap();
    drop(registry);
    assert!(matches!(
        Registry::open_at(root.path(), profile, [13; 32], &key, uid),
        Err(Error::Storage("terminal_owner_format"))
    ));
    let bytes = fs::read(root.path().join("terminal.sqlite3")).unwrap();
    assert!(!bytes.starts_with(b"SQLite format 3"));
    assert!(
        !bytes
            .windows(profile.len())
            .any(|window| window == profile.as_bytes())
    );
}

fn start(adapter: &mut Adapter, selection: Selection) -> Result<Claim> {
    let result = adapter.start(selection, (24, 80), Instant::now() + WAIT)?;
    adapter.joined(result)
}

fn apply(adapter: &Adapter, claim: Claim, effect: Effect) -> Result<Applied> {
    adapter
        .effect(claim, effect)?
        .recv_timeout(WAIT)
        .map_err(|_| UNAVAILABLE)?
}

fn marker(adapter: &Adapter, claim: Claim, expected: &[u8]) {
    let mut seen = Vec::new();
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        match apply(adapter, claim, Effect::Read).unwrap() {
            Applied::Read(bytes) => seen.extend_from_slice(&bytes),
            Applied::WouldBlock => thread::sleep(Duration::from_millis(2)),
            Applied::Complete => panic!("unexpected read result"),
        }
        if seen
            .windows(expected.len())
            .any(|window| window == expected)
        {
            return;
        }
        assert!(seen.len() < 65_536);
    }
    panic!(
        "terminal marker absent: {} ({} output bytes)",
        String::from_utf8_lossy(expected),
        seen.len()
    );
}

fn round_trip(adapter: &Adapter, claim: Claim, command: &[u8], expected: &[u8]) -> Duration {
    let begin = Instant::now();
    assert!(matches!(
        apply(adapter, claim, Effect::Write(command.to_vec())),
        Ok(Applied::Complete)
    ));
    marker(adapter, claim, expected);
    begin.elapsed()
}

struct ResumeReap(Arc<Scope>);

impl Drop for ResumeReap {
    fn drop(&mut self) {
        self.0.pause_reap.store(false, Ordering::Release);
    }
}

enum InstallInterruption {
    SourceRetired,
    OwnerStopped,
    ReplyDropped,
}

async fn interrupted_install(interruption: InstallInterruption) {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    let owner = fixture.owner();
    let mut first = owner.adapter(account).unwrap();
    let mut rival = owner.adapter(account).unwrap();
    let slot = owner.provision(&first, true).unwrap();
    let (reached, arrival) = sync_channel(1);
    let (resume, proceed) = sync_channel(0);
    *owner.scope.install_gate.lock().unwrap() = Some(BoundaryGate { reached, proceed });
    let pause = ResumeReap(owner.scope.clone());
    owner.scope.pause_reap.store(true, Ordering::Release);
    let result = first
        .start(Selection::Existing(slot), (24, 80), Instant::now() + WAIT)
        .unwrap();
    // The I/O actor owns the candidate after a real worker handshake and native
    // client witness. No acknowledgement can occur before the gate is released.
    arrival.recv_timeout(WAIT).unwrap();
    assert_eq!(owner.scope.worker_launches.load(Ordering::Acquire), 1);
    assert!(matches!(
        result.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    let stopping = matches!(interruption, InstallInterruption::OwnerStopped);
    let reply = match interruption {
        InstallInterruption::SourceRetired => {
            drop(first);
            Some(result)
        }
        InstallInterruption::OwnerStopped => {
            owner.scope.request_stop();
            Some(result)
        }
        InstallInterruption::ReplyDropped => {
            // Leave the source live so cleanup depends on failed acknowledgement.
            drop(result);
            None
        }
    };
    drop(resume);
    if let Some(reply) = reply {
        assert!(matches!(
            reply.recv_timeout(WAIT),
            Ok(Err(Error::Invalid("terminal_owner_stale")))
        ));
    }
    assert_eq!(owner.scope.completed_detaches.load(Ordering::Acquire), 0);
    if stopping {
        assert!(!owner.stop(Duration::from_millis(100)));
        assert!(matches!(
            ProfileLease::acquire(fixture.base.path(), "t"),
            Err(Error::Identity("profile_in_use"))
        ));
        drop(pause);
        assert!(owner.stop(STOP_OBSERVATION));
        let successor = fixture.owner();
        let mut adapter = successor.adapter(account).unwrap();
        start(&mut adapter, Selection::Existing(slot)).unwrap();
        assert!(successor.stop(STOP_OBSERVATION));
    } else {
        assert!(matches!(
            start(&mut rival, Selection::Existing(slot)),
            Err(Error::Invalid("terminal_owner_busy"))
        ));
        drop(pause);
        let until = Instant::now() + WAIT;
        while owner.scope.completed_detaches.load(Ordering::Acquire) == 0 {
            assert!(Instant::now() < until, "retired worker was not reaped");
            thread::sleep(TICK);
        }
        let claim = start(&mut rival, Selection::Existing(slot)).unwrap();
        assert_eq!(claim.serial, 2);
        assert!(owner.stop(STOP_OBSERVATION));
    }
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_install_rejects_retired_source() {
    interrupted_install(InstallInterruption::SourceRetired).await;
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_install_rejects_stopping_owner() {
    interrupted_install(InstallInterruption::OwnerStopped).await;
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_install_reaps_after_reply_drop() {
    interrupted_install(InstallInterruption::ReplyDropped).await;
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_real_tmux_restart_and_latency() {
    let fixture = Fixture::new().await;
    let [account, peer, denied] = fixture.accounts;
    let owner = fixture.owner();
    let mut first = owner.adapter(account).unwrap();
    let mut rival = owner.adapter(account).unwrap();
    let mut foreign = owner.adapter(peer).unwrap();
    assert!(matches!(
        owner.adapter(denied),
        Err(Error::Invalid("terminal_owner_denied"))
    ));
    let native_launches = || owner.native_launches.load(Ordering::Relaxed);
    let worker_launches = || owner.scope.worker_launches.load(Ordering::Relaxed);
    assert_eq!((native_launches(), worker_launches()), (0, 0));
    for unsupported in [Selection::New, Selection::Observe, Selection::Takeover] {
        assert!(matches!(
            start(&mut first, unsupported),
            Err(Error::Invalid("terminal_owner_unsupported"))
        ));
    }
    assert!(matches!(
        start(&mut first, Selection::Default),
        Err(Error::Invalid("terminal_owner_missing"))
    ));
    assert_eq!((native_launches(), worker_launches()), (0, 0));
    let slot = owner.provision(&first, true).unwrap();
    let provision_spawns = native_launches();
    for select in [Selection::Existing(slot), Selection::Existing([0; 16])] {
        assert!(matches!(
            start(&mut foreign, select),
            Err(Error::Invalid("terminal_owner_missing"))
        ));
    }
    assert_eq!(
        (native_launches(), worker_launches()),
        (provision_spawns, 0)
    );
    let begin = Instant::now();
    let result = first
        .start(Selection::Default, (24, 80), Instant::now() + WAIT)
        .unwrap();
    let contender = rival
        .start(Selection::Existing(slot), (49, 105), Instant::now() + WAIT)
        .unwrap();
    let claim = first.joined(result).unwrap();
    assert!(matches!(
        rival.joined(contender),
        Err(Error::Invalid("terminal_owner_busy"))
    ));
    assert_eq!(
        (native_launches(), worker_launches()),
        (provision_spawns + 6, 1)
    );
    let attach = begin.elapsed();
    let render = round_trip(
        &first,
        claim,
        b"OWNER_STATE=verified; printf 'MTO_%s\\n' ready\r",
        b"MTO_ready",
    );
    assert!(matches!(
        start(&mut rival, Selection::Default),
        Err(Error::Invalid("terminal_owner_busy"))
    ));
    assert!(matches!(
        apply(&rival, claim, Effect::Resize(100, 100)),
        Err(Error::Invalid("terminal_owner_stale"))
    ));
    assert!(matches!(
        apply(&first, claim, Effect::Resize(29, 91)),
        Ok(Applied::Complete)
    ));
    round_trip(
        &first,
        claim,
        b"printf 'MTO_DIM_%s\\n' \"$(stty size)\"\r",
        b"MTO_DIM_29 91",
    );
    let mut echo = Vec::new();
    for index in 0..30 {
        let input = format!("printf 'MTO_SAMPLE_%s\\n' {index:02}\r");
        let expected = format!("MTO_SAMPLE_{index:02}");
        echo.push(round_trip(
            &first,
            claim,
            input.as_bytes(),
            expected.as_bytes(),
        ));
    }
    let before_detach = owner.scope.completed_detaches.load(Ordering::Acquire);
    owner.scope.pause_partial_at.store(1, Ordering::Release);
    let partial = first
        .effect(
            claim,
            Effect::Write(b" printf 'MTO_STALE_%s\\n' leak\r".to_vec()),
        )
        .unwrap();
    let until = Instant::now() + WAIT;
    while owner.scope.partial_bytes.load(Ordering::Acquire) != 1 {
        assert!(
            Instant::now() < until,
            "physical PTY write did not reach its first byte"
        );
        thread::sleep(TICK);
    }
    let queued_resize = first.effect(claim, Effect::Resize(33, 97)).unwrap();
    let begin = Instant::now();
    drop(first);
    assert!(matches!(
        partial.recv_timeout(WAIT),
        Ok(Err(Error::Invalid("terminal_owner_stale")))
    ));
    assert!(matches!(
        queued_resize.recv_timeout(WAIT),
        Ok(Err(Error::Invalid("terminal_owner_stale")))
    ));
    while owner.scope.completed_detaches.load(Ordering::Acquire) == before_detach {
        assert!(begin.elapsed() < WAIT, "detach was not verified");
        thread::sleep(TICK);
    }
    assert_eq!(owner.scope.partial_bytes.load(Ordering::Acquire), 1);
    let detach = begin.elapsed();
    owner.scope.pause_partial_at.store(0, Ordering::Release);
    let begin = Instant::now();
    let successor = start(&mut rival, Selection::Existing(slot)).unwrap();
    let reattach = begin.elapsed();
    assert!(successor.serial > claim.serial);
    let mut first_again = owner.adapter(account).unwrap();
    assert!(matches!(
        start(&mut first_again, Selection::Default),
        Err(Error::Invalid("terminal_owner_busy"))
    ));
    assert!(matches!(
        apply(&rival, claim, Effect::Write(b"STALE".to_vec())),
        Err(Error::Invalid("terminal_owner_stale"))
    ));
    round_trip(
        &rival,
        successor,
        b"printf 'MTO_RESUME_%s\\n' \"$OWNER_STATE\"\r",
        b"MTO_RESUME_verified",
    );
    let begin = Instant::now();
    let scope = owner.scope.clone();
    let pause = ResumeReap(scope.clone());
    scope.pause_reap.store(true, Ordering::Release);
    assert!(!owner.stop(Duration::from_millis(100)));
    drop(owner);
    assert!(matches!(
        ProfileLease::acquire(fixture.base.path(), "t"),
        Err(Error::Identity("profile_in_use"))
    ));
    drop(pause);
    while ProfileLease::acquire(fixture.base.path(), "t").is_err() {
        assert!(
            begin.elapsed() < WAIT,
            "profile cleanup did not release its lease"
        );
        thread::sleep(TICK);
    }
    let pending_stop = begin.elapsed();
    let owner = fixture.owner();
    let mut last = owner.adapter(account).unwrap();
    let next = start(&mut last, Selection::Default).unwrap();
    assert_ne!(next.owner, successor.owner);
    assert!(matches!(
        apply(&last, successor, Effect::Resize(15, 37)),
        Err(Error::Invalid("terminal_owner_stale"))
    ));
    round_trip(
        &last,
        next,
        b"printf 'MTO_RESTART_%s\\n' \"$OWNER_STATE\"\r",
        b"MTO_RESTART_verified",
    );
    assert!(owner.stop(STOP_OBSERVATION));
    drop(owner);
    fixture.grant(&[peer]);
    let owner = fixture.owner();
    assert!(matches!(
        owner.adapter(account),
        Err(Error::Invalid("terminal_owner_denied"))
    ));
    assert!(owner.stop(STOP_OBSERVATION));
    drop(owner);
    fixture.grant(&[account, peer]);
    let owner = fixture.owner();
    let mut last = owner.adapter(account).unwrap();
    assert!(matches!(
        start(&mut last, Selection::Existing(slot)),
        Err(Error::Invalid("terminal_owner_missing"))
    ));
    assert!(owner.stop(STOP_OBSERVATION));
    drop(owner);
    let (lease, material) = fixture.identity();
    let registry = Registry::open(&lease, &material, paths::checked_uid().unwrap()).unwrap();
    assert!(
        registry.slots().unwrap().is_empty(),
        "fixture slot remains charged"
    );
    echo.sort_unstable();
    println!(
        "native owner N=30 first_attach={attach:?} first_prompt_echo={render:?} detach={detach:?} delayed_stop={pending_stop:?} warm_reattach={reattach:?} echo_p50={:?} echo_p95={:?}",
        echo[14], echo[28]
    );
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_native_recovery_preserves_only_witnessed_panes() {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    let uid = paths::checked_uid().unwrap();
    let (lease, material) = fixture.identity();
    let mut registry = Registry::open(&lease, &material, uid).unwrap();
    let native = Native::new(lease.root(), &fixture.tmux, fixture.servers.clone()).unwrap();
    let intent = registry
        .prepare(random().unwrap(), account, random().unwrap(), false)
        .unwrap();
    let uncommitted = registry
        .prepare(random().unwrap(), account, random().unwrap(), false)
        .unwrap();
    let uncommitted_native = native
        .provision_fixture(uncommitted, Instant::now() + WAIT)
        .unwrap();
    let provisioned = registry
        .prepare(random().unwrap(), account, random().unwrap(), false)
        .unwrap();
    let proof = native
        .provision_fixture(provisioned, Instant::now() + WAIT)
        .unwrap();
    registry
        .transition(provisioned, State::Provisioned, Some(proof))
        .unwrap();
    drop(registry);
    drop(lease);
    let owner = fixture.owner();
    let mut adapter = owner.adapter(account).unwrap();
    assert!(matches!(
        start(&mut adapter, Selection::Existing(intent.id)),
        Err(Error::Invalid("terminal_owner_missing"))
    ));
    assert!(matches!(
        start(&mut adapter, Selection::Existing(uncommitted.id)),
        Err(Error::Invalid("terminal_owner_missing"))
    ));
    assert_eq!(owner.scope.worker_launches.load(Ordering::Relaxed), 0);
    let writer = start(&mut adapter, Selection::Existing(provisioned.id)).unwrap();
    round_trip(
        &adapter,
        writer,
        b"printf 'MTO_WITNESS_%s\\n' kept\r",
        b"MTO_WITNESS_kept",
    );
    assert!(owner.stop(STOP_OBSERVATION));
    drop(owner);
    let (lease, material) = fixture.identity();
    let registry = Registry::open(&lease, &material, uid).unwrap();
    let slots: HashMap<_, _> = registry
        .slots()
        .unwrap()
        .into_iter()
        .map(|slot| (slot.id, slot))
        .collect();
    assert_eq!(slots.get(&intent.id).unwrap().state, State::Quarantined);
    assert_eq!(
        slots.get(&uncommitted.id).unwrap().state,
        State::Quarantined
    );
    assert_eq!(slots.get(&provisioned.id).unwrap().state, State::Ready);
    // The uncommitted pane remained alive untouched. Only the fixture has the
    // out-of-band witness necessary to identify it after the simulated crash.
    let expected = Slot {
        witness: Some(uncommitted_native),
        ..uncommitted
    };
    assert_eq!(
        native
            .inventory(expected, Client::None, Instant::now() + WAIT, || true)
            .unwrap(),
        uncommitted_native
    );
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_native_refuses_changed_inventory() {
    use std::os::unix::net::UnixListener;
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    let uid = paths::checked_uid().unwrap();
    let (lease, material) = fixture.identity();
    let native = Native::new(lease.root(), &fixture.tmux, fixture.servers.clone()).unwrap();
    drop(lease);
    let owner = fixture.owner();
    let adapter = owner.adapter(account).unwrap();
    let changed = owner.provision(&adapter, true).unwrap();
    let stale = owner.provision(&adapter, false).unwrap();
    // Open the registry only after the owner relinquishes the profile.
    assert!(owner.stop(STOP_OBSERVATION));
    drop(owner);
    let (lease, _) = fixture.identity();
    let registry = Registry::open(&lease, &material, uid).unwrap();
    let stale = registry.ready(account, Some(stale)).unwrap().unwrap();
    let changed = registry.ready(account, Some(changed)).unwrap().unwrap();
    drop(registry);
    drop(lease);
    let owner = fixture.owner();
    let mut adapter = owner.adapter(account).unwrap();
    let stale_path = native.socket(stale).unwrap();
    let changed_path = native.socket(changed).unwrap();
    native.kill_verified(stale, Instant::now() + WAIT).unwrap();
    let until = Instant::now() + WAIT;
    while fixture.servers.reap(stale.id).is_err() {
        assert!(
            Instant::now() < until,
            "owned tmux server remained after its last session"
        );
        thread::sleep(TICK);
    }
    if !stale_path.exists() {
        drop(UnixListener::bind(stale_path).unwrap());
    }
    let before = owner.native_launches.load(Ordering::Relaxed);
    assert!(matches!(
        start(&mut adapter, Selection::Existing(stale.id)),
        Err(Error::Invalid("terminal_owner_unavailable"))
    ));
    assert_eq!(owner.native_launches.load(Ordering::Relaxed), before + 1);
    assert_eq!(owner.scope.worker_launches.load(Ordering::Relaxed), 0);

    let writer = start(&mut adapter, Selection::Default).unwrap();
    let target = format!("${}", changed.witness.unwrap().session);
    native
        .run(
            &changed_path,
            true,
            &[
                "set-option",
                "-t",
                &target,
                "@marmish-owner-marker",
                "operator-altered",
            ],
            Instant::now() + WAIT,
        )
        .unwrap();
    let until = Instant::now() + WAIT;
    while adapter.source.live() {
        assert!(Instant::now() < until, "changed marker was not fenced");
        thread::sleep(TICK);
    }
    assert!(matches!(
        apply(&adapter, writer, Effect::Resize(31, 79)),
        Err(Error::Invalid("terminal_owner_stale"))
    ));
    assert!(owner.stop(STOP_OBSERVATION));
    drop(owner);
    let (lease, _) = fixture.identity();
    let registry = Registry::open(&lease, &material, uid).unwrap();
    assert!(
        registry
            .slots()
            .unwrap()
            .iter()
            .all(|slot| slot.state == State::Quarantined)
    );
    assert_eq!(
        native
            .run(
                &changed_path,
                true,
                &["list-sessions", "-F", "#{@marmish-owner-marker}"],
                Instant::now() + WAIT,
            )
            .unwrap(),
        b"operator-altered\n"
    );
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_native_cancellation_retains_spawned_worker() {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    let owner = fixture.owner();
    let mut first = owner.adapter(account).unwrap();
    let mut second = owner.adapter(account).unwrap();
    assert!(matches!(
        owner.adapter(account),
        Err(Error::Invalid("terminal_owner_capacity"))
    ));
    let slot = owner.provision(&first, true).unwrap();
    let expired = first
        .start(Selection::Default, (24, 80), Instant::now() - TICK)
        .unwrap();
    assert!(matches!(
        first.joined(expired),
        Err(Error::Invalid("terminal_owner_stale"))
    ));
    let (reached, entered) = sync_channel(1);
    let (release, proceed) = sync_channel(1);
    *owner.scope.launch_start_gate.lock().unwrap() =
        Some((slot, BoundaryGate { reached, proceed }));
    let result = first
        .start(Selection::Default, (24, 80), Instant::now() + WAIT)
        .unwrap();
    entered.recv_timeout(WAIT).unwrap();
    let pause = ResumeReap(owner.scope.clone());
    owner.scope.pause_reap.store(true, Ordering::Release);
    assert!(matches!(
        start(&mut second, Selection::Existing(slot)),
        Err(Error::Invalid("terminal_owner_busy"))
    ));
    drop(first);
    assert!(matches!(
        result.recv_timeout(WAIT),
        Ok(Err(Error::Invalid("terminal_owner_stale")))
    ));
    drop(release);
    assert!(matches!(
        start(&mut second, Selection::Existing(slot)),
        Err(Error::Invalid("terminal_owner_busy"))
    ));
    assert_eq!(owner.scope.completed_detaches.load(Ordering::Acquire), 0);
    drop(pause);
    let until = Instant::now() + WAIT;
    while owner.scope.completed_detaches.load(Ordering::Acquire) == 0 {
        assert!(
            Instant::now() < until,
            "cancelled worker was not exactly reaped"
        );
        thread::sleep(TICK);
    }
    let claim = start(&mut second, Selection::Existing(slot)).unwrap();
    round_trip(
        &second,
        claim,
        b"printf 'MTO_LAUNCH_%s\\n' replacement\r",
        b"MTO_LAUNCH_replacement",
    );
    assert!(owner.stop(STOP_OBSERVATION));
}

#[test]
fn cleanup_reap_errors_never_release_unproven_custody() {
    let mut reap = Reap::default();
    assert!(!reap.step(|| Err(io::Error::from_raw_os_error(libc::EIO))));
    assert!(reap.retry_at.unwrap() > Instant::now());
    // Model the expiry without relying on the host scheduler.
    reap.retry_at = Some(Instant::now());
    assert!(!reap.step(|| Ok(Shutdown::Pending)));
    assert!(!reap.step(|| Err(io::Error::from_raw_os_error(libc::ECHILD))));
    reap.retry_at = Some(Instant::now());
    assert!(!reap.step(|| panic!("ownership loss must suppress all future attempts")));
    assert!(Reap::default().step(|| Ok(Shutdown::Reaped)));
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_rejected_install_keeps_custody_without_stalling_other_slot() {
    let fixture = Fixture::new().await;
    let owner = fixture.owner();
    let mut verified = owner.adapter(fixture.accounts[0]).unwrap();
    let active = owner.provision(&verified, true).unwrap();
    let claim = start(&mut verified, Selection::Existing(active)).unwrap();

    let mut rejected = owner.adapter(fixture.accounts[1]).unwrap();
    let slot = owner.provision(&rejected, true).unwrap();
    let scope = owner.scope.clone();
    let _resume = ResumeReap(scope.clone());
    scope.pause_reap.store(true, Ordering::Release);
    scope.fail_install.store(true, Ordering::Release);
    let result = rejected
        .start(Selection::Existing(slot), (24, 80), Instant::now() + WAIT)
        .unwrap();
    assert!(matches!(
        result.recv_timeout(WAIT),
        Ok(Err(Error::Invalid("terminal_owner_capacity")))
    ));
    assert_eq!(scope.worker_launches.load(Ordering::Acquire), 2);
    let mut rival = owner.adapter(fixture.accounts[1]).unwrap();
    assert!(matches!(
        start(&mut rival, Selection::Existing(slot)),
        Err(Error::Invalid("terminal_owner_busy"))
    ));
    assert_eq!(scope.worker_launches.load(Ordering::Acquire), 2);
    round_trip(
        &verified,
        claim,
        b"printf 'MTO_LEDGER_%s\n' ready\r",
        b"MTO_LEDGER_ready",
    );
    assert!(!owner.stop(Duration::from_millis(100)));
    assert!(matches!(
        ProfileLease::acquire(fixture.base.path(), "t"),
        Err(Error::Identity("profile_in_use"))
    ));
    scope.pause_reap.store(false, Ordering::Release);
    assert!(owner.stop(STOP_OBSERVATION));
    let successor = fixture.owner();
    let mut adapter = successor.adapter(fixture.accounts[1]).unwrap();
    start(&mut adapter, Selection::Existing(slot)).unwrap();
    assert!(successor.stop(STOP_OBSERVATION));
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_failed_initialization_reaps_probe_and_closes_before_reply() {
    let fixture = Fixture::new().await;
    let owner = fixture.owner();
    let adapter = owner.adapter(fixture.accounts[0]).unwrap();
    owner.provision(&adapter, true).unwrap();
    assert!(owner.stop(STOP_OBSERVATION));

    for panic_on_failure in [false, true] {
        let (lease, material) = fixture.identity();
        let (at_close, closing) = sync_channel(1);
        let (answer, answered) = sync_channel(1);
        thread::scope(|threads| {
            let (release_close, finish_close) = sync_channel(1);
            threads.spawn(|| {
                let result = Owner::new_with_initialization(
                    lease,
                    &material,
                    &fixture.daemon,
                    &fixture.tmux,
                    fixture.servers.clone(),
                    WAIT,
                    move |control| {
                        let slot = control.registry.slots()?.pop().ok_or(UNAVAILABLE)?;
                        let socket = control.checked.socket(slot)?;
                        control
                            .checked
                            .fail_next_probe
                            .store(true, Ordering::Release);
                        assert!(
                            control
                                .checked
                                .run(&socket, true, &["list-sessions"], Instant::now() + WAIT)
                                .is_err()
                        );
                        assert!(control.checked.probe_pending());
                        assert!(
                            control
                                .checked
                                .run(&socket, true, &["list-sessions"], Instant::now() + WAIT)
                                .is_err()
                        );
                        assert_eq!(control.checked.launches.load(Ordering::Acquire), 1);
                        *control.scope.close_gate.lock().unwrap() = Some(BoundaryGate {
                            reached: at_close,
                            proceed: finish_close,
                        });
                        if panic_on_failure {
                            panic!("test-only initialization interruption");
                        }
                        Err(DENIED)
                    },
                );
                let held_after_reply = ProfileLease::acquire(fixture.base.path(), "t").is_ok();
                let expected_reply = match result {
                    Err(Error::Invalid("terminal_owner_unavailable")) => panic_on_failure,
                    Err(Error::Invalid("terminal_owner_denied")) => !panic_on_failure,
                    _ => false,
                };
                answer.send((expected_reply, held_after_reply)).unwrap();
            });
            closing.recv_timeout(WAIT).unwrap();
            assert!(matches!(
                ProfileLease::acquire(fixture.base.path(), "t"),
                Err(Error::Identity("profile_in_use"))
            ));
            assert!(matches!(
                answered.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            ));
            release_close.send(()).unwrap();
            assert_eq!(answered.recv_timeout(WAIT).unwrap(), (true, true));
        });
    }
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_constructor_pending_keeps_lease_until_real_close() {
    let fixture = Fixture::new().await;
    let (lease, material) = fixture.identity();
    let (at_close, closing) = sync_channel(1);
    let (release_close, finish_close) = sync_channel(1);
    let result = Owner::new_with_initialization(
        lease,
        &material,
        &fixture.daemon,
        &fixture.tmux,
        fixture.servers.clone(),
        Duration::from_millis(100),
        move |control| {
            *control.scope.close_gate.lock().unwrap() = Some(BoundaryGate {
                reached: at_close,
                proceed: finish_close,
            });
            Err(DENIED)
        },
    );
    assert!(matches!(
        result,
        Err(Error::Invalid("terminal_owner_pending"))
    ));
    closing.recv_timeout(WAIT).unwrap();
    assert!(matches!(
        ProfileLease::acquire(fixture.base.path(), "t"),
        Err(Error::Identity("profile_in_use"))
    ));
    release_close.send(()).unwrap();
    let deadline = Instant::now() + WAIT;
    loop {
        match ProfileLease::acquire(fixture.base.path(), "t") {
            Ok(_) => break,
            Err(Error::Identity("profile_in_use")) if Instant::now() < deadline => {
                thread::sleep(TICK);
            }
            _ => panic!("profile remained locked after bounded deferred close"),
        }
    }
}

struct DeparturePause {
    reached: Receiver<DepartureReached>,
    release: SyncSender<()>,
}

impl DeparturePause {
    fn install(owner: &Owner, slot: SlotId, boundary: DepartureBoundary) -> Self {
        let (reached, notice) = sync_channel(1);
        let (release, proceed) = sync_channel(1);
        *owner.scope.departure_gate.lock().unwrap() = Some(DepartureGate {
            slot,
            round: 1,
            boundary,
            reached: Some(reached),
            proceed,
        });
        Self {
            reached: notice,
            release,
        }
    }

    fn reached(&self) -> (Instant, DepartureReached) {
        let reached = self.reached.recv_timeout(WAIT).unwrap();
        let now = Instant::now();
        assert!(reached.deadline.saturating_duration_since(now) >= Duration::from_secs(6));
        (reached.observed, reached)
    }

    fn release(self, reached: Instant) {
        assert!(reached.elapsed() < Duration::from_secs(3));
        let _ = self.release.try_send(());
    }
}

fn watch_departure(scope: &Scope, slot: SlotId) -> Receiver<DepartureSettlement> {
    let (observe, observed) = sync_channel(1);
    assert!(
        scope
            .departure_observer
            .lock()
            .unwrap()
            .replace((slot, observe))
            .is_none()
    );
    observed
}

fn inject_lingering(scope: &Scope, slot: SlotId, rounds: u8) {
    assert!(
        scope
            .lingering_fixture
            .lock()
            .unwrap()
            .replace(LingeringFixture {
                slot,
                rounds,
                retry_scheduled: false
            })
            .is_none()
    );
}

fn wait_for_retry(scope: &Scope) {
    let until = Instant::now() + WAIT;
    while !scope
        .lingering_fixture
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .retry_scheduled
    {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(1));
    }
}

struct ResumeProbeReap(Arc<Scope>);

impl ResumeProbeReap {
    fn pause(scope: &Arc<Scope>) -> Self {
        scope.pause_probe_reap.store(true, Ordering::Release);
        Self(scope.clone())
    }
}

impl Drop for ResumeProbeReap {
    fn drop(&mut self) {
        self.0.pause_probe_reap.store(false, Ordering::Release);
    }
}

fn wait_for_detach(owner: &Owner) {
    let until = Instant::now() + Duration::from_secs(3);
    while owner.scope.completed_detaches.load(Ordering::Acquire) == 0 {
        assert!(Instant::now() < until);
        thread::sleep(TICK);
    }
    assert_eq!(owner.scope.completed_detaches.load(Ordering::Acquire), 1);
}

fn assert_quarantined(fixture: &Fixture, id: SlotId, rows: usize) {
    let (lease, material) = fixture.identity();
    let registry = Registry::open(&lease, &material, paths::checked_uid().unwrap()).unwrap();
    let slots = registry.slots().unwrap();
    assert_eq!(slots.len(), rows);
    assert!(
        slots
            .iter()
            .any(|slot| slot.id == id && slot.state == State::Quarantined)
    );
}

fn scripted_departure_tick(control: &mut Control, now: Instant) {
    assert!(
        Instant::now() < now,
        "script must be ahead of fresh monotonic time"
    );
    control.advance_departures(now);
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_rejects_a_changed_monitor_snapshot() {
    let fixture = Fixture::new().await;
    let (lease, material) = fixture.identity();
    let account = fixture.accounts[0];
    let owner = Owner::new_with_initialization(
        lease,
        &material,
        &fixture.daemon,
        &fixture.tmux,
        fixture.servers.clone(),
        WAIT,
        move |control| {
            let source = Arc::new(Source {
                id: random()?,
                principal: control.scope.principal(account)?,
                fence: Mutex::new(true),
                next_issued: AtomicU64::new(0),
            });
            control.register(source.clone())?;
            let slot = control.provision(&source, true)?;
            let (reply, _) = sync_channel(1);
            let mut candidate = control.admit(&Start {
                source,
                id: 1,
                selection: Selection::Existing(slot),
                size: (24, 80),
                deadline: Instant::now() + WAIT,
                reply,
            })?;
            let until = Instant::now() + WAIT;
            loop {
                match control.step_launch(&mut candidate, Instant::now()) {
                    Some(outcome) => {
                        assert_eq!(outcome, LaunchOutcome::Attached);
                        break;
                    }
                    None => {
                        assert!(Instant::now() < until);
                        thread::sleep(TICK);
                    }
                }
            }
            let (worker, _) = control.accept_launch(candidate);
            let monitor = control.monitors.get_mut(&slot).unwrap();
            assert_eq!(monitor.slot, worker.slot);
            // Keep the slot, account and marker identical while altering the
            // stored topology witness in the private monitor.
            monitor.slot.witness.as_mut().unwrap().pane_id ^= 1;
            let observation = watch_departure(&control.scope, slot);
            control.retiring.push(RetiringAttachment::new(
                worker.attachment,
                Departure {
                    slot: worker.slot,
                    quarantine: false,
                },
            ));
            let (_, departures) = sync_channel(1);
            let before = control.checked.launches.load(Ordering::Acquire);
            let until = Instant::now() + WAIT;
            let settled = loop {
                control.advance_cleanup(&departures);
                if let Ok(event) = observation.try_recv() {
                    break event;
                }
                assert!(Instant::now() < until);
                thread::sleep(TICK);
            };
            assert_eq!(settled.outcome, DepartureOutcome::Unverified);
            assert!(settled.attachment_charged);
            assert_eq!((settled.started, settled.completed), (0, 0));
            assert!(control.retiring.is_empty());
            assert!(control.monitors.is_empty());
            assert_eq!(control.checked.launches.load(Ordering::Acquire), before);
            assert_eq!(control.registry.slots()?[0].state, State::Quarantined);
            Ok(())
        },
    )
    .unwrap();
    assert!(owner.stop(STOP_OBSERVATION));
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_retry_scheduler_rotates_and_expires_behind_sleeping_record() {
    let fixture = Fixture::new().await;
    let (lease, material) = fixture.identity();
    let account = fixture.accounts[0];
    let owner = Owner::new_with_initialization(
        lease,
        &material,
        &fixture.daemon,
        &fixture.tmux,
        fixture.servers.clone(),
        WAIT,
        move |control| {
            let mut slots = Vec::new();
            for _ in 0..3 {
                let prepared = control
                    .registry
                    .prepare(random()?, account, random()?, false)?;
                let witness = control
                    .checked
                    .provision_fixture(prepared, Instant::now() + WAIT)?;
                let provisioned =
                    control
                        .registry
                        .transition(prepared, State::Provisioned, Some(witness))?;
                let slot = control
                    .registry
                    .transition(provisioned, State::Ready, Some(witness))?;
                control.charged.insert(slot.id, account);
                slots.push(slot);
            }
            let [sleeping, eligible, expiring]: [Slot; 3] = slots.try_into().ok().unwrap();
            let base = Instant::now() + Duration::from_secs(30);
            for (slot, reaped_at) in [
                (sleeping, base),
                (eligible, base + TICK),
                (expiring, base + TICK - NATIVE_BUDGET),
            ] {
                control.record_departure(
                    Departure {
                        slot,
                        quarantine: false,
                    },
                    reaped_at,
                );
            }
            let record = &mut control.waiting_departures[0];
            record.progress.started = 1;
            record.progress.observe(base);
            record.due = record.progress.retry_due(record.deadline).unwrap();
            let retry_due = base + DEPARTURE_SPACING;
            assert_eq!(record.due, retry_due);
            assert!(record.progress.retry_due(retry_due).is_none());
            let expiring_record = control.waiting_departures.back_mut().unwrap();
            let expiring_due = base + TICK - Duration::from_nanos(1);
            expiring_record.progress.started = 1;
            expiring_record
                .progress
                .observe(expiring_due - DEPARTURE_SPACING);
            expiring_record.due = expiring_record
                .progress
                .retry_due(expiring_record.deadline)
                .unwrap();
            assert_eq!(expiring_record.due, expiring_due);
            let observer = watch_departure(&control.scope, expiring.id);
            let baseline = control.checked.launches.load(Ordering::Acquire);

            scripted_departure_tick(control, base);
            assert!(control.active_departure.is_none());
            assert_eq!(control.waiting_departures.len(), 3);
            scripted_departure_tick(control, base + TICK);
            let expired = observer.try_recv().unwrap();
            assert_eq!(expired.outcome, DepartureOutcome::DepartureDeadline);
            assert_eq!(expired.decided_at, base + TICK);
            assert!(expired.attachment_charged);
            assert_eq!(
                control
                    .active_departure
                    .as_ref()
                    .unwrap()
                    .recorded
                    .event
                    .slot
                    .id,
                eligible.id
            );
            assert!(control.probe_pending());

            // End the reservation without invoking a native subprocess. Only
            // real tmux tests qualify acceptance of actual client samples.
            let record = control.end_observation();
            control.settle_departure(record, DepartureOutcome::Unverified, base + TICK);
            let record = &control.waiting_departures[0];
            assert_eq!(record.event.slot.id, sleeping.id);
            assert_eq!(record.deadline, base + NATIVE_BUDGET);
            scripted_departure_tick(control, retry_due - TICK);
            assert!(control.active_departure.is_none());
            scripted_departure_tick(control, retry_due);
            assert_eq!(control.checked.launches.load(Ordering::Acquire), baseline);
            let record = control.end_observation();
            assert_eq!(record.event.slot.id, sleeping.id);
            assert_eq!(record.deadline, base + NATIVE_BUDGET);
            control.settle_departure(record, DepartureOutcome::Unverified, retry_due);
            Ok(())
        },
    )
    .unwrap();
    assert!(owner.stop(STOP_OBSERVATION));
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_seventh_round_empty_or_exhausted() {
    for exhaust in [false, true] {
        let fixture = Fixture::new().await;
        let owner = fixture.owner();
        let mut attachment = owner.adapter(fixture.accounts[0]).unwrap();
        let slot = owner.provision(&attachment, true).unwrap();
        let claim = start(&mut attachment, Selection::Existing(slot)).unwrap();
        round_trip(
            &attachment,
            claim,
            b"MTO_CONVERGENCE=same; printf 'PROBE_%s\\n' ready\r",
            b"PROBE_ready",
        );
        let before = owner.native_launches.load(Ordering::Acquire);
        let observe = watch_departure(&owner.scope, slot);
        let rounds = if exhaust { 0b111_1111 } else { 0b011_1111 };
        inject_lingering(&owner.scope, slot, rounds);
        drop(attachment);
        let settlement = observe.recv_timeout(NATIVE_BUDGET + WAIT).unwrap();
        assert_eq!(
            (
                settlement.started,
                settlement.completed,
                settlement.retries_started
            ),
            (7, 7, 6)
        );
        let span = settlement.completion_span.unwrap();
        assert!(span >= 6 * DEPARTURE_SPACING);
        assert_eq!(settlement.attachment_charged, exhaust);
        assert_eq!(
            owner
                .scope
                .lingering_fixture
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .rounds,
            0
        );
        assert_eq!(owner.native_launches.load(Ordering::Acquire) - before, 21);
        assert_eq!(owner.scope.worker_launches.load(Ordering::Acquire), 1);

        let mut successor = owner.adapter(fixture.accounts[0]).unwrap();
        if exhaust {
            assert_eq!(settlement.outcome, DepartureOutcome::LingeringBudget);
            assert!(matches!(
                start(&mut successor, Selection::Existing(slot)),
                Err(Error::Invalid("terminal_owner_missing"))
            ));
        } else {
            assert_eq!(settlement.outcome, DepartureOutcome::VerifiedEmpty);
            let claim = start(&mut successor, Selection::Existing(slot)).unwrap();
            assert_eq!(owner.scope.worker_launches.load(Ordering::Acquire), 2);
            round_trip(
                &successor,
                claim,
                b"printf 'PROBE_%s\\n' \"$MTO_CONVERGENCE\"\r",
                b"PROBE_same",
            );
        }
        assert!(owner.stop(STOP_OBSERVATION));
        if exhaust {
            assert_quarantined(&fixture, slot, 1);
        }
        eprintln!(
            "departure fixture outcome={:?} observations={} retries={} completion_span_ms={}",
            settlement.outcome,
            settlement.completed,
            settlement.retries_started,
            span.as_millis()
        );
    }
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_stale_verified_launch_leaves_no_client_proof() {
    let fixture = Fixture::new().await;
    let owner = fixture.owner();
    let mut adapter = owner.adapter(fixture.accounts[0]).unwrap();
    let slot = owner.provision(&adapter, true).unwrap();
    let (reached, entered) = sync_channel(1);
    let (release, proceed) = sync_channel(1);
    *owner.scope.verified_launch_gate.lock().unwrap() =
        Some((slot, BoundaryGate { reached, proceed }));
    let observe = watch_departure(&owner.scope, slot);
    inject_lingering(&owner.scope, slot, 1);
    let reply = adapter
        .start(Selection::Existing(slot), (24, 80), Instant::now() + WAIT)
        .unwrap();
    entered.recv_timeout(WAIT).unwrap();
    drop(adapter);
    drop(release);
    assert!(matches!(
        reply.recv_timeout(WAIT),
        Ok(Err(Error::Invalid("terminal_owner_stale")))
    ));
    let settlement = observe.recv_timeout(WAIT).unwrap();
    assert_eq!(settlement.outcome, DepartureOutcome::VerifiedEmpty);
    assert_eq!(
        (
            settlement.started,
            settlement.completed,
            settlement.retries_started
        ),
        (1, 1, 0)
    );
    assert!(!settlement.attachment_charged);
    // The injection cannot run without the proof returned by a live launch.
    assert_eq!(
        owner
            .scope
            .lingering_fixture
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .rounds,
        1
    );
    assert!(owner.stop(STOP_OBSERVATION));
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_allows_management_and_io_between_commands() {
    let fixture = Fixture::new().await;
    let owner = fixture.owner();
    let mut departed = owner.adapter(fixture.accounts[0]).unwrap();
    let mut live = owner.adapter(fixture.accounts[1]).unwrap();
    let first = owner.provision(&departed, true).unwrap();
    let second = owner.provision(&live, true).unwrap();
    let spare = owner.provision(&live, false).unwrap();
    let claim = start(&mut departed, Selection::Existing(first)).unwrap();
    round_trip(
        &departed,
        claim,
        b"MTO_DEPARTURE=kept; printf 'PANE_%s\\n' ready\r",
        b"PANE_ready",
    );
    let live_claim = start(&mut live, Selection::Existing(second)).unwrap();
    let observe = watch_departure(&owner.scope, first);
    inject_lingering(&owner.scope, first, 1);
    let pause = DeparturePause::install(&owner, first, DepartureBoundary::AfterFirst);
    drop(departed);

    let (parked, reached) = pause.reached();
    assert!(reached.child.is_none());
    let launches = owner.native_launches.load(Ordering::Acquire);
    let parked_steps = owner.scope.departure_steps.load(Ordering::Acquire);
    let registered_at = Instant::now();
    let mut other_account = owner.adapter(fixture.accounts[1]).unwrap();
    let registration = registered_at.elapsed();
    let mut same_account = owner.adapter(fixture.accounts[0]).unwrap();
    let io = round_trip(
        &live,
        live_claim,
        b"printf 'LIVE_%s\\n' progresses\r",
        b"LIVE_progresses",
    );
    assert!(matches!(
        start(&mut same_account, Selection::Existing(first)),
        Err(Error::Invalid("terminal_owner_busy"))
    ));
    assert!(matches!(
        start(&mut other_account, Selection::Existing(spare)),
        Err(Error::Invalid("terminal_owner_unavailable"))
    ));
    assert!(matches!(
        start(&mut other_account, Selection::Existing([0; 16])),
        Err(Error::Invalid("terminal_owner_missing"))
    ));
    assert!(matches!(
        owner.provision(&other_account, false),
        Err(Error::Invalid("terminal_owner_unavailable"))
    ));
    assert_eq!(owner.native_launches.load(Ordering::Acquire), launches);
    assert_eq!(
        owner.scope.departure_steps.load(Ordering::Acquire),
        parked_steps
    );
    assert_eq!(owner.scope.worker_launches.load(Ordering::Acquire), 2);
    assert_eq!(owner.scope.completed_detaches.load(Ordering::Acquire), 0);

    pause.release(parked);
    let released = Instant::now();
    wait_for_retry(&owner.scope);
    let registered_at = Instant::now();
    let _later = owner.adapter(fixture.accounts[0]).unwrap();
    let retry_registration = registered_at.elapsed();
    assert!(matches!(
        start(&mut other_account, Selection::Existing(spare)),
        Err(Error::Invalid("terminal_owner_unavailable"))
    ));
    assert!(matches!(
        owner.provision(&other_account, false),
        Err(Error::Invalid("terminal_owner_unavailable"))
    ));
    let retry_io = round_trip(
        &live,
        live_claim,
        b"printf 'LIVE_%s\\n' during_retry\r",
        b"LIVE_during_retry",
    );
    let settlement = observe.recv_timeout(WAIT).unwrap();
    assert_eq!(settlement.outcome, DepartureOutcome::VerifiedEmpty);
    assert!(!settlement.attachment_charged);
    assert_eq!(
        (
            settlement.started,
            settlement.completed,
            settlement.retries_started
        ),
        (2, 2, 1)
    );
    assert!(settlement.completion_span.unwrap() >= DEPARTURE_SPACING);
    wait_for_detach(&owner);
    let detach = released.elapsed();
    let steps = owner.scope.departure_steps.load(Ordering::Acquire);
    assert!(parked_steps >= 4 && steps >= parked_steps + 7);
    let reopened = start(&mut same_account, Selection::Existing(first)).unwrap();
    assert_eq!(owner.scope.worker_launches.load(Ordering::Acquire), 3);
    round_trip(
        &same_account,
        reopened,
        b"printf 'PANE_%s\\n' \"$MTO_DEPARTURE\"\r",
        b"PANE_kept",
    );
    assert!(owner.stop(STOP_OBSERVATION));
    let (lease, material) = fixture.identity();
    let registry = Registry::open(&lease, &material, paths::checked_uid().unwrap()).unwrap();
    assert_eq!(registry.slots().unwrap().len(), 3);
    eprintln!(
        "departure fixture probe_steps={} verified_detaches=1 registration_ms={} pty_round_trip_ms={} release_to_detach_ms={} retry_registration_ms={} retry_pty_ms={}",
        steps,
        registration.as_millis(),
        io.as_millis(),
        detach.as_millis(),
        retry_registration.as_millis(),
        retry_io.as_millis()
    );
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_stop_keeps_lease_until_observation_settles() {
    let fixture = Fixture::new().await;
    let owner = fixture.owner();
    let mut adapter = owner.adapter(fixture.accounts[0]).unwrap();
    let slot = owner.provision(&adapter, true).unwrap();
    let claim = start(&mut adapter, Selection::Existing(slot)).unwrap();
    round_trip(
        &adapter,
        claim,
        b"MTO_STOP=same; printf 'KEEPER_%s\\n' ready\r",
        b"KEEPER_ready",
    );
    let observe = watch_departure(&owner.scope, slot);
    inject_lingering(&owner.scope, slot, 1);
    let pause = DeparturePause::install(&owner, slot, DepartureBoundary::AfterFirst);
    drop(adapter);
    let (parked, reached) = pause.reached();
    assert!(reached.child.is_none());

    let stop_started = Instant::now();
    assert!(!owner.stop(Duration::from_millis(100)));
    let pending = stop_started.elapsed();
    assert!(matches!(
        ProfileLease::acquire(fixture.base.path(), "t"),
        Err(Error::Identity("profile_in_use"))
    ));
    pause.release(parked);
    wait_for_retry(&owner.scope);
    let retry_stop_at = Instant::now();
    assert!(!owner.stop(Duration::from_millis(20)));
    let retry_pending = retry_stop_at.elapsed();
    assert!(matches!(
        ProfileLease::acquire(fixture.base.path(), "t"),
        Err(Error::Identity("profile_in_use"))
    ));
    let settlement = observe.recv_timeout(WAIT).unwrap();
    assert_eq!(settlement.outcome, DepartureOutcome::VerifiedEmpty);
    assert_eq!((settlement.completed, settlement.retries_started), (2, 1));
    assert!(settlement.completion_span.unwrap() >= DEPARTURE_SPACING);
    assert!(owner.stop(STOP_OBSERVATION));
    assert_eq!(owner.scope.completed_detaches.load(Ordering::Acquire), 1);

    let successor = fixture.owner();
    let mut adapter = successor.adapter(fixture.accounts[0]).unwrap();
    let claim = start(&mut adapter, Selection::Existing(slot)).unwrap();
    round_trip(
        &adapter,
        claim,
        b"printf 'KEEPER_%s\\n' \"$MTO_STOP\"\r",
        b"KEEPER_same",
    );
    assert!(successor.stop(STOP_OBSERVATION));
    eprintln!(
        "departure fixture pending_stop_ms={} retry_pending_stop_ms={}",
        pending.as_millis(),
        retry_pending.as_millis()
    );
}

fn child_is_owned(pid: u32) -> bool {
    // SAFETY: waitid uses an exact fixture child PID with a writable siginfo.
    // WNOWAIT observes kernel custody without taking the exit status from its owner.
    unsafe {
        let mut info = std::mem::zeroed::<libc::siginfo_t>();
        let result = libc::waitid(
            libc::P_PID,
            pid,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        );
        if result == 0 {
            true
        } else {
            assert_eq!(
                io::Error::last_os_error().raw_os_error(),
                Some(libc::ECHILD)
            );
            false
        }
    }
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_deadline_reaps_a_real_parked_probe() {
    let fixture = Fixture::new().await;
    let owner = fixture.owner();
    let mut departing = owner.adapter(fixture.accounts[0]).unwrap();
    let mut rival = owner.adapter(fixture.accounts[0]).unwrap();
    let slot = owner.provision(&departing, true).unwrap();
    start(&mut departing, Selection::Existing(slot)).unwrap();
    let observe = watch_departure(&owner.scope, slot);
    let pause = DeparturePause::install(&owner, slot, DepartureBoundary::FirstChild);
    let reap = ResumeProbeReap::pause(&owner.scope);
    drop(departing);

    let (parked, reached) = pause.reached();
    let (pid, command_deadline) = reached.child.unwrap();
    assert!(child_is_owned(pid));
    assert!(command_deadline > parked);
    let launches = owner.native_launches.load(Ordering::Acquire);
    let settlement = observe
        .recv_timeout(
            command_deadline.saturating_duration_since(Instant::now()) + Duration::from_secs(5),
        )
        .unwrap();
    let expiry = settlement.decided_at.duration_since(parked);
    assert!(settlement.decided_at >= command_deadline);
    assert_eq!(settlement.outcome, DepartureOutcome::CommandDeadline);
    assert!(settlement.attachment_charged);
    assert_eq!((settlement.started, settlement.completed), (1, 0));
    assert!(settlement.completion_span.is_none());
    assert!(owner.scope.departure_gate.lock().unwrap().is_none());
    assert!(child_is_owned(pid));
    assert_eq!(owner.scope.completed_detaches.load(Ordering::Acquire), 0);
    assert_eq!(owner.native_launches.load(Ordering::Acquire), launches);

    drop(pause);
    drop(reap);
    let reaped_by = Instant::now() + Duration::from_secs(5);
    while child_is_owned(pid) {
        assert!(Instant::now() < reaped_by);
        thread::sleep(TICK);
    }
    assert!(matches!(
        start(&mut rival, Selection::Existing(slot)),
        Err(Error::Invalid("terminal_owner_missing"))
    ));
    assert_eq!(owner.native_launches.load(Ordering::Acquire), launches);
    assert_eq!(owner.scope.worker_launches.load(Ordering::Acquire), 1);
    assert!(owner.stop(STOP_OBSERVATION));
    assert_quarantined(&fixture, slot, 1);
    eprintln!(
        "departure fixture parked_command_expiry_ms={}",
        expiry.as_millis()
    );
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_scheduler_holds_fifo_and_expires_queued_at_equality() {
    let fixture = Fixture::new().await;
    let (lease, material) = fixture.identity();
    let accounts = [fixture.accounts[0], fixture.accounts[1]];
    let owner = Owner::new_with_initialization(
        lease,
        &material,
        &fixture.daemon,
        &fixture.tmux,
        fixture.servers.clone(),
        WAIT,
        move |control| {
            let mut slots = Vec::new();
            for account in accounts {
                let slot = control
                    .registry
                    .prepare(random()?, account, random()?, true)?;
                let witness = control
                    .checked
                    .provision_fixture(slot, Instant::now() + WAIT)?;
                let slot = control
                    .registry
                    .transition(slot, State::Provisioned, Some(witness))?;
                slots.push(
                    control
                        .registry
                        .transition(slot, State::Ready, Some(witness))?,
                );
                control.charged.insert(slot.id, account);
            }
            let [first, second]: [Slot; 2] = slots.try_into().ok().unwrap();
            let reap = ResumeProbeReap::pause(&control.scope);
            let base = Instant::now() + Duration::from_secs(30);
            let second_recorded = base + TICK;
            for (slot, instant) in [(first, base), (second, second_recorded)] {
                control.record_departure(
                    Departure {
                        slot,
                        quarantine: false,
                    },
                    instant,
                );
            }
            assert_eq!(control.waiting_departures[0].deadline, base + NATIVE_BUDGET);
            assert_eq!(
                control.waiting_departures[1].deadline,
                second_recorded + NATIVE_BUDGET
            );
            let baseline = control.checked.launches.load(Ordering::Acquire);
            scripted_departure_tick(control, base);
            assert_eq!(
                control
                    .active_departure
                    .as_ref()
                    .unwrap()
                    .recorded
                    .event
                    .slot
                    .id,
                first.id
            );
            for offset in [
                Duration::ZERO,
                Duration::from_millis(1),
                TICK - Duration::from_nanos(1),
            ] {
                scripted_departure_tick(control, base + offset);
                assert_eq!(control.checked.launches.load(Ordering::Acquire), baseline);
            }
            scripted_departure_tick(control, base + TICK);
            let owner = control.active_departure.as_ref().unwrap().inventory.owner;
            let (pid, deadline) = control.checked.inventory_child(owner).unwrap();
            assert_eq!(
                control.checked.launches.load(Ordering::Acquire),
                baseline + 1
            );
            assert!(child_is_owned(pid));

            // Timeout the active command without reading its pipe. The separate
            // pause flag holds the failed child in Native throughout queued expiry.
            scripted_departure_tick(control, deadline);
            assert!(control.active_departure.is_none());
            let second_deadline = second_recorded + NATIVE_BUDGET;
            scripted_departure_tick(control, second_deadline - Duration::from_nanos(1));
            assert_eq!(control.waiting_departures.len(), 1);
            let state = |control: &Control, id: SlotId| {
                control
                    .registry
                    .slots()
                    .unwrap()
                    .into_iter()
                    .find(|slot| slot.id == id)
                    .unwrap()
                    .state
            };
            assert_eq!(state(control, first.id), State::Quarantined);
            assert_eq!(state(control, second.id), State::Ready);
            scripted_departure_tick(control, second_deadline);
            assert!(control.waiting_departures.is_empty());
            assert_eq!(state(control, second.id), State::Quarantined);
            assert!(child_is_owned(pid));
            assert_eq!(control.charged.len(), 2);

            scripted_departure_tick(control, second_deadline + TICK);
            assert_eq!(state(control, second.id), State::Quarantined);
            assert!(control.pending_quarantines.is_empty());
            assert!(control.waiting_departures.is_empty());
            assert_eq!(
                control.checked.launches.load(Ordering::Acquire),
                baseline + 1
            );
            assert_eq!(control.charged.len(), 2);
            assert_eq!(control.scope.completed_detaches.load(Ordering::Acquire), 0);
            drop(reap);
            let until = Instant::now() + Duration::from_secs(1);
            let mut next_tick = second_deadline + 2 * TICK;
            while control.checked.probe_pending() {
                assert!(Instant::now() < until);
                scripted_departure_tick(control, next_tick);
                next_tick += TICK;
                thread::sleep(TICK);
            }
            assert!(!child_is_owned(pid));
            Ok(())
        },
    )
    .unwrap();
    assert!(owner.stop(STOP_OBSERVATION));
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn existing_owner_departure_quarantines_changed_marker_and_replaced_slot_node() {
    for change_marker in [true, false] {
        let fixture = Fixture::new().await;
        let root = {
            let (lease, _) = fixture.identity();
            lease.root().to_owned()
        };
        let owner = fixture.owner();
        let mut departing = owner.adapter(fixture.accounts[0]).unwrap();
        let mut rival = owner.adapter(fixture.accounts[0]).unwrap();
        let slot = owner.provision(&departing, true).unwrap();
        start(&mut departing, Selection::Existing(slot)).unwrap();
        let boundary = if change_marker {
            DepartureBoundary::BeforeFirst
        } else {
            DepartureBoundary::AfterFirst
        };
        let pause = DeparturePause::install(&owner, slot, boundary);
        drop(departing);
        let (parked, reached) = pause.reached();
        assert!(reached.child.is_none());
        let launches = owner.native_launches.load(Ordering::Acquire);

        // The real socket was generated by fixture provisioning in the profile.
        let directory = root.join("t").join(hex::encode(slot));
        let moved = directory.with_extension("moved");
        if change_marker {
            let result = std::process::Command::new(&fixture.tmux)
                .arg("-N")
                .arg("-S")
                .arg(directory.join("s"))
                .args([
                    "set-option",
                    "-t",
                    "shell",
                    "@marmish-owner-marker",
                    "fixture-changed",
                ])
                .env_clear()
                .output()
                .unwrap();
            assert!(result.status.success());
        } else {
            fs::rename(&directory, &moved).unwrap();
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&directory)
                .unwrap();
        }
        pause.release(parked);
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            match start(&mut rival, Selection::Existing(slot)) {
                Err(Error::Invalid("terminal_owner_missing")) => break,
                Err(Error::Invalid("terminal_owner_busy")) => (),
                other => panic!("unexpected witness-change admission: {other:?}"),
            }
            assert!(Instant::now() < until);
            thread::sleep(TICK);
        }
        assert_eq!(
            owner.native_launches.load(Ordering::Acquire),
            launches + usize::from(change_marker)
        );
        assert_eq!(owner.scope.worker_launches.load(Ordering::Acquire), 1);
        assert_eq!(owner.scope.completed_detaches.load(Ordering::Acquire), 0);
        if !change_marker {
            fs::remove_dir(&directory).unwrap();
            fs::rename(&moved, &directory).unwrap();
        }
        assert!(owner.stop(STOP_OBSERVATION));
        assert_quarantined(&fixture, slot, 1);
    }
}

fn watch_launch(scope: &Scope, slot: SlotId) -> Receiver<LaunchSettlement> {
    let (sender, receiver) = sync_channel(1);
    *scope.launch_observer.lock().unwrap() = Some((slot, sender));
    receiver
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_verified_empty_retries() {
    for (empty_rounds, complete, expected) in [
        (0, 1, LaunchOutcome::Attached),
        (1, 2, LaunchOutcome::Attached),
        (0b11_1111, 7, LaunchOutcome::Attached),
        (0b111_1111, 7, LaunchOutcome::SeventhEmpty),
    ] {
        let fixture = Fixture::new().await;
        let owner = fixture.owner();
        let mut adapter = owner.adapter(fixture.accounts[0]).unwrap();
        let slot = owner.provision(&adapter, true).unwrap();
        *owner.scope.launch_fixture.lock().unwrap() = Some(LaunchFixture {
            slot,
            serial: 1,
            empty_rounds,
            fail_first_probe: false,
            retry_gate: None,
        });
        let observation = watch_launch(&owner.scope, slot);
        let result = adapter
            .start(Selection::Existing(slot), (24, 80), Instant::now() + WAIT)
            .unwrap();
        let settlement = observation.recv_timeout(WAIT).unwrap();
        assert_eq!(settlement.outcome, expected);
        assert_eq!(
            (settlement.started, settlement.completed),
            (complete, complete)
        );
        assert_eq!(settlement.retries_started, complete - 1);
        let span = settlement.completion_span.unwrap();
        assert!(span >= DEPARTURE_SPACING * u32::from(complete - 1));
        assert_eq!(owner.scope.worker_launches.load(Ordering::Acquire), 1);
        assert_eq!(
            owner
                .scope
                .launch_fixture
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .empty_rounds,
            0
        );
        if expected == LaunchOutcome::Attached {
            let claim = adapter.joined(result).unwrap();
            round_trip(
                &adapter,
                claim,
                b"printf 'LAUNCH_%s\\n' verified\r",
                b"LAUNCH_verified",
            );
        } else {
            assert!(matches!(
                result.recv_timeout(WAIT),
                Ok(Err(Error::Invalid("terminal_owner_unavailable")))
            ));
        }
        assert!(owner.stop(STOP_OBSERVATION));
        if expected == LaunchOutcome::SeventhEmpty {
            assert_quarantined(&fixture, slot, 1);
        }
        eprintln!(
            "launch fixture outcome={expected:?} observations={complete} retries={} completion_span_ms={}",
            settlement.retries_started,
            span.as_millis(),
        );
    }
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_hard_native_failure() {
    let fixture = Fixture::new().await;
    let owner = fixture.owner();
    let mut adapter = owner.adapter(fixture.accounts[0]).unwrap();
    let slot = owner.provision(&adapter, true).unwrap();
    let (reached, entered) = sync_channel(1);
    let (release, proceed) = sync_channel(1);
    *owner.scope.launch_start_gate.lock().unwrap() =
        Some((slot, BoundaryGate { reached, proceed }));
    let observer = watch_launch(&owner.scope, slot);
    let result = adapter
        .start(Selection::Existing(slot), (24, 80), Instant::now() + WAIT)
        .unwrap();
    entered.recv_timeout(WAIT).unwrap();
    *owner.scope.launch_fixture.lock().unwrap() = Some(LaunchFixture {
        slot,
        serial: 1,
        empty_rounds: 0,
        fail_first_probe: true,
        retry_gate: None,
    });
    drop(release);
    assert!(matches!(
        result.recv_timeout(WAIT),
        Ok(Err(Error::Invalid("terminal_owner_unavailable")))
    ));
    let settlement = observer.recv_timeout(WAIT).unwrap();
    assert_eq!(settlement.outcome, LaunchOutcome::NativeFailure);
    assert_eq!(
        (
            settlement.started,
            settlement.completed,
            settlement.retries_started
        ),
        (1, 0, 0)
    );
    assert!(owner.stop(STOP_OBSERVATION));
    assert_quarantined(&fixture, slot, 1);
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_source_and_stop_drain() {
    for in_flight in [false, true] {
        let fixture = Fixture::new().await;
        let owner = fixture.owner();
        let mut adapter = owner.adapter(fixture.accounts[0]).unwrap();
        let slot = owner.provision(&adapter, true).unwrap();
        let (reached, entered) = sync_channel(1);
        let (_release, proceed) = sync_channel(1);
        let gate = BoundaryGate { reached, proceed };
        if in_flight {
            *owner.scope.launch_child_gate.lock().unwrap() = Some((slot, gate));
        } else {
            *owner.scope.launch_fixture.lock().unwrap() = Some(LaunchFixture {
                slot,
                serial: 1,
                empty_rounds: 1,
                fail_first_probe: false,
                retry_gate: Some(gate),
            });
        }
        let observer = watch_launch(&owner.scope, slot);
        let result = adapter
            .start(Selection::Existing(slot), (24, 80), Instant::now() + WAIT)
            .unwrap();
        entered.recv_timeout(WAIT).unwrap();
        let pause = ResumeReap(owner.scope.clone());
        owner.scope.pause_reap.store(true, Ordering::Release);
        assert!(!owner.stop(Duration::from_millis(200)));
        assert!(matches!(
            result.recv_timeout(WAIT),
            Ok(Err(Error::Invalid("terminal_owner_stale")))
        ));
        let settlement = observer.recv_timeout(WAIT).unwrap();
        assert_eq!(settlement.outcome, LaunchOutcome::Stale);
        assert_eq!(
            (settlement.started, settlement.completed),
            (1, u8::from(!in_flight))
        );
        assert_eq!(owner.scope.completed_detaches.load(Ordering::Acquire), 0);
        assert!(matches!(
            ProfileLease::acquire(fixture.base.path(), "t"),
            Err(Error::Identity("profile_in_use"))
        ));
        drop(pause);
        assert!(owner.stop(STOP_OBSERVATION));
    }
}

fn private_launch_candidate(
    control: &mut Control,
    account: Account,
) -> Result<(PendingLaunch, Receiver<Result<Claim>>)> {
    let source = Arc::new(Source {
        id: random()?,
        principal: control.scope.principal(account)?,
        fence: Mutex::new(true),
        next_issued: AtomicU64::new(0),
    });
    control.register(source.clone())?;
    let slot = control.provision(&source, true)?;
    let (reply, receiver) = sync_channel(1);
    let candidate = control.admit(&Start {
        source,
        id: 1,
        selection: Selection::Existing(slot),
        size: (24, 80),
        deadline: Instant::now() + WAIT,
        reply,
    })?;
    Ok((candidate, receiver))
}

fn exercise_launch_control(fixture: &Fixture, test: impl FnOnce(&mut Control) + Send + 'static) {
    let (lease, material) = fixture.identity();
    let owner = Owner::new_with_initialization(
        lease,
        &material,
        &fixture.daemon,
        &fixture.tmux,
        fixture.servers.clone(),
        WAIT,
        move |control| {
            test(control);
            Ok(())
        },
    )
    .unwrap();
    assert!(owner.stop(STOP_OBSERVATION));
}

fn drain_private_launch(control: &mut Control) {
    let (_sender, departures) = sync_channel(1);
    let until = Instant::now() + WAIT;
    while control.probe_pending() || !control.retiring.is_empty() {
        control.advance_cleanup(&departures);
        assert!(Instant::now() < until);
        thread::sleep(TICK);
    }
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_original_deadline() {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    exercise_launch_control(&fixture, move |control| {
        let (mut candidate, reply) = private_launch_candidate(control, account).unwrap();
        let slot = candidate.slot();
        let deadline = candidate.worker.start_by;
        candidate.due = deadline;
        assert_eq!(
            control.step_launch(&mut candidate, deadline),
            Some(LaunchOutcome::Deadline)
        );
        candidate.due = Instant::now();
        assert!(
            control
                .step_launch(&mut candidate, Instant::now())
                .is_none()
        );
        assert!(
            control
                .step_launch(&mut candidate, Instant::now())
                .is_none()
        );
        let probe = candidate.inventory.as_ref().unwrap().owner;
        assert!(control.checked.inventory_child(probe).is_some());
        assert_eq!(
            control.step_launch(&mut candidate, deadline),
            Some(LaunchOutcome::Deadline)
        );
        control.checked.release_inventory(probe);
        candidate.inventory = None;
        candidate.verified = true;
        assert_eq!(
            control.step_launch(&mut candidate, deadline),
            Some(LaunchOutcome::Deadline)
        );
        control.pending_launch = Some(candidate);
        control.settle_pending_launch(LaunchOutcome::Deadline);
        assert!(matches!(
            reply.try_recv(),
            Ok(Err(Error::Invalid("terminal_owner_stale")))
        ));
        assert!(control.charged.contains_key(&slot.id));
        assert!(!control.monitors.contains_key(&slot.id));
        drain_private_launch(control);
        assert_eq!(
            control.registry.ready(account, Some(slot.id)).unwrap(),
            Some(slot)
        );
        assert!(!control.charged.contains_key(&slot.id));
    });
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_retry_cannot_fit() {
    for late in [Duration::ZERO, Duration::from_nanos(1)] {
        let fixture = Fixture::new().await;
        let account = fixture.accounts[0];
        exercise_launch_control(&fixture, move |control| {
            let (mut candidate, reply) = private_launch_candidate(control, account).unwrap();
            let slot = candidate.slot();
            let deadline = candidate.worker.start_by;
            candidate
                .progress
                .observe(deadline - DEPARTURE_SPACING + late);
            assert_eq!(
                control.schedule_launch_retry(&mut candidate),
                Some(LaunchOutcome::RetryCannotFit)
            );
            control.pending_launch = Some(candidate);
            control.settle_pending_launch(LaunchOutcome::RetryCannotFit);
            assert!(matches!(
                reply.try_recv(),
                Ok(Err(Error::Invalid("terminal_owner_unavailable")))
            ));
            assert!(control.charged.contains_key(&slot.id));
            assert!(!control.monitors.contains_key(&slot.id));
            drain_private_launch(control);
            assert!(
                control
                    .registry
                    .ready(account, Some(slot.id))
                    .unwrap()
                    .is_none()
            );
        });
    }
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_slot_changed() {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    exercise_launch_control(&fixture, move |control| {
        let (mut candidate, reply) = private_launch_candidate(control, account).unwrap();
        let original = candidate.slot();
        candidate.worker.slot.witness.as_mut().unwrap().pane_id ^= 1;
        let outcome = control.step_launch(&mut candidate, Instant::now()).unwrap();
        assert_eq!(outcome, LaunchOutcome::SlotChanged);
        control.pending_launch = Some(candidate);
        control.settle_pending_launch(outcome);
        assert!(matches!(
            reply.try_recv(),
            Ok(Err(Error::Invalid("terminal_owner_unavailable")))
        ));
        let (_sender, departures) = sync_channel(1);
        let until = Instant::now() + WAIT;
        let before = control.checked.launches.load(Ordering::Acquire);
        while control.held_launch_departures.is_empty() {
            control.advance_cleanup(&departures);
            assert!(Instant::now() < until);
            thread::sleep(TICK);
        }
        assert!(control.probe_pending());
        assert!(control.charged.contains_key(&original.id));
        assert!(!control.monitors.contains_key(&original.id));
        assert_eq!(control.checked.launches.load(Ordering::Acquire), before);
        assert_eq!(
            control.registry.ready(account, Some(original.id)).unwrap(),
            Some(original)
        );
        // Restore the fixture's saved snapshot after verifying the held state.
        control
            .held_launch_departures
            .front_mut()
            .unwrap()
            .event
            .slot = original;
        drain_private_launch(control);
        assert!(
            control
                .registry
                .ready(account, Some(original.id))
                .unwrap()
                .is_none()
        );
    });
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_worker_exit() {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    exercise_launch_control(&fixture, move |control| {
        let (mut candidate, reply) = private_launch_candidate(control, account).unwrap();
        let slot = candidate.slot();
        let child = candidate.worker.attachment.child.as_ref().unwrap();
        child.signal(libc::SIGKILL).unwrap();
        let until = Instant::now() + WAIT;
        while !child.waitable().unwrap() {
            assert!(Instant::now() < until);
            thread::sleep(TICK);
        }
        assert_eq!(
            control.step_launch(&mut candidate, Instant::now()),
            Some(LaunchOutcome::WorkerExited)
        );
        let deadline = candidate.worker.start_by;
        assert_eq!(
            control.step_launch(&mut candidate, deadline),
            Some(LaunchOutcome::Deadline)
        );
        control.pending_launch = Some(candidate);
        control.settle_pending_launch(LaunchOutcome::WorkerExited);
        assert!(matches!(
            reply.try_recv(),
            Ok(Err(Error::Invalid("terminal_owner_unavailable")))
        ));
        assert!(control.charged.contains_key(&slot.id));
        assert!(!control.monitors.contains_key(&slot.id));
        drain_private_launch(control);
        assert!(
            control
                .registry
                .ready(account, Some(slot.id))
                .unwrap()
                .is_none()
        );
    });
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_keeps_probe_custody_and_departure_priority() {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    exercise_launch_control(&fixture, move |control| {
        let (candidate, reply) = private_launch_candidate(control, account).unwrap();
        let source = candidate.worker.source.clone();
        let preexisting = control.provision(&source, false).unwrap();
        let preexisting = control
            .registry
            .ready(account, Some(preexisting))
            .unwrap()
            .unwrap();
        let turn = Instant::now();
        control.next_departure_step = turn;
        control.pending_launch = Some(candidate);
        control.advance_departures(turn);
        control.advance_departures(control.next_departure_step);
        let launch_owner = control
            .pending_launch
            .as_ref()
            .unwrap()
            .inventory
            .as_ref()
            .unwrap()
            .owner;
        let child = control.checked.inventory_child(launch_owner).unwrap();
        assert!(child_is_owned(child.0));
        assert!(
            control
                .checked
                .inventory_child(ProbeOwner::Departure(preexisting.id, 1))
                .is_none()
        );
        control.charged.insert(preexisting.id, account);
        control.record_departure(
            Departure {
                slot: preexisting,
                quarantine: false,
            },
            turn + TICK,
        );
        let waiting = control.waiting_departures.front_mut().unwrap();
        waiting.deadline = turn + TICK;
        control.advance_departures(turn + TICK);
        assert!(control.waiting_departures.is_empty());
        assert_eq!(control.checked.inventory_child(launch_owner), Some(child));
        assert!(child_is_owned(child.0));
        assert!(
            control
                .registry
                .ready(account, Some(preexisting.id))
                .unwrap()
                .is_none()
        );

        let next = control.provision(&source, false);
        assert!(matches!(
            next,
            Err(Error::Invalid("terminal_owner_unavailable"))
        ));

        control
            .scope
            .pause_probe_reap
            .store(true, Ordering::Release);
        control.settle_pending_launch(LaunchOutcome::Deadline);
        assert!(matches!(
            reply.try_recv(),
            Ok(Err(Error::Invalid("terminal_owner_stale")))
        ));
        assert_eq!(control.checked.failed_probe_owner(), Some(launch_owner));
        let observed = Instant::now();
        let (_sender, departures) = sync_channel(1);
        control.advance_cleanup(&departures);
        assert_eq!(control.checked.inventory_child(launch_owner), Some(child));
        assert!(Instant::now() - observed < Duration::from_secs(1));
        control
            .scope
            .pause_probe_reap
            .store(false, Ordering::Release);
        drain_private_launch(control);
        assert!(control.checked.inventory_child(launch_owner).is_none());
    });
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_due_departure_can_expire_waiting_launch() {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    exercise_launch_control(&fixture, move |control| {
        let (candidate, reply) = private_launch_candidate(control, account).unwrap();
        let launch_slot = candidate.slot();
        let next = control.provision(&candidate.worker.source, false).unwrap();
        let other = control
            .registry
            .ready(account, Some(next))
            .unwrap()
            .unwrap();
        let now = Instant::now();
        control.record_departure(
            Departure {
                slot: other,
                quarantine: false,
            },
            now,
        );
        let deadline = candidate.worker.start_by;
        control.pending_launch = Some(candidate);
        control.advance_departures(now);
        assert_eq!(
            control.active_departure.as_ref().unwrap().inventory.owner,
            ProbeOwner::Departure(other.id, 1)
        );
        let candidate = control.pending_launch.as_ref().unwrap();
        assert!(candidate.inventory.is_none());
        assert_eq!(
            control.launch_fence(candidate, deadline),
            Some(LaunchOutcome::Deadline)
        );
        control.settle_pending_launch(LaunchOutcome::Deadline);
        assert!(matches!(
            reply.try_recv(),
            Ok(Err(Error::Invalid("terminal_owner_stale")))
        ));
        assert!(control.active_departure.is_some());
        assert!(control.charged.contains_key(&launch_slot.id));
        drain_private_launch(control);
        assert_eq!(
            control
                .registry
                .ready(account, Some(launch_slot.id))
                .unwrap(),
            Some(launch_slot)
        );
    });
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_retry_gap_services_io_and_registration() {
    let fixture = Fixture::new().await;
    let owner = fixture.owner();
    let mut established = owner.adapter(fixture.accounts[0]).unwrap();
    let mut waiting = owner.adapter(fixture.accounts[1]).unwrap();
    owner.provision(&established, true).unwrap();
    let slot = owner.provision(&waiting, true).unwrap();
    let established_claim = start(&mut established, Selection::Default).unwrap();
    let (reached, entered) = sync_channel(1);
    let (release, proceed) = sync_channel(1);
    *owner.scope.launch_fixture.lock().unwrap() = Some(LaunchFixture {
        slot,
        serial: 2,
        empty_rounds: 1,
        fail_first_probe: false,
        retry_gate: Some(BoundaryGate { reached, proceed }),
    });
    let reply = waiting
        .start(Selection::Default, (24, 80), Instant::now() + WAIT)
        .unwrap();
    entered.recv_timeout(WAIT).unwrap();
    let monitor_turns = owner.scope.monitor_turns.load(Ordering::Acquire);
    let mut other = owner.adapter(fixture.accounts[1]).unwrap();
    assert!(matches!(
        start(&mut other, Selection::Existing(slot)),
        Err(Error::Invalid("terminal_owner_busy"))
    ));
    assert!(matches!(
        owner.provision(&other, false),
        Err(Error::Invalid("terminal_owner_unavailable"))
    ));
    round_trip(
        &established,
        established_claim,
        b"printf 'PROBE_%s\\n' settled\r",
        b"PROBE_settled",
    );
    assert!(matches!(
        reply.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    assert_eq!(
        owner.scope.monitor_turns.load(Ordering::Acquire),
        monitor_turns
    );
    drop(release);
    let claim = waiting.joined(reply).unwrap();
    round_trip(
        &waiting,
        claim,
        b"printf 'PROBE_%s\\n' attached\r",
        b"PROBE_attached",
    );
    assert!(owner.stop(STOP_OBSERVATION));
}

#[tokio::test]
#[ignore = "requires trusted local tmux and same-source daemon on nonroot Linux"]
async fn launch_convergence_shorter_native_timeout_requests_quarantine() {
    let fixture = Fixture::new().await;
    let account = fixture.accounts[0];
    exercise_launch_control(&fixture, move |control| {
        let (mut candidate, reply) = private_launch_candidate(control, account).unwrap();
        let slot = candidate.slot();
        assert!(
            control
                .step_launch(&mut candidate, Instant::now())
                .is_none()
        );
        assert!(
            control
                .step_launch(&mut candidate, Instant::now())
                .is_none()
        );
        let owner = candidate.inventory.as_ref().unwrap().owner;
        let (_, command_deadline) = control.checked.inventory_child(owner).unwrap();
        assert!(command_deadline < candidate.worker.start_by);
        assert_eq!(
            control.step_launch(&mut candidate, command_deadline),
            Some(LaunchOutcome::NativeFailure)
        );
        assert_eq!(control.checked.failed_probe_owner(), Some(owner));
        control.pending_launch = Some(candidate);
        control.settle_pending_launch(LaunchOutcome::NativeFailure);
        assert!(matches!(
            reply.try_recv(),
            Ok(Err(Error::Invalid("terminal_owner_unavailable")))
        ));
        assert!(control.charged.contains_key(&slot.id));
        assert!(!control.monitors.contains_key(&slot.id));
        drain_private_launch(control);
        assert!(
            control
                .registry
                .ready(account, Some(slot.id))
                .unwrap()
                .is_none()
        );
    });
}
