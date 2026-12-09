# Bounded terminal departure convergence

Beads `marmish-dwt.1`. Review this increment against
`a49975346a97349bf126611e41094f8b87a56495`. It follows [section 2 of the
terminal owner recovery design](terminal-owner-recovery.md) and the
[resumable departure probe](terminal-owner-departure-probe.md). Keep the
owner, typed observations and fixture controls inside the private Linux test
gate. Obtain independent design approval before implementation and review
the exact integrated patch separately.

## Scope

After Control records the exact reap of an attachment, allow the already
resumable departure scheduler to observe a briefly lingering tmux client row.
This is the smallest convergence lane because it uses a charged slot, one
existing probe reservation and the existing owner loop. It needs neither an
open writable PTY during retry nor startup cleanup changes. Launch admission
and monitoring still require their current exact inventory. Recovery remains
strict on nonzero clients. Launch convergence, recovery convergence and its
shared startup deadline, provision revalidation, private registry format 2,
durable retirement, hard-death recovery and public activation are later work.

## Exact attachment and inventory evidence

At successful launch, the existing `ClientProof::of` derives the PID and
PTY from the live, directly owned `Attachment`. `Control::launch` returns that
proof only after `Native::inventory(Client::Worker)` has compared it with the
real tmux row for the witnessed session. Its `Monitor` persists until Control
records the departure, including an I/O install enqueue failure. At
`record_departure`, take that monitor once, preserve its `changed` flag and
the departure event's quarantine flag, and carry the verified client tuple
with the same slot and full persisted `Witness` into the recorded departure.
Compare the whole monitor and event `Slot` snapshots for equality, including
the slot and account IDs, marker, state and complete persisted witness. A
mismatch is an unverified departure. Bind the resulting tuple to that snapshot
and its witnessed native session. A launch that fails before returning its
proof has no monitor or client tuple. This includes a stale launch whose
source or deadline fails the final `live()` check after successful native
inventory. Any nonempty client result in that case remains unverified. A
cancelled or failed install after verified launch still follows its existing
cleanup path, closes the PTY and retains the charge until exact reap and
verified departure or quarantine. The carried tuple is volatile inventory
evidence. It carries no signal, reclaim or PTY authority and is never written
to the registry.

Refactor common native witness validation so the departure path can classify
clients after checking the whole topology. Sync inventory keeps its current
`None` and `Worker` predicates and exact witness requirements. The resumable
path checks credentials, checked socket, directory and nodes around the same
three ordered read-only `tmux -N` commands. Before accepting any client
classification, validate the session and marker, one session/window/pane
topology, creation time, all native IDs, boot, namespace and current server
and pane process identities against the persisted witness. The commands are
sequential samples. Retain the final fresh credential, node and clock checks.
Treat failed or incomplete commands, malformed or extra rows, errors and
witness mismatches as unverified.

Return an explicit private step result with pending, verified empty, and
verified exact lingering cases, with errors for all other outcomes. Verified
empty requires zero bytes of client output from the successful command.
Verified exact lingering requires one strict client row with the witnessed
session ID and the PID and PTY of the formerly verified `ClientProof`. Require
the same complete topology as for verified empty. A row without prior verified
client evidence, a replacement client or topology, different session/PID/PTY,
or more than one row is a hard mismatch and gets no retry. A numeric client PID
in the result only identifies the row in the tmux server's observation. It
cannot override an owned wait result, or authorize PID lookup, signalling,
detach, attach, rollback or another mutation. A client that reuses the exact
PID and PTY after reap can look like the lingering row. This classification
only delays settlement. Attachment charge release still requires a later real,
complete zero-client observation through the existing settlement.

## Bounded scheduling and settlement

- Keep the original deadline of 10 seconds after Control first records exact
  reap. Queued time, all native command work and all retry spacing count. Use
  the existing 10 ms tick and one native step per eligible tick, and keep the
  single owned probe child and the 4,096-byte per-command output bound. Each
  command deadline is the earlier of two seconds after its own start and the
  original departure deadline. Expiry at equality, including when parked,
  wins before launching, consuming output or accepting an observation. Use
  the later of the supplied monotonic instant and fresh monotonic time for
  these decisions, including after final witness checks or persistent work.
- Only verified exact lingering schedules another full observation. Record
  its completion time after final witness and deadline checks. Cap at six
  retries after the first completed observation. Make the retry eligible at
  that completed observation time plus 250 ms. At due-time equality it may
  start if the original deadline is still in the future. Seven completed
  observations consequently span at least 1.5 seconds. Each round obtains
  all three native results afresh and never reuses a prior topology or client
  sample. Check retry budget only after processing a valid outcome, so verified
  empty on round seven succeeds. If the seventh round is still lingering, or
  the next eligible time reaches the original deadline, settle uncertain.
- On an eligible retry, keep the original record's evidence, counters and
  charge. A completed observation has fully reaped its probe child, so release
  its now-empty reservation and append the record to the same bounded waiting
  queue with its next eligible time. Select the first eligible record in queue
  order without head-of-line blocking on sleeping retries. Expire queued records
  wherever they sit in the queue, even behind an active probe or failed reap.
  Retain fair service among due departures and the existing eight charged
  slots. Reservation covers one complete observation and remains charged if
  a failed command's child is still in exact reap custody. The management loop
  sleeps only on its existing normal tick or channel wait. Established PTY
  I/O, registration and Stop continue while a retry is pending. Waiting
  retries still suppress synchronous monitoring. Start for another ready slot
  and Provision return Unavailable via the existing pending-work check once
  earlier authorization, missing, Busy and capacity checks pass.
