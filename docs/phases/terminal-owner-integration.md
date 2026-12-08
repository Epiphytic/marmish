# Terminal session ownership and production integration

Beads `marmish-dwt.1`. This is a design for review. Implement each increment
only after its detailed plan and dependencies are approved. The current inputs
are the shell-grant change and the separately reviewed local worker candidate.
The earlier native Terminal implementation is a source for contracts and test
fixtures. Its validation applies to its recorded source revisions.
[Roadmap](interactive-peers-roadmap.md) · [Grants](terminal-grants-integration.md) ·
[Local worker](terminal-local-worker-integration.md)

## First increment — existing session owner

Compile the entire owner, normalized-grant accessor and fixture adapter behind
`#[cfg(test)]`. The test-only adapter supplies canonical identity bytes. A sealed
private constructor checks the actual normalized configuration, checked profile
and runtime credentials to produce a principal. Tests cannot construct that
principal through an unchecked adapter. The tests exercise shell eligibility,
the registry, native attach, generation fencing and reclamation using a private
owned tmux pane provisioned by the fixture. This increment admits one writer to
an existing slot only. Creation, Observe and Takeover return typed Unsupported
from the private adapter. IPC handoff and relay traffic belong to later
increments. Keep public CLI and daemon startup unchanged.
Port the reviewed ownership and recovery contracts at `7f7d7bc` from
`docs/phases/terminal-supervisor.md` and `terminal-live-supervisor.md`. Revalidate
their native process and lifecycle assumptions against the candidate worker.

### Authority and session selection

- The profile lease, locally checked UID and GID, service role, and canonical
  client account determine scope. The server must be nonroot, without set-ID
  elevation. Its startup snapshot must contain both `execution_clients` and
  `terminal.clients` grants for that account. A grant means a full shell as the
  daemon account. The operator should grant it only to an identity trusted with
  that account's ordinary file and process access. Command patterns do not
  constrain this shell. The parsed startup policy is immutable for one owner
  lifetime. Restart with new policy is the only configuration revocation. During
  startup reconciliation, commit retirement of removed-grant slots before serving
  any owner requests. Separately, a generation-stamped source capability may
  retire live because its adapter closes, its deadline expires or the owner
  stops. The owner checks the original grant and that exact live source in every
  effect turn. Test live source retirement during a partial write and grant
  removal by reopening with a new configuration.
- Resolve a locally supplied trusted absolute canonical tmux executable using the
  existing worker checks. Under the verified profile root, each slot owns an
  exclusively created 0700 `t/<slot>/` directory and one dedicated tmux server
  on `s` within it. The full path must fit the existing 103-byte socket cap.
  Refuse longer paths in this increment. Use an OS-random 128-bit lower-case hex
  slot ID and fixed case-sensitive tmux name `shell`. One server per slot keeps
  ordinary tmux navigation from selecting another Marmish slot. Expose the
  logical slot ID only. The default mapping is keyed by profile, server identity,
  client identity and checked UID. Remote accounts, aliases and labels never
  enter argv. The owner rechecks the worker's real/effective/saved-equivalent
  credential contract before registry open and native management, and validates
  root and slot directory owner, mode and identity without following symlinks.
- `Attach(Default)` resolves the principal's default slot. `Attach(slot)`,
  `Observe(slot)` and `Takeover(slot)` resolve only that principal's registry.
  Unknown, missing and foreign targets have the same missing result. Attach
  never starts a tmux server or creates a pane. Busy and Missing leave the
  local TTY cooked. On Missing the later frontend may invite the user to confirm
  explicit default creation. Noninteractive selection returns a typed failure.
  `--new` creates a separate slot and leaves the default mapping untouched.
  Creating or moving a default mapping requires an explicit distinct operation.
  A confirmed first default creation must fail on a concurrent existing default
  and offer a fresh attach. New and default creation remain unavailable until the
  launch controller, effect accounting and recovery are separately reviewed.
