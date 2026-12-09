use super::*;
use crate::identity::BackendChoice;
use crate::native_setup::{SetupOptions, SetupRole};
use nostr::key::Keys;
use nostr::nips::nip19::ToBech32;
use std::fs;
use std::os::unix::fs::PermissionsExt;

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
    owner
        .scope
        .pause_after_launch
        .store(true, Ordering::Release);
    let result = first
        .start(Selection::Default, (24, 80), Instant::now() + WAIT)
        .unwrap();
    let until = Instant::now() + WAIT;
    while owner.scope.worker_launches.load(Ordering::Acquire) == 0 {
        assert!(
            Instant::now() < until,
            "worker did not pass its bounded handshake"
        );
        thread::sleep(TICK);
    }
    let pause = ResumeReap(owner.scope.clone());
    owner.scope.pause_reap.store(true, Ordering::Release);
    let replacement = second
        .start(Selection::Existing(slot), (24, 80), Instant::now() + WAIT)
        .unwrap();
    drop(first);
    assert!(matches!(
        result.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    assert!(matches!(
        replacement.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    owner
        .scope
        .pause_after_launch
        .store(false, Ordering::Release);
    assert!(matches!(
        result.recv_timeout(WAIT),
        Ok(Err(Error::Invalid("terminal_owner_stale")))
    ));
    assert!(matches!(
        second.joined(replacement),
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
