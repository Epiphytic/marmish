# Bounded terminal launch convergence

Beads `marmish-dwt.1`. Review against
`b8a1c9ae3c8ce4b6f9896df69253bd138956a930` and [the parent recovery
design](terminal-owner-recovery.md#2-reconcile-inventory-and-make-retirement-resumable).
The owner already retains native custody and closes the registry before
releasing the lease. Its [resumable departure probe](terminal-owner-departure-probe.md)
and [departure convergence](terminal-owner-convergence.md) qualify exact reap,
bounded observation of one known lingering row and settlement on verified
empty. Post-launch inventory is still synchronous and requires an immediate
match. Startup recovery remains strict on nonempty inventory.

Implement only the post-launch convergence lane. It can reuse the existing
read-only probe and has one directly owned candidate with an exact PID and PTY.
Startup convergence has to interpret unattributed rows and coordinate an
overall recovery budget across slots. Keep all additions inside the existing
private Linux test gate. This phase ends before startup convergence, shared
startup deadlines, provision revalidation, durable retirement, registry
version changes, hard-death fixtures and any user-facing activation.

## Candidate and evidence

Keep authenticated admission checks and their precedence, the initial
strict empty inventory, capacity charging and the bounded checked worker
launch. Compute the existing absolute deadline once at admission, as the
earlier of the request deadline and admission time plus ten seconds. Hold at
most one pending post-launch candidate on Control. It owns the original
request and response sender, exact full slot snapshot, charged attachment and
the volatile PID and PTY derived from the directly owned worker. This
candidate creates no monitor and has no I/O install entry. Keep the PTY
private and unwritable by callers while verification is pending. One
admission spawns at most one worker.

Share the resumable read-only portions of the departure probe with launch.
Each fresh round advances the same ordered, bounded `tmux -N`
list-sessions, list-panes and list-clients observations through the single
native probe reservation. Keep credentials and checked socket and directory
nodes current. Check the complete persisted witness and topology, including
session and marker, creation time, all native IDs, boot and namespace, server
and pane process tuples, and the original nodes. These are sequential
observations. Retain the final fresh credential, node and clock checks before
returning a classified result. Match the full slot snapshot against Control's
authoritative row. Preserve the departure lane's accepted results, exact
witness handling, decision timestamps and settlement policy.

For launch, return pending steps, a fully verified empty observation, or a
fully verified exact attached observation. Empty means zero bytes from the
successful client command after all other checks pass. Exact means one
strict client row in the witnessed session with both the PID and PTY derived
from this owned attachment. Additional, malformed or different rows,
replacement evidence, uncertain or failed commands, and command timeouts
are terminal failures. A PID read from inventory only identifies a row.
Use the original child handle for liveness, custody and exact reap.
A missing or waitable worker cannot produce an accepted observation.

## Scheduling and installation

- Count the first full observation and at most six retries. Retry only a
  fully verified empty result and schedule each retry at least 250 ms from
  the actual completion of the preceding observation. The absolute launch
  deadline includes the launch handshake, native work and time queued for a
  probe. A retry due at or beyond the absolute deadline cannot start. Use a
  fresh monotonic time at admission to a step and final acceptance. Expiry at
  equality fails closed. Cap each command at the earlier of two seconds
  after that command starts and the launch deadline. Retain the 4,096-byte
  output cap.
- Advance at most one bounded native probe step per 10 ms eligible tick.
  Tag the single native reservation and any spawned probe child with its
  owner, either launch admission or recorded departure, and the precise
  slot and round. Retain the tag when a failed or aborted child needs
  reaping. Only the matching owner may inspect its child deadline, park its
  step, advance it, release it or route a failed child to reap. The
  departure scheduler may still age queued records and settle their own
  deadlines while launch has the reservation. It must never read a launch
  child as its departure child or use a generic pending bit to reap it.
  Route all failed-child reap through the shared scheduler using the owned
  child handle and original tag before new native work. A completed empty
  round releases its reservation during retry spacing. Service due
  departures before reserving again for launch.
- Count the candidate in `Control::probe_pending()` from acquisition after
  checked launch through final settlement, including retry spacing and
  fixture pauses with no native reservation. This suppresses synchronous
  `check_active` and gates Start, Provision and Ready through their existing
  checks. Preserve denial, absent, Busy and capacity results where they
  precede the native gate. Keep source registration and established I/O
  responsive. Stop, source cancellation and expiry can settle without
  acquiring a reservation.
- Stop and shutdown must take the candidate exactly once, abort only its
  owned in-flight observation, move its attachment to `retiring` with
  original evidence, and attempt the single nonblocking Stale reply before
  evaluating any shutdown exit condition. A disconnected receiver does
  not change cleanup. The keeper holds registry and lease throughout
  candidate settlement, exact probe and worker reaps, and recorded
  departure or quarantine. The loop exits only after this custody is
  resolved and existing I/O producers and cleanup have drained. Preserve
  registry close before lease release.
- Recheck the exact authenticated source, Stop, original deadline, full
  slot snapshot and owned worker before each probe step and upon consuming
  a completed observation. Only the exact attached result with every
  final check current may create a verified monitor and proceed to
  `Io::Install`. Preserve the I/O actor's independent source and Stop
  fences, exact owned-worker liveness check, original deadline, vacant
  slot and nonblocking claim delivery. Failed delivery uses existing
  rollback. Failed enqueue retains the accepted monitor for departure.
- Track the number of complete observations and retries and monotonic elapsed
  first-to-last observation time in private bounded evidence. Distinguish an
  incomplete terminal round from a completed empty one. Record settlement
  once with the existing attachment charge semantics. Keep native tuples,
  command rows and PTY contents out of diagnostics.

## Terminal dispositions

Evaluate in the following order whenever a candidate would advance or
settle. Use the existing private Stale and Unavailable errors. The reply
describes admission. A quarantine request below is attached to retirement.
An uncertain departure can still require quarantine independently of the
launch reply.

| First applicable result | Reply and disposition | Required case |
| --- | --- | --- |
| Source no longer current or Stop set | Stale. No launch quarantine request. | `launch_convergence_source_and_stop_drain` |
| Fresh clock at or beyond original deadline, including a command deadline equal to it | Stale. No launch quarantine request. | `launch_convergence_original_deadline` |
| Full authoritative slot differs or is unavailable | Unavailable. Request quarantine for the original snapshot only, subject to the exact-snapshot custody rule below. | `launch_convergence_slot_changed` |
| Original owned worker exited or its liveness cannot be established | Unavailable. Request quarantine for the original snapshot. | `launch_convergence_worker_exit` |
| Hard native failure, including a shorter per-command timeout | Unavailable. Request quarantine for the original snapshot. | `launch_convergence_hard_native_failure` |
| Verified empty on round seven | Unavailable. Request quarantine for the original snapshot. | `launch_convergence_seventh_empty` |
| Verified empty before round seven and the next due time is at or beyond the original deadline, while the clock is still before it | Unavailable immediately. Request quarantine for the original snapshot. Even a caller-supplied short request deadline can exhaust the budget this way. | `launch_convergence_retry_cannot_fit` |

A failed candidate has no monitor. Always close the PTY and retire through
the original owned child. Release no charge on launch inventory. Before
native reconciliation or any durable state change for a proofless
candidate's departure, require the complete original slot snapshot to
still match the authoritative row. The current registry transition checks
fewer fields, so it cannot stand in for this check. Keep the comparison and
transition in the serialized owner turn. If the row changed or the check
failed, hold the exact charge and unresolved retirement for keeper retry,
without probing or rewriting a different row. In the changed-snapshot
fixture, verify the hold and unchanged replacement, then restore the
original exact row to let cleanup finish. A verified zero-client
observation is required for charge release. A quarantine write can remain
pending, so separately assert durable state once cleanup settles.

## Qualification and approval

Use the existing private unprivileged Linux tmux harness, disposable
profiles and the ordinary same-source worker binary. Establish a direct
exact-match baseline. For convergence tests, provide private fixture-only
control bound to a single candidate's slot, admission instance and selected
rounds. It may model absence by suppressing a genuine exact row only after
the real native checks and classification complete. A genuinely empty
result already qualifies. The seam cannot mask a native failure or mismatch
or simulate an attached row. Fresh native probes must run each round. Show
one case with exact acceptance after a short absence, another with exact
acceptance on round seven and another with exhaustion at seven. Count rounds
and retries and verify the real first-to-last duration is at least 1.5
seconds in both seven-round cases. Assert one launch and no writable install
until exact acceptance. Separately cover malformed, extra, wrong session,
PID or PTY, changed topology or nodes, and failed/timed-out commands as hard
failures with no absence retry. Use fixtures or focused deterministic tests
where actual tmux cannot safely emit the bad sample.

Exercise the disposition cases in the table. Check each reply, absence of
a monitor or install, original attachment charge and exact retirement.
Where requested, verify durable quarantine separately. Use a scoped
test-only monotonic clock seam that cannot extend the real deadline. For
original expiry, cover equality before a retry, during a pending step and
at final acceptance, including coincidence with a worker or native failure.
For an unschedulable retry, hold the clock before expiry and cover both
equality and later due times. Preserve the stale-after-verified-launch
regression with a candidate-scoped pause that yields to the owner loop.

Adapt `existing_owner_native_cancellation_retains_spawned_worker` to a
candidate-scoped nonblocking pause. Confirm the second Start returns Busy
while the first candidate remains charged. Then retire the first source,
confirm Stale, and keep Busy until exact reap and verified departure.
Remove the old assertion that the second request cannot receive a reply
while the management loop is blocked. Also exercise a vanished claim
receiver, unauthorized requests and the existing changed monitor
snapshot regression when adapting test callers to split admission.

During retry spacing prove that `probe_pending()` suppresses synchronous
monitor inventory while registration and established I/O continue. Check
the same admission precedence and finite Unavailable during a held
reservation. While a launch child is held, show departure deadline aging
without inspecting or reaping the launch child. After a release or exact
reap, show departure priority at the next free reservation. For Stop in a
gap and with a child in flight, verify the pending reply and transfer to
`retiring`, preserve custody and the profile lease while exact reap is
parked, and confirm shutdown completes only on the established cleanup
path after release.

Independent approval of this plan is the prerequisite for source changes.
Run focused private terminal and prior departure and cleanup regressions
with the real tmux harness. Keep the existing ordinary-build surface audit
and strict lint checks in ordinary and installed-checks configurations.
Check the staged ontology and record sanitized validation. Submit the exact
integrated increment for independent code review. Qualification is local and
requires no relay, network, elevated privileges or public fixture activation.