- Only the later checked creation controller may select the local account's shell,
  initial directory, environment and executable paths. An Attach verifies a
  current eligible row before native lookup. An absent, foreign or unready row
  produces `Missing` from the same scoped query and same response path without
  touching tmux, checking another account's slot state, or reserving a resource.
  Equal external status/cost applies to foreign and unknown IDs. An exact local
  active, pending or retiring attachment yields `Busy` with no reservation,
  lookup subprocess, resize or mutation. A verified registry row whose native
  state is ambiguous yields `Unavailable`. The per-slot invariant is exactly one
  registered tmux session, one window and one pane. Splits, extra windows or
  changed pane identity quarantine the row. The restriction is operational and
  supplies no sandbox against a shell running as the same UID.

### Managed inventory and persistence

Use fixed native argv and an empty inherited environment with checked HOME and
USER and fixed PATH and locale. Inventory uses `tmux -u -N -S <socket> -f
/dev/null` with fixed read-only `list-sessions`, `list-panes` and `list-clients`
formats. Use a validated native `$N` selector for targeted management and retain
the worker's exact `=shell` attach. No general user configuration is loaded. A
missing socket is detected by the private path check before any process spawn.
On a stale socket, only the read-only, no-start inventory may spawn before
refusal. Attach never issues `new-session`, `start-server` or other tmux
management mutations. Limit each management child to two seconds and 4 KiB of
parsed output within admission. A failed, malformed or timed-out probe cannot
authorize an attach or signal against the tmux server.

Record and compare the checked slot directory and socket device/inode, server
PID and OS start identity, exact session ID and creation time, random session
marker, window ID and pane ID, and pane PID and OS start identity. Use bounded
native metadata readers and qualify platform support separately. Missing or
inconsistent evidence leaves the row unavailable. Socket replacement, different
server or pane identity, missing marker and changed topology all quarantine once
observed. The only idle state that permits a launch is a matching ready row with
zero clients on that exact session. Unexpected foreign clients quarantine the
row and return Unavailable without modifying the session. After worker launch
require a matching inventory
with exactly one client on the intended session and the matching owned worker
PID and PTY identity before releasing the writable handle. Check the exact
owner and topology again before reattach, cleanup or destructive management.
During attachment, check native worker exit and close on lost owner invariants.
Document which state changes are only observed at native checks and validate
bounded monitoring before any public activation.

Use a separate `terminal.sqlite3` confined to the checked profile, with one
connection owned by the control owner. Follow `identity::open_private` and the
SQLCipher preflight's no-follow, private-file and cipher checks. Derive a
zeroizing registry-only raw key using HKDF-SHA256 over the existing identity
SQLCipher root with the distinct `marmish/terminal-owner/v1` domain and
length-delimited profile identity and server key. Borrow the master only at
open. Use memory-only temp storage, cipher compatibility 4, 4096-byte pages,
memory security, secure deletion, DELETE journaling and FULL synchronous
commits. Validate existing sidecar privacy before recovery. Open valid empty
format 0 or exact format 1, check the recorded profile, server and UID, and
refuse a wrong key or unknown format before mutation. Persist only scope,
slot/default metadata, lifecycle and ownership proofs. Keep claims and all
terminal bytes, lease timers, room material and process-instance IDs volatile.

Test provisioning is a fixture-only owner operation. It writes a `Prepared`
intent with the random startup marker and an absent dedicated directory before
provisioning. It creates only the fixture's known tmux server and one detached
pane, uses the isolated environment and no user config, and installs the marker
in that same tmux operation. It then reads back every expected witness before
publishing Ready. A test crash between its provisioning substeps must not make
an unproven pane adoptable. The checked tmux controller remains attach/recover
only in this increment. The owner classes are:

