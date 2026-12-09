# Resumable terminal-owner departure probes

Beads `marmish-dwt.1`. Review this slice against
`717c692789b4f4340332cfb67eac64f3933724c2`. It is the first increment of
[section 2 of the terminal-owner recovery design](terminal-owner-recovery.md).
Keep the owner and its test controls in private Linux test builds. Preserve the
ordinary daemon, worker and external interfaces.

## Departure state and deadlines

At this revision, `Control::advance_cleanup` drains the attachment reap
events and calls `Control::departed` synchronously. That calls
`Native::inventory`, whose three subprocesses can each wait up to two seconds.
`Owner::adapter` can return Pending after five seconds. Even a departure
that eventually succeeds can run past a caller's registration observation
window.

Record a departure on Control when it first drains the event from the I/O
channel or observes that its own retiring attachment has been reaped. At that
point take the monitor for the slot, preserve its changed flag and the event's
quarantine decision, and set the departure deadline to the recorded monotonic
time plus the existing 10-second native budget. Time spent queued counts.
Keep the slot charged and retain its full persisted witness throughout.
The existing eight attachment charges bound the queue, active observation
and pending persistent settlement together. An event cannot generate two
settlements. Keep the existing one-child native probe reservation.

Service departures in order of arrival and advance at most one native
departure step per existing 10 ms tick. Use a monotonic next-step time so
successive management messages cannot accelerate probe polling. A ready
departure takes the reservation for its entire observation, including a held
state without a child between subcommands. Complete or expire that observation
before selecting the next. At deadline equality, expire a queued departure
without launching its first command. For an active departure, a command or
observation deadline closes any owned output and continues exact reap. Both
queued and active expiration enter the uncertain-detach quarantine path exactly
once. Keep each expired slot charged and persist its quarantine through the
existing retry path. While reap remains unresolved, keep the failed child's
charge and probe reservation. Continue checking queued deadlines and pending
persistent settlement without launching native work. All departures queued
behind a permanently unresolved reap can expire and remain quarantined, up to
seven other charged slots. Neither a deadline nor a channel closure proves
process exit.

Apply the existing departure outcomes exactly once. A fully witnessed
zero-client result permits release of the attachment charge, with the existing
required quarantine update first if either captured flag is set. On any
unverified result, use the uncertain-detach quarantine path and keep its
charge for the lifetime of the owner. A failed database update stays in the
existing pending-quarantine retry path and keeps its charge. Stop uses the
same scheduler to settle recorded departures. The aggregate pending-work check
used by `probe_pending()`, startup Ready and the shutdown exit test must include
queued departures, the active reservation with or without a child, and
unfinished settlement. Keep the section 1 order for owned children, I/O join,
registry close, lease unlock and completed Stop.

## Native probe steps and ownership

Reuse the single-child custody in `Native::run` and `Native::reap_probe`.
Separate start, bounded advance and deferred reap so the synchronous native
callers can still drive a command to completion and the departure path can
advance one step at a time. Represent the active command and failed child
under the same reservation. Move the exact child handle into that reservation
as soon as spawn returns. Use only the checked tmux program with the
existing sanitized environment and exact private socket. Read-only departure
inventory uses the existing `-N` commands for sessions, panes and clients.
Keep the existing fixed arguments and output format.

Make the owned stdout pipe nonblocking. In a native tick a stage does one
bounded action, such as launching the next fixed command, reading one bounded
chunk, checking exit once with `try_wait`, or advancing failed-child reap.
Keep at most 4,096 output bytes per command. Completion requires both EOF
and a successful exact child exit status. Retry an interrupted or
would-block read on a later tick. Treat excess output, another read error,
a nonzero process exit or a missing required witness as an unverified
observation. Each command's deadline is the earlier of two seconds after
its own start and the fixed departure deadline. Check applicable deadlines
before consulting a fixture barrier on every scheduler turn, including the
turns that see the barrier parked. Control never waits in `poll_fds` or sleeps
for subprocess progress. Pass the scheduler's monotonic `Instant` explicitly
to deadline checks and the bounded step. The live owner passes real time and
the scheduler fixture can drive an explicit sequence of instants. Exact
`try_wait` and `Reap` use real process operations and real monotonic time for
reap backoff. Preserve sticky `ECHILD` handling and direct-child signal
restriction for failed probes.

Use the same strict parsers and witness construction as the synchronous
`Native::inventory`. Recheck the root and credentials and compare the
checked directory and socket to the persisted witness before each command.
After the final read, recheck those nodes and obtain fresh server and pane
process identities. Validate the collected session and pane topology,
marker and native IDs against the complete witness and check the deadline.
This preserves the existing three-command observation contract. Tmux can
change between command responses, so the responses are sequential samples.
Settle only on the complete matching persisted witness and zero client rows.
A missing persisted witness, nonempty client output, replacement, malformed
response, unexpected status or other mismatch is unverified in this increment.
Treat process identities
from topology as observations only. Reuse the normal worker and subprocess
cleanup through their exact handles.

