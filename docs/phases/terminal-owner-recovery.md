# Terminal owner recovery before activation

Beads `marmish-dwt.1`. Review this plan against `b46adb2` before implementation.
It addresses the follow-ups in the [independent proof review](../reviews/terminal-owner-integration.md)
and keeps the [existing-session owner](terminal-owner-integration.md) inside
Linux test builds. Keep the ordinary worker entry, Wire/IPC, CLI, session
creation and installer behavior out of this phase. Use the normal same-source
`marmishd` worker and trusted local tmux for qualification.

## 1. Bound process cleanup and close under the lease

`Control::admit` and the failed I/O install enqueue in `Control::start` call the
same unbounded `reap` loop. `Native::run` also loops on `Child::wait` after a
probe fails. Keep post-spawn custody with the owner after every error, including
malformed output, cancellation and full or disconnected I/O queues. Reserve a
bounded ledger entry before each spawn. On a failed launch or probe, close its
descriptors, transfer the exact `Attachment` or `Child` to that reservation,
and return the request result without waiting for cleanup. Pre-spawn errors
release their reservation. Use the existing eight attachment charges and a
separate fixed one-probe charge. While a failed probe holds its charge, defer
further native management and return Unavailable for new management requests.
An established target's nonblocking PTY effects still run on the I/O actor.

Service the control ledger with fair, bounded steps between management turns
and during shutdown. Use the native tick as the per-pass reap budget and back
off persistent errors. Keep a slot charged through exact reap and positive
departure inventory. Carry pending charges, the registry and the actual lease
into the shutdown keeper beyond the existing five-second observation window.
Return pending while ownership is unresolved. Deadlines bound an operation's
wait for cleanup, including inventory subprocesses, rather than discarding a
child or declaring it reaped. The keeper can continue indefinitely for an
unresolved owned child. Keep control-ledger and I/O-ledger communication
bounded; keep departure events in owner custody even if a queue is full.

Use the already-owned child and the existing verified group contract. Preserve
raw wait-error categories inside the private path so `ECHILD` and an owned
child's pending status remain distinct. After ownership loss, stop PID and
process-group signals and keep the slot unavailable. Positive termination and
ownership evidence is required before releasing custody or reporting a clean
Stop. A numeric PID recovered from SQL, tmux or `/proc` is inventory evidence
only. For failed read-only probe children, signal only the exact directly owned
child while its wait reservation is proven. Exercise errors without sharing a
real wait handle across threads or sending signals based on a supplied PID.

Finish initialization cleanup before sending any constructor reply. On
successful initialization, finish recovery and settle its temporary child and
fixture custody before replying Ready; the running Control continues to hold the
registry and lease. On error or unwind, retain the reply sender outside the
recovery invocation. Stop and join the initialization I/O actor, settle owned
children and pending registry transitions, close the SQLCipher registry, and
drop `ProfileLease` before sending the failure or closing the reply channel.
Apply the same close-before-unlock order on normal Stop and every startup error
path after acquisition. `Control` currently declares the lease ahead of the
registry, and dropping the lease explicitly unlocks the profile. Retain the
connection and lease on a failed close and retry with bounded passes in the
keeper. A failure with unresolved custody remains unready and sends no
completion reply. Field drop order is the fallback during unwind. Preserve the
normal binary's worker API and audit its symbols alongside the owner build.

## 2. Reconcile inventory and make retirement resumable

`Native::inventory` currently gives the same Unavailable result for missing or
stale tmux client rows and mismatched ownership. Separate these outcomes after
validating the socket, directory, session, marker, server, pane and all native
IDs against the complete witness. An unexpected, malformed or replaced topology,
unknown command failure or mismatch stays fail-closed. Permit bounded retries of
read-only, no-start inventory for these client convergence cases only:

- After launch, the exact worker's row is briefly absent. Require a still-live
  owned worker, current authorization and ultimately one exact session/PID/PTY
  row before writable installation. Additional or different clients fail closed.
- After reap, the one previously verified client row lingers. Keep the charge
  until the same fully verified session reports zero clients. If prior ownership
  proof was never obtained, treat any client row as unattributed.
- During recovery, an exact intact session may transiently show one unattributed
  client with the expected session ID. Observe read-only and wait for zero.
  A surviving or extra client remains unavailable. Take no attach, kill or
  reclaim action while that observation is unresolved.