| State | Transition and crash recovery |
| --- | --- |
| Prepared | Record slot, scope and marker before provisioning. Crashes before the socket, before the marker or before a full witness was recorded leave the ambiguous row quarantined. No second provisioning attempt. |
| Provisioned | Commit the complete observed native witness before returning Ready. A crash before this commit follows Prepared recovery. After commit, revalidate every witness before promoting to Ready. |
| Ready | Matching witness and policy allow inventory. Any uncertainty quarantines. On startup treat a surviving verified pane with zero clients as detached. Unattributable surviving clients block and quarantine instead of being killed. |
| Attached | In-memory claim on a Ready row. After a crash all effects require a fresh claim. If an old worker or unknown client remains, admission is withheld until reconciliation proves its departure. |
| Retiring | Commit before a grant-removal kill. Revalidate the exact owned session and require zero clients before requesting `kill-session` against the verified native ID. Reopen resumes only from positive evidence of the same owned target or positively confirmed prior cleanup. |
| Quarantined | Ineligible regardless of grants, including after regrant. Keep the reservation and take no ambiguous native effect. Test fixtures may clean only their own recorded resources. Operator repair belongs to a separately reviewed path. |
| Retired | Release a slot only after confirming the known session is gone, owned children have reaped, and any directory/socket cleanup still matches recorded device/inode. A crash that leaves insufficient proof remains quarantined. |

### Fences, close and reclamation

One dedicated control thread owns the `ProfileLease` value, registry,
reservations and tmux management. One interruptible native I/O owner holds all
admitted `Attachment` values. The test adapter, and later daemon and relay actors,
submit bounded requests without blocking on tmux, disk or reaping. In this
increment a fixture Start is a move-only value carrying the sealed principal,
slot selection, owner-issued source token bound to an exact adapter lifetime,
one-use operation ID and deadline. The owner consumes the ID once, including on
refusal. Treat an already expired, cancelled or unknown token as stale. Use an
unpersisted random owner-instance ID and one nonzero counter per profile owner
instance. Never wrap. An attachment claim binds that instance, generation,
random attachment ID, exact source, principal and resolved slot. Compare the
full claim and role before every effect, including a partial-write retry. A new
owner instance makes every previous claim stale, even when counters restart.
The fixture adapter owns one outstanding Start and uses an owner-issued monotonic
ID with an exact next-ID check. The owner retains one high-water value per live
adapter within the global Start budget. Drop it with its retired source. A fresh
source never reuses the old token.

Serialize retirement with the nonblocking write or resize syscall in one short
effect turn. Signal cancellation, Stop and source death out of band, independent
of bounded Start and byte queues. No stale partial suffix crosses the fence.
Credit advances only after complete physical application. Native management,
registry calls and `CheckedLaunch::launch` run on the control thread. An in-flight
launch may finish its bounded handshake after cancellation. Do not start a new
stage after observing cancellation or install a stale candidate when launch
returns. The status handshake takes at most three seconds plus its 50 ms exec
grace. Start it only when that interval fits inside the remaining 10-second
owner budget. Recheck the enclosing deadline and source before and after every
management/launch stage and on I/O installation. Use an additive test-gated
tracked launch seam around the existing backend to return failed post-spawn
cleanup custody to the owner, never treating a best-effort Drop as proof of reap.
The control owner may delay another principal's management work for the bounded
launch span. Retirement and established-session I/O remain independent.
Review the tracked seam and the existing persistent reaper-error cases together,
including wait ownership loss and Darwin group signaling after leader exit.
Pre-spawn failure releases its reservation immediately. After spawn it remains
charged through exact reap and verified departure; uncertain cases stay charged
and unavailable. Preserve the existing worker argv and standalone launch API.

Shutdown first fences admissions and effect turns, then wakes I/O, retires
admitted workers, and stops management once all owned cleanup is accounted for.
Five seconds is the observation interval. If cleanup exceeds it, report pending
and transfer the still-owned `ProfileLease` value and outstanding work as a unit
to the in-process shutdown keeper. The keeper stays alive with the process and
owns reaping until each known child is reaped and outstanding native state is
verified or safely quarantined. An owned unreaped child is never dropped from
that ledger. Normal stop and error/unwind paths cannot exit the process while
this keeper owns cleanup. Forced process death releases its OS lock. A successor
must reconcile, defer any surviving or unattributable native clients, and never
reclaim them by PID alone. No platform is assumed to provide parent-death signals.
PTY master close may hang up a worker. The successor waits for independent client
departure evidence. A removed-grant slot can remain Retiring or Quarantined
if the previous client cannot be attributed and its departure is unverified.
Test that dropping the facade while cleanup is delayed leaves a competing profile
acquisition refused until the keeper releases the actual lease value.