## Management during a departure

Interleave Control's registration and request handling with eligible native
ticks. Once Control records a departure, suppress synchronous native monitor
and management operations while a departure is queued or active, including
pauses between its subcommands. This temporarily defers monitor checks for
other live slots as well. A sequence of departures can defer those checks
for longer than one observation.

For Start, preserve source and sequence rejection, selection and authorized
slot lookup, then check a missing slot, Busy, capacity and finally
Unavailable in that order. Start for a charged slot receives Busy even while
the scheduler holds the native probe. Check the source fence and existing
account authorization for Provision before returning Unavailable, and return
it before preparing a row or creating native resources. An otherwise
eligible Start or Provision receives Unavailable while native work is
reserved or queued. Register uses the existing bounded channel and reply
handling. Established PTY effects continue on the I/O actor.

The existing synchronous monitor inventory can still take up to six seconds,
and synchronous admission can use its existing 10-second budget, if either
started before Control recorded the departure. Leave the five-second
registration observation window in place. The guarantee is management
progress while the departure scheduler owns the native work. This increment
does not establish a global registration latency bound. The later work covers
resumable startup and other inventory paths, client-row convergence and
spacing, provision revalidation, private registry format 2, durable
retirement and hard-death qualification.

## Acceptance

- Park the successful progress tests at an instance-local one-shot barrier
  after the first real tmux command reaches EOF and is reaped, before the
  second command starts. The reservation remains held. The barrier poll
  returns Pending immediately and the original 10-second deadline keeps
  running. Assert at least six seconds remain when the barrier is reached.
  Bound all parked assertions and release to three seconds from the barrier
  signal. Use a test-owned guard to release it on assertion, timeout or early
  exit. The remaining native observation must still fit the fixed deadline.
- While parked, register a granted source for another account, run a
  byte-checked PTY write and read on a separately established slot, and
  assert Busy for the departed slot. An eligible Start for another known
  slot or Provision receives Unavailable. Verify no second native probe,
  additional worker or new provisioned row. After release, require exact
  reap, verified zero clients and exactly one reattach to the original pane.
- In a separate between-command case, call Stop with a 100 ms observation.
  Require Pending and `profile_in_use` on a fresh contender within the same
  parked budget. Release the barrier, require the
  keeper to settle before clean Stop, then acquire the lease immediately and
  verify the successor can use the same pane. Run existing initialization
  error and unwind cases to cover the shared custody refactor.
- Add a separate live-deadline fixture barrier immediately after a real tmux
  child has entered custody and before output or exit is consumed. Leave the
  barrier parked through the real two-second command cap. Require the owner
  to record an unverified result, keep the slot charged, persist quarantine
  and reap the exact probe without any subsequent inventory command. Check
  that neither release nor reattach becomes available. Release the guard
  after observing expiry or on failure. Keep the real command and departure
  deadlines in all barrier tests.
- Exercise schedule and deadline state deterministically with two charged
  departures and explicit scheduler instants. Check FIFO selection,
  the original deadline on each event, no second probe while one child is
  held, no more than one eligible native step per tick through successive
  management turns, and queued expiration at deadline equality. Assert zero
  launches for the expired event, one durable quarantine settlement and
  retained charge even while the first child's reap is unresolved. A later
  tick must leave the expired event settled and charged.
- Exercise the bounded command step with a real direct fixture child. A
  private Linux `cfg(test)` entry point in the probe test module constructs
  the checked local `/bin/sh` command from four fixed cases, clears its
  environment and gives it no access to profile or network state through
  inherited descriptors. Use a shell builtin `printf` for exactly 4,096
  and 4,097 bytes, the builtin `exit 7` for failure, and a builtin `read`
  on a fixture-owned stdin pipe with its writer retained for an unfinished
  process. Own the exact child and close the writer during fixture cleanup.
  Pass the child and its stdout into the same bounded command-step state
  machine. The live owner can only construct commands through the existing
  checked `Native::command` tmux path. The fixture passes the exact output
  bound only after real EOF and exit, rejects the over-bound output and
  nonzero exit, and verifies timeout closes output and preserves custody
  until real reap. It cannot inject a successful wait.
- Change a local fixture witness at a fixture-owned boundary before the
  command that observes the changed marker or topology. Separately replace
  the fixture node after one native step and before the next. Require an
  unverified result and quarantine, with no attach or mutable tmux command
  issued by the owner for that slot.
- Run the existing private owner tests and ordinary worker tmux integration
  on unprivileged Linux with the same-source worker. Record local probe
  steps, completed observations, registration latency, verified detach and
  pending Stop timings. Run strict locked Clippy with and without
  `installed-checks`, scoped formatting, the normal-binary symbol audit and
  the staged ontology check. Keep identities, paths and raw native output out
  of validation evidence. Obtain independent approval of this design and the
  eventual exact integrated patch.