Use monotonic deadlines. Launch uses its existing request/native deadline.
Departure starts a fresh 10-second budget when Control first records the exact
reap event, regardless of the original attach time. Recovery gives a slot up
to 10 seconds starting with its first scheduled inventory and has a shared
60-second budget starting with the recovery pass. Each slot uses the earlier
deadline. If the shared startup budget expires with unexamined or unresolved
work, fail initialization through the cleanup path. Do not quarantine rows
solely because the shared deadline elapsed.

Retry a recognized convergence case at most six times after its first complete
observation. Space retries at least 250 ms from the preceding completed
observation. Seven observations therefore span at least 1.5 seconds unless the
existing operation or the shared recovery deadline expires first. The minimum
spacing allows for the roughly 101 ms verified detach in the
[private owner qualification](../validation/terminal-owner-integration.md).
Record the exact attempt/retry counts and elapsed first-to-last observation
time for each outcome. Each native subprocess also remains capped at the
earlier of two seconds and the operation deadline. A repeat never resets a
deadline. Immediate hard mismatches stay fail-closed. A terminal error or a
resolved convergence-budget exhaustion follows the existing quarantine policy.

Keep departure inventory as resumable state on Control's ledger. Advance at
most one bounded probe step per native tick, polling or consuming bounded
output from an owned child and processing other control work between steps.
Do not sleep for the retry interval or wait for a full inventory/probe on the
management thread. Fairly schedule due departures, preserve their evidence and
charges, and service Stop and other-slot management while a departure waits. A
request that needs the occupied native probe charge gets a finite Unavailable
reply. Use the same bounded steps during startup recovery and the keeper. The I/O
actor continues servicing established targets. Carry the relevant client
witness from launch to departure as observation evidence only. Fixture
provisioning must commit `Provisioned`, then re-inventory against that exact
witness and verify source/Stop before transitioning to `Ready`. A provisioned
row interrupted by cancellation remains unavailable until recovery revalidates
it. Do not launch a second fixture server for that row.

`remove_retired` currently checks the directory inode, removes the socket and
directory, then Control separately deletes the retiring row. An already removed
directory fails the next recovery. Add monotonic durable retirement progress for
the private registry, retaining the original slot and complete ownership
witness. Use private registry user_version 2 with explicit retirement phases
and bounded checkpoint data. Retain the existing encrypted profile/account/UID
binding and strict witness decoder. The old version 1 is private experimental
fixture state; the format-2 opener refuses version 1 and other unknown
formats before recovery or native operations. Preserve existing database bytes on
version refusal. No conversion or deletion of pre-existing state is required.
Qualify both refusal directions with exact-format fixtures, fresh
format-2 reopen, binding and key mismatch, and malformed checkpoint handling. Record
kill dispatch intent before the one verified `kill-session` attempt. An
interruption after that intent can prove disappearance or quarantine the slot;
it cannot repeat a possibly issued kill. A crash between intent and submission
can consequently leave an intact session quarantined and still charged.
Quarantine remains a charged state with no release transition during this
private phase, including against the four-slot per-account limit. Before
activation, require separately reviewed operator recovery that verifies
ownership, native departure and state before releasing a quarantined slot.

Commit a filesystem cleanup checkpoint only after exact process and client
custody is resolved and the one-session, `exit-empty on` fixture server is
positively gone. Require the original server PID/start tuple to be absent and
the verified socket to refuse new connections without starting a server, or
to be absent under the verified slot directory. An alive server reporting zero
sessions, a connectable socket, unknown probe result or changed node leaves the
slot unavailable. Verify the checked root and `t` parent, recorded slot
directory and original socket or its expected absence. Store the checked parent identity with this checkpoint.
Reopening a checkpoint may remove the original disconnected socket if present
and the original empty directory if present. A no-follow lookup of a missing
entry in the same still-verified parent is successful progress. Use checked
directory handles and relative lookups/removals; compare before mutation and
accept only the expected names and nodes. Revalidate on restart, sync the slot
directory after socket removal and the parent after directory removal, then
delete the exact checkpointed row. Missing or replaced evidence before the
checkpoint, replacement nodes, extra contents, or unproven process departure
keep the row unavailable. Never recursively delete. This path covers the
private profile's cooperative ownership model and grants no sandbox against
another process running as the same UID.

## Fresh-process interruption fixture