Logical retirement precedes closing descriptors, joining/reaping the owned
worker group and releasing capacity. A live writer detaches without killing the
pane. The writer's local EOF, expiry, explicit Close or authority loss retires
any observers of that exact claim. An observer detaches independently without
changing writer effects or lease. Before handing a slot to a replacement writer,
wait for exact owned worker reaps and verify zero tmux clients on the owned pane.
This also drains effects previously accepted by the old tmux client and avoids
letting its queued input arrive after the successor writes. If native cleanup is
uncertain, keep the slot charged and unavailable. Do not retry an uncertain
start, takeover or kill. Startup reconciliation treats a provably surviving
pane as detached, with a fresh claim required. Normal daemon stop leaves owned
panes detached for resumption. Grant revocation retires and ends verified owned
sessions. Descendants that escaped the session require OS-level controls.

## Following increments — external activation

1. **Private transport and source authority.** Port the private bootstrap,
   native enrollment and bounded Terminal frame path to the approved upstream
   mainline MDK revision. Qualify with synthetic data and a disposable direct
   WSS relay. Construct a move-only carrier in the Command owner from a current
   `AuthenticatedCommandContext` with its exact route endpoints and revocable
   generation. Derive private bootstrap aliases using the proved domain-separated
   route. Authenticate both canonical peers, purpose and freshness before room
   admission. Require the configured relay policy and the protected Command
   route to intersect. Limit the first delivery to qualifying direct WSS with
   matching AUTH acknowledgement and exact subscription EOSE. Preserve a
   Tor-only configuration and report unavailable when no supported route exists.
   Use a new volatile two-leaf MDK room, independent random account keys, MLS
   credentials and exact peer leaf/source for each attachment, including a named
   reattach. This room has separate ingress, egress, deduplication and recovery
   ownership. Do not change Command, Stream or Foundation dispatch or admit
   Terminal events to their durable fallback paths. Retire on authority, leaf,
   route or source loss. Recheck current epoch/branch evidence against current
   MDK behavior. Establish exact upstream event-source proof or obtain reviewed
   approval of the available application-level proof before real terminal data.
   Keep ordinary traffic operational during Terminal readiness failures, floods
   and recovery. Fresh Command preparation, ephemeral key enrollment and expiry
   must not alter ordinary KeyPackage selection or consume an ordinary package.
2. **Writer and foreground.** Connect the real owners with a strict versioned
   selection that reserves one operation per enrolled room. Return native Ready
   only after the worker is installed and enable remote effects only after an
   exact fresh authenticated confirmation under current authority. Keep the
   supported sequence attach, detach, reattach behind an explicit local opt-in
   for qualification before adding explicit creation. Keep the public installer
   and default configuration unchanged until the full selection matrix passes.
   Implement `marmish terminal DESTINATION [--session SLOT]` with the existing
   alias and destination rules. Peer credentials, profile and UID checks precede
   same-UID socket handoff. Preserve Command and Stream JSON and half-close
   behavior. The terminal-only branch keeps its socket open for bounded binary
   records. The frontend owns `/dev/tty`, verifies foreground ownership, enters
   raw only after exact writer readiness, and restores termios on all normal and
   handled signal exits, detach, suspend, EOF, and transport errors. Flush prompt
   typeahead before the raw transition after a role choice. Ctrl-C in raw mode
   reaches the admitted PTY as input. Detach is a documented local escape and
   does not send its trigger to the pane. Suspend detaches and may reattach an
   already known writer slot once on continuation after verifying foreground
   ownership. An ambiguous effectful request never repeats automatically.