- Settling verified empty applies the existing changed/quarantine flags and
  persists a required quarantine before releasing the charge. Hard mismatch,
  expiry and exhausted lingering budget use the uncertain-detach settlement.
  Persist quarantine exactly once and retain the attachment charge under its
  existing uncertain policy. A persistence failure remains pending under the
  existing retry discipline. Stop uses the same scheduler and holds registry
  and lease through child custody, all recorded dispositions and close.
  Keep `ECHILD` handling, direct-child-only probe signalling and the existing
  rule that elapsed time proves no child exit. Preserve the initialization and
  shutdown close-before-unlock order.

Keep bounded per-departure counters for observations started, completed and
retries started. Record completion time of the first and last accepted typed
observation, final result and elapsed first-to-last time in private fixture
evidence. A deadline or command error before full validation does not increment
the completed count. Report no elapsed completion interval if fewer than two
observations completed. Retain no paths, client tuple, identifiers or native
output in diagnostic evidence.

## Private fixture controls

Bind each departure barrier to the exact slot and first observation round.
Check both before checking the native step boundary. Clear that barrier when
its observation ends, including expiry, failure or requeue for another round,
whether or not it reached its boundary. The pending barrier can neither park
a different slot nor carry over to a later round. Keep channel disconnection
as the owner's nonblocking release of a parked barrier.

Add a one-shot settlement observation owned by the private Linux test `Scope`.
The live deadline test registers it for one slot. `Control::settle_departure`
takes that slot's observation and uses nonblocking `try_send` from the terminal
settlement path after applying its existing charge and quarantine handling.
The typed event carries the decision reason, the actual monotonic instant used
for that decision and whether the slot remains charged. The expiry branches
pass in the instant that caused expiry, including while a barrier is parked.
Only terminal settlements consume this one-shot observation. A closed or full
observer channel has no effect on settlement or cleanup. Include the new
observer and barrier controls in the normal-binary symbol audit.

## Acceptance

- Exercise one lingering sample and then zero clients on the real private
  tmux topology after exact child reap. Where real detach wins the race, the
  private classification hook may replace an empty, successful `list-clients`
  sample after complete topology validation. Key each injection to its slot
  and round, consume it once, and construct only the one row from the witnessed
  session and stored `ClientProof`. It may neither replace a nonempty result
  nor provide an empty sample. For budget tests, use at most one such injection
  per selected round and exercise the measured spacing. Exercise wrong
  session/PID/PTY, multiple clients, malformed output and absent prior proof
  separately through the strict classifier. Include stale launch after a
  verified row and a monitor/event snapshot mismatch as proofless and
  unverified cases respectively.
  Keep existing complete witness mismatch and native subprocess error tests.
  Test all-lingering exhaustion and verified empty on the seventh round.
  Verify the exact reattach uses the original pane once, or remains unavailable
  on terminal failure, and preserves the install rollback, quarantine flags,
  slot charge, unrelated slots and no additional worker/native mutation.
- Use explicit monotonic instants for exact retry due, one-step-per-tick and
  deadline equality checks. Drive decision-only cases at a bounded scheduler
  seam without running seven native observations on the clock script. Keep
  supplied times strictly ahead of fresh real time for the full scripted case,
  with an assertion before each exact-time step. Live native observations
  assert ordering and lower bounds using real completion times. Verify six
  retries maximum, a 250 ms minimum from
  preceding completion, the original deadline across rotation, and expiration
  of a record behind a sleeping retry. Verify a second due departure can make
  progress while the first waits, and that a failed owned probe still prevents
  another native launch while queued budgets elapse. Exercise registration,
  established byte-preserving PTY I/O, Stop pending and lease custody during a
  retry, with existing management error precedence.
- Address the [previous review's live deadline timing margin](../reviews/terminal-owner-departure.md)
  in the already-parked real probe test. Preserve the live two-second command
  cap and ten-second departure deadline. Use the new one-shot settlement
  observation to confirm command-deadline expiry and retained charge while
  exact probe reap is deliberately paused. Assert the decision time is at or
  after the original command deadline and no next command launched. At
  settlement, assert the scoped barrier was cleared by the owner. Drop its
  pause guard in this expiry test without invoking the three-second successful
  pause-release assertion, which remains in the successful progress tests.
  Use separate five-second harness windows after the command deadline and
  after explicitly releasing the reap pause. Assert exact child reaping in the
  second window, with the guard releasing custody pauses on failure. Retain
  durable quarantine, no reattach and orderly Stop assertions.
- Run the private owner and ordinary same-source worker tmux tests on
  unprivileged Linux. Record sanitized attempt counts, spacing, outcomes, PTY,
  registration and Stop timings. Run strict locked Clippy with and without
  `installed-checks`, scoped formatting, ordinary daemon and worker symbol
  checks for the private path, and the staged ontology check.