Re-execute the same built native test binary via `std::env::current_exe()`,
passing `--exact terminal_backend::existing_owner::tests::existing_owner_recovery_subprocess
--test-threads=1`. Add that exact entry as a Linux test-only function. The
private supervisor role enables Linux child-subreaper mode before starting
fixtures. The driver retains its exact `Child` handle. The supervisor starts
the owner and recovery roles by re-executing the same exact fixture entry and
keeps their exact handles, with one private phase/role marker and inherited
control pipes. With all fixture inputs absent the test returns cleanly under
ordinary or bulk selection. Partial, malformed or unexpected inputs fail a
selected fixture before opening the profile; no fallback to ambient state.
Use an owned 0700 root, validated checked tmux and ordinary same-source worker
paths, disposable identities, closed unused pipe ends and a clean child
environment. The pipes communicate bounded, typed stage tokens. Credentials
stay in file storage and do not enter arguments, environment or logs.

The supervisor itself owns the independent tmux server through
`FixtureServers` and retains the root and server children across owner exits.
It provisions each hard-death case's baseline before handing the profile lease
to the owner child. The child opens the real registry and takes the same
production-shaped test path through the selected boundary. The hook parks
after sending its typed boundary token and before the next side effect.
For each crash case the supervisor sends SIGKILL through the exact owner
child handle, waits for status signal 9, and starts a separate recovery child
with a fresh lease over the same on-disk files. Neither dropping an Owner in
the original process nor a graceful exit substitutes for a hard-death case.
Use bounded channel and child-join waits (10 seconds for a parked boundary,
90 seconds for a recovery child including startup and cleanup) with one
owned cleanup pass on assertion, timeout or early exit.

Include process death after Stop has returned pending while the keeper holds a
real attachment. That detached thread also dies with the process. Start the
recovery owner immediately after confirming hard death without first waiting
for the worker's client to disappear. The supervisor observes the former
worker's client hang up and confirms exact exit or reaps the adopted worker
through supervisor custody. Require a verified zero-client observation before
the same pane becomes available. If hangup wins the race before the first
recovery observation, exercise the ordering separately with one bounded,
typed lingering observation injected only after real topology validation. The supervisor reaps its owned fixture descendants and tmux
server on every path, while test assertions run before destructive fixture
cleanup. Prepared rows may remain quarantined beside a live test-owned
server until this final cleanup. No test signals a PID recovered from tmux,
SQL or `/proc`; those observations only qualify inventory.

## Qualification and review

Use one-shot private hooks at typed observation, I/O enqueue, reap, close and
checkpoint boundaries. Keep the normal parser, authorization, deadlines, native
process and lease in the test path. Synthesize an absent or lingering row only
after real topology validation; recover against a real independent tmux server.
An injected wait failure must suppress the claimed wait operation without
manufacturing a successful reap or releasing the real child. Use owned test
process handles for interruptions and exact fixture custody for cleanup.

- With actual unprivileged tmux, delay post-launch visibility and post-reap
  disappearance past the historical detach timing and the first retry, then
  verify admission or reattach exactly once. Exercise healthy convergence,
  exhaustion, hard marker/identity changes and a retained foreign client
  without native management effects. Assert spacing and attempt limits, busy
  state for the affected slot, and progress for Stop and successful registration for another slot while a
  departure probe is parked. Interrupt fixture
  provisioning after the witness commit to assert no premature Ready.
- Delay cleanup of a tracked launch failure and an undeliverable I/O install.
  Verify contenders stay Busy, I/O continues for another admitted slot, charges
  remain bounded, and Stop retains the profile lease. Do the equivalent for a
  probe failure and deterministic wait-ownership errors. Verify actual reap
  after removing recoverable faults and zero owned fixtures after cleanup.
- Kill the owner process before and after dispatch intent, after the one
  dispatch returns but before the filesystem checkpoint, after that checkpoint,
  and after socket unlink and directory removal before row deletion. Reopen
  from a fresh process and repeat the recovery read. Confirm idempotent release,
  retained replacements/extras, and no repeated kill under ambiguous dispatch.
  Prove live zero-session or replaced-server evidence still fails closed.
- Gate on a deterministic contender acquiring only after a close witness on
  normal exit and injected unwind or failure. While failure cleanup or an
  injected close failure is parked, the contender stays `profile_in_use`
  and the constructor has no reply. After release, require a completed close
  and unlock before accepting the failed constructor reply. A contender that
  starts immediately on receipt acquires on its first attempt. For success,
  prove the recovery cleanup witness precedes Ready and the running owner
  still holds the registry and lease. Run the existing owner,
  worker, config and identity tests, scoped fmt and strict locked Clippy for
  default and `installed-checks`. Audit the normal binaries and staged ontology.
  Publish sanitized Linux AMD64 run counts and timing for attach, verified
  detach, recovery and pending Stop, including attempt/retry counts and elapsed
  convergence windows for both settled and quarantined cases. Obtain independent approval of
  each increment's design and exact code before any activation work.