3. **Explicit create, Observe and Takeover.** Add these after writer and
   cleanup qualification. Use a checked tmux launch controller with fixed
   argv and explicit creation, and a separate read-only, size-ignoring worker
   contract with real backend qualification. An observer opens on its own
   fresh Terminal room and verified pane view, reads an actual redraw, sends no
   PTY input or Resize and does not answer remote terminal queries. A regular
   Busy returns a bounded short-lived offer scoped to the exact authenticated
   principal, slot, old claim and Command binding. The local cooked prompt offers
   Observe, Takeover, New and Cancel. The flags are explicit and never prompt.
   Reserve one takeover in the owner turn, consume an offer once, retire the
   writer and its readers, prove reaped and zero old native clients, then launch
   and confirm a successor with a fresh generation. An old Close or repeated
   offer cannot act on the successor. Old observers can make a fresh explicit
   Observe under the new claim. Apply bounded cleanup even if the replacement
   requester disappears, leave the verified pane detached when cleanup succeeds,
   and report an ambiguous takeover without retry. Cross-device enrollment and
   third leaves stay outside this phase. Simultaneous foregrounds can use one
   client daemon identity with distinct local sockets and rooms.

The review anchors for these increments are the archived
`docs/phases/terminal-ephemeral-route.md`, `terminal-live-enrollment.md`,
`terminal-writer-selection.md`, `terminal-socket-owner.md` and
`terminal-observe-takeover.md` at `b9c537c` or `7f7d7bc` as applicable.
Begin each increment with its exact source cut, implementation paths and review.

## Resource and confidentiality contract

- Start with the historical bounds of 16 persistent or retiring slots, 16 live
  or retiring rooms and eight live/starting/retiring native attachments per
  profile. Allow one writer and at most three observers per slot. Bound queued
  starts at eight, pending same-UID sockets at four and admitted sockets at eight.
  Charge reservations and quarantined resources until verified cleanup. Allocate
  before effect, apply bounded per-peer admission and relay event budgets, and
  keep dedicated close, cancellation, receipt and retirement signaling available
  during saturation. Reuse the historical clock and admission contract: at most
  60 seconds for a Start, 30 seconds for selection after enrollment, a 10-second
  native Start sub-budget, five seconds for final confirmation, and eight hours
  for one attachment. Clamp all substeps to the earlier enclosing deadline.
  Within those profile caps, admit at most four slots and four native attachment
  charges per principal, at most two queued or unresolved Starts for that
  principal, and at most four live or retiring rooms per principal after relay
  integration. A pending Start is charged from enqueue to completion or safe
  transfer. Native capacity starts after scoped resolution and before inventory,
  follows reservation through the worker ledger, and releases only on pre-spawn
  failure or known reap and verified departure. A room is charged until the
  route and owned buffers are retired. A slot stays charged through registry
  removal, including permanent quarantine in this increment. Missing and Busy
  release the bounded request's transient queue charge without accumulating any
  native, room or slot charge. Foreign and unknown lookups use identical bounded
  local work and have no state-dependent waits or externally distinguishable
  response fields.
- Start the 11-minute inactivity deadline at attachment confirmation. Renew it
  only for fresh authenticated activity from that same endpoint after ordered
  validation. The client sends a protected keepalive after five idle minutes.
  An observer may keep its own socket alive and never renew the writer; locally
  originated output, duplicate frames, reconnect and unauthenticated relay
  traffic do not renew it. Use continuous elapsed time across host suspension.
  Qualify Linux `CLOCK_BOOTTIME` and macOS continuous time with injectable clocks
  in core tests. An expired attachment requires a fresh room and redraw.
- Preserve byte order and acknowledge display only after local completion. Start
  with bounded historical batching, a maximum 4 KiB frame, 16 KiB of local input
  credit and one outstanding resize. Use at most 8 ms output coalescing. Keep
  low latency for echo and use bounded timed/size input batching without dropping
  bytes. Validate dimensions within 2–250 rows and 2–500 columns on both ends.
  Keep independent backpressure for each observer. Close a stalled observer
  within its bounded queue/deadline without blocking a writer. If writer loss
  would introduce a gap, detach and redraw on reattach. Reuse the render safety
  model for terminal-generated responses and clipboard or other local escape
  effects. Defer adaptive coalescing and diff rendering until a real tmux oracle
  shows exact screen behavior and a measured benefit. Credit Claude Chill and
  the Marmot contributors when publishing the public interface, following the
  source license for any reused code. The archived design in
  `7f7d7bc:docs/phases/terminal-renderer.md` identifies the pinned proxy and its
  MIT notice and distinguishes ordered output from lossy redraw replacement.
- Keep Terminal frame bytes and private key material off application disk, durable
  journals, spools and diagnostics, including on half failures. The candidate
  production route uses volatile native stores and fresh room keys. A future
  durable alternative requires its own reviewed ephemeral inner key exchange,
  independently authenticated role, direction, authority, generation and
  sequence, and tested transactional wire quotas and cleanup. The user's
  approved maximum for such encrypted-only local retention is 24 hours,
  256 MiB of charged wire data per room and 4 GiB per profile. Reclaim expired
  rooms before reopening after restart. The 60-second relay expiry is advisory.
  Tmux app/shell persistence and host swap are separate from this application
  storage guarantee. The release tests must inspect decoded native tables,
  SQLCipher sidecars and daemon/installer output with an ordinary durable
  Command as positive control. Publish counts and categories only.

## Source boundaries and acceptance

| Current source | Reuse and coverage |
| --- | --- |
| `crates/marmish-native/src/terminal_backend{,_os,_paths,_tests}.rs`, `src/cli.rs`, `src/lib.rs`, `tests/terminal_local_tmux.rs` in the local worker candidate | Exact private attach-only worker, bounded path and process checks, fenced I/O, teardown and native tmux reattach. Candidate Linux AMD64 tests include stale generations, real byte transfer, resize, Ctrl-C, and preserved pane state. |
| `crates/marmish-native/src/command_config.rs`, `native_setup.rs`, `cli/handlers.rs` | `TerminalRole` and normalized grant set; make the test-only normalized policy accessor available crate-privately as part of the owner. Current tests cover strict parsing and canonicalization, role requirements, wildcard independence and atomic pruning on execution revoke. No live terminal authorization yet. |
| `crates/marmish-native/src/command_adapter.rs`, `mdk_adapter.rs`, `mdk_adapter_tests.rs` | Current exact Command room authority and route rebuild, persisted acceptance, native event verification and publication gating. Current source has Command/Foundation authority isolation tests. The new carrier and exact Terminal witness need their own tests. |
| `crates/marmish-native/src/daemon.rs`, `ipc.rs`, `identity.rs`, `command_local.rs`, `command_preparation.rs`, `command_cli.rs` | Existing lease, same-UID checks, native dispatch and Command destination preparation. Preserve framing, peer ownership and ordinary dispatch. Current IPC tests check unknown/mixed responses and Unix peer checks. Add Terminal-only socket transfer and teardown tests. |
| `crates/marmish-native/src/stream_runtime.rs`, `stream_session.rs`, `stream_service.rs`, `copy_integration_tests.rs`, `copy_io_abort_tests.rs` | Existing Command-scoped streaming/copy and durable session semantics. Preserve byte-exact and cancellation regressions. Terminal uses a separate volatile owner and does not use the stream journal. |
| `crates/marmish-native/src/native_preflight.rs` and `identity.rs` | Existing SQLCipher key/root and no-follow preflight discipline. The Terminal registry gets a separate key, file, schema and crash tests before exposure. |
| `Cargo.toml`, `Cargo.lock` and `crates/marmish-native/Cargo.toml` | Resolve and qualify the approved upstream MDK mainline cut and the matching transport stack before claiming an unchanged historical transport contract. Record the exact resolved source in validation. |

### First increment gate

Build the normal `marmishd` executable in an isolated target directory before
running the ignored in-library owner test. Set `MARMISH_TEST_DAEMON` to the
canonical absolute path of that same-source `marmishd` and supply the configured
trusted local tmux path. The unit-test harness runs the `#[cfg(test)]` owner as
the parent, validates the supplied daemon path with `CheckedLaunch::new`, and
launches the ordinary binary as a separate child. Child `current_exe()` is the
actual `marmishd` and passes the existing executable-layout checks. The unit
test does not invoke `worker_entry` itself. An explicitly selected native case
fails if either executable is missing. Audit the normal build configuration and
symbols before stripping to verify that the owner or fixture entry does not
appear in either normal executable.

- Assert real-config principal validation and identical unknown/foreign lookup
  results, local effects and charges. Verify Missing has zero worker and tmux
  process launches and Busy changes neither input, geometry nor tmux state.
  A stale socket permits a bounded `-N` inventory, no attach and no new server.
- Use actual unprivileged tmux with a disposable fixture registry and exact worker
  binary. Reattach the same pane and observe a marker and preserved shell state.
  Refuse operator-created or replaced session/server/pane, foreign clients, a
  mismatched marker and unexpected topology without a management mutation.
- Exercise both contender orders with one writer; stale claim after owner restart;
  source retirement during a partial write; grant removal and regrant across
  restart; and ordered resize and input. Verify stale bytes and resize effects
  never pass the fence. Cover all failure stages through managed inventory and
  launch, keeping post-spawn cleanup charged.
- Inject crashes at each registry transition and native preparation boundary.
  Verify wrong-key and schema refusals, quarantine with no signals to unverified
  processes, slot and attachment exhaustion, and lease acquisition refusal while
  slow cleanup still owns its exact child. Check zero leaks outside intentionally
  quarantined fixture state, which the harness removes by exact ownership.
- Require fmt, locked strict Clippy and existing config, identity/profile and
  worker tests. Build normal binaries with no owner module, fixture constructor
  or test accessor. Verify CLI/daemon dispatch and ordinary command behavior stay
  unchanged. Report native Linux AMD64 evidence and leave other platforms scoped
  to their own qualification. Measure first attach, first render, detach, warm
  reattach and at least 30 local native echo samples, plus p50/p95 and build/host
  details. Record sanitized validation and exact code review before integration.

### Later production acceptance

Require deterministic tests for namespace and foreign-slot isolation, an exact
missing attach with zero spawn, two contender races, stale and partial input,
resize/control ordering, queue fullness, deadline expiry, lost confirmation,
replay across daemon restart, unknown workers, grant retirement and cleanup
quarantine. Drive actual unprivileged tmux with disposable local registry and
processes. Prove the old writer cannot introduce a byte after the successor's
first physically committed echo. For the public path use the installed stock CLI
and daemon, disposable keys and a private WSS relay. Exercise a writer, observer,
takeover, default and new sessions, detach/resume, raw/cooked restoration, Unicode,
Ctrl-C, binary edge cases and TTY resize along with ordinary commands before,
during and after. Include relay failure and restart recovery. Require actual
effect and cleanup checks, exact source/build inventory, clean owned resources and
sanitized evidence under `docs/validation/`. Run fmt, locked Clippy with warnings
as errors, relevant existing unit and integration tests, and the final staged
ontology check. Keep core CI to portable state, policy, codec and IPC contracts.
Run the installed, fault, privacy and stress matrix separately on self-hosted
Linux AMD64, Linux ARM64 and macOS ARM64 before making platform support claims.

Benchmark at least 20 private-relay samples per mode for cold Ready, warm
reattach, writer first physical echo and takeover Ready, paired writer/observer
echo, and explicit slow-observer cleanup under writer and ordinary Command
load. Report per-platform p50/p95, frame and relay counts, byte throughput,
CPU/RSS, exact build and tmux versions, sample count and workload. Record local
worker and ordinary Command controls separately, and rerun suspicious changes
against their control on the same host. The archived `7f7d7bc` installed Linux
AMD64 writer evidence in `4fc718a` and `terminal-observer-benchmark.md` at
`7f7d7bc` are historical comparisons. Measure actual TTY/display completion as a
separate endpoint from local frame admission. Keep benchmark thresholds out of
core CI. Include overall caps, measured starvation and cleanup as review gates.
