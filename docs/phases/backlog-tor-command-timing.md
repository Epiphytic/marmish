# Tor finite command timing

Design for Beads `marmish-7nw.3.5`, independently approved by `agy` in
session `129822f2-14dc-4005-b6f0-20027de7f2e7`.
Characterize the current native finite-command path. The
[existing route timing evidence](../validation/v0.2/native-onion-timeouts.md)
covers connection setup with inert transport tests. It does not measure
finite-command completion through Arti.

## Scope and current contract

This phase adds test instrumentation and evidence only. It has no new
configuration fields, invocation flags, defaults, wire or local IPC
messages, on-disk formats, exit codes, or runtime fallback. Existing
profiles load unchanged under all route modes. Streaming, interactive
sessions, release qualification and server execution policy are outside
this phase.

| Boundary | Current implementation |
| --- | --- |
| Transport | `transport.rs` uses up to 120 seconds for Arti bootstrap and a separate per-endpoint connect budget. Direct uses a shared 15-second TCP/TLS/WebSocket budget. Tor gets up to 120 seconds for the Arti stream and 15 seconds for TLS/WebSocket. The owner can impose an earlier absolute deadline. |
| Service and room readiness | `cli.rs::command_socket` has a 300-second outer budget for the authenticated daemon to leave activation. `command_cli.rs::Context::prepare` then polls `CommandPrepare` against a separate 15-second default-room or 60-second fresh-room budget. |
| Local command IPC | `ipc.rs::command_request` has a 15-second absolute connect/authenticate/write/read limit per exchange. `Context::call` also caps every exchange at its caller's absolute deadline. The remote engine runs independently of a local IPC call. |
| Submit and observe | `cli.rs::Args::wait_seconds` accepts integer seconds from 1 through 86,400 inclusive, defaults to 180 and applies to finite submit and wait/output. It has no profile-setting precedence. For Submit the same budget covers queueing, authenticated acknowledgement and observation after room preparation. A separate wait/output invocation starts a new observation budget against the same handle. |
| Status and cancel | `Context::read_operation_inner` uses a 180-second outer budget with a single request ID per call. It polls the same request, individually bounded by IPC and the remaining outer time. |
| Retention and enforcement | `command_config.rs::RawLimits` defaults payload retention to one day (configurable from 1 second through 7 days) and keeps tombstones for two days. Payload availability also depends on existing quotas, delivery/consumption and authorization. The characterization promises retrieval only inside its bounded test window. Server policy, execution limits, cancellation and cleanup stay authoritative. |

## Fixture and clocks

Reuse the byte/cursor/terminal checks in
`crates/marmish-native/src/command_check.rs` and the installed subprocess
pattern in `installed_benchmark.rs`. Extend a native test-only or
installed-feature fixture with a finite result schema. Use the production
CLI, daemon, Arti, Marmot and command service for the live cases. A direct
run and its Tor counterpart use one disposable real relay backend and the
same event policy/configuration, over separate explicit endpoints. Use
`wss://` for direct with a trusted fixture certificate and `ws://` for
the fixture's checksum-valid v3 onion service. The onion carrier can reuse
the owned service pattern in `scripts/v02-onion-fixture.sh`. Use isolated
relay state and private client/server roots per cold replicate, with no
shared Arti cache between cold replicates. Each warm sample reuses the
running owners and already-ready room in its replicate. No default relays,
SRV, external proxy, automatic fallback, privileged namespace, or public
relay traffic is needed.

Capture marks on a single observer's monotonic timeline. Carry only local
elapsed durations or bounded stage markers across processes. Never subtract
wall clocks or timestamps from different hosts. Record elapsed milliseconds
and the observed outcome at these exact transitions.

1. **Profile and route startup** starts before starting both fixture owners
   and ends when both have completed activation. Record owner-open, Arti
   bootstrap and each successful physical relay connection as submarks.
   Capture the first authenticated non-activating status as an external
   check. A warm reuse is marked reused for this interval.
2. **Application readiness** starts at the end of startup and ends when the
   client has the prepared session and the server has an authenticated
   command-room journal entry for it with execution engine ready. Retain
   separate prepare-start, client-ready, server-room and engine-ready
   marks. Engine initialization may start earlier internally. Gate Submit
   on both peers being ready in the timed fixture and compare the public
   CLI baseline separately, so instrumentation cannot mask an early submit.
3. **Acknowledgement** starts immediately before the first local
   `CommandSubmit` exchange and ends when the authenticated Submit
   response is durably readable by the client and validated against its
   request, handle and peers. Report the returned local `LocalQueued` as
   an intermediate mark. It is not remote acceptance. Report time
   consumed per local IPC attempt. Unfinished stages are censored at the
   observed deadline with their last completed mark.
4. **Terminal result** starts at authenticated Submit acceptance and ends
   when the client validates the authoritative terminal status and has both
   complete, gap-free output streams. Record server exit as a separate
   diagnostic if observed, and record delivery confirmation separately
   from terminal result. A nonzero expected remote exit is a valid result.

Use one fixed allowlisted fixture command with zero stdin, stdout
`00..ff` repeated 64 times (16,384 bytes), stderr `ff..00` repeated four
times (1,024 bytes), and exit 7. Compare exact bytes and exit status
locally. Count stdout plus stderr (17,408 bytes) for effective finite
result throughput and calculate it over the acceptance-to-terminal
interval. If that interval rounds to zero milliseconds, retain the
underlying duration or omit the quotient. Public evidence contains
lengths and digests only for these public fixtures.

## Failure and recovery cases

Keep the existing CLI outcomes. Report a separate closed characterization
category at the boundary that was observed. The report records whether a
local queue, authenticated acceptance, recovery handle, and terminal
result were each observed. Do not infer them from a single exit code.

| Case | Assertion |
| --- | --- |
| Invalid wait | `0`, `-1`, `1.5`, `NaN`, and `86401` fail argument parsing before daemon access, profile creation, or submission. Check representative valid bounds in parser tests. Use a sentinel socket listener and untouched temporary state in the invalid live CLI test. |
| Route and preparation failures | Tor-off onion input returns `onion_route_off` during policy parsing. An unavailable Arti route is reported at the connector or owner startup boundary. Daemon activation and room preparation timeouts are recorded as readiness categories using their last observed mark, including the existing `local_busy` or `local_timeout` outcomes. Confirm no Submit was queued when failure is before submission. |
| Ambiguous IPC Submit | `Context::submit` generates the invocation ID and Submit request ID, binds the prepared room and builds its provisional handle before entering the local exchange. Simulate withholding the first authenticated local reply after durable queueing in a fixture IPC test. Retries send the same request with the same IDs. If ambiguity lasts to the invocation deadline, confirm `local_pending`, exit 254 and the original handle; use that handle for later recovery. A forged or unknown handle may remain unknown if Submit was never queued. Avoid a fresh Submit as recovery. |
| Short client wait, disconnect and delayed fetch | Submit detached to acquire the handle after authenticated acceptance. Hold the remote command on a gate and confirm one launch before running `wait --wait-seconds 1`. With no terminal result, check `remote_pending`, exit 255 and the same handle. Separately cut the dedicated onion relay carrier after acceptance while a client is waiting. Keep both daemons alive. Restore only the same authorized route. Test recovery within the original wait and, separately, interrupt the waiting client and recover with an explicit fresh bounded `wait`/`output` call on the same handle. Compare concatenated stdout/stderr across observation calls with the exact expected streams and verify exit 7, zero gaps and one server launch. |
| Server refusal, expiry and cancellation | Compare the observed authenticated policy rejection and terminal outcome with client and IPC timeout categories. Exercise the existing server lifetime fence with `command_service.rs`'s controlled expired `ServiceLifetime` fixture and assert zero new engine dispatch. The finite engine has no separate per-command runtime-timeout setting. A known expired result and an unknown handle retain existing outcomes, including `result_expired` and `not_found` where returned by the wire. Exercise retention with a controlled store clock or short fixture retention. For cancel, confirm same-request retries within the 180-second operation budget and one invocation effect. A second explicit cancel checks the same invocation with a fresh operation ID. Exercise cancel-before-gate-release and exit-before-cancel separately. Verify the authoritative terminal result in each ordering and that recheck does not start another process. |

For the gated byte fixture, reuse the private recovery marker and release
fence pattern from `command_check.rs`. Count launches using a private
append-only fixed marker written as the fixture's first action for every
spawn. Confirm exactly one marker, one server invocation journal record
and stable client handle across wait expiry, IPC ambiguity and rejoin.
Read and concatenate stream bytes before deleting private state. Capture
and sanitize diagnostics separately from the expected remote stderr.

For route negatives, extend the existing `transport.rs` branch-counter
fixture at the boundary before `TcpStream::connect((host, port))`, which
includes the only system name-resolution entry on this connector path.
For `off` with a valid onion URL, assert parse refusal, zero connector
factory calls and zero dial/resolver calls. For `always`, inject a
Tor dial failure at the real route dispatch and assert one Tor attempt
and zero direct dial/resolver attempts for both an onion URL and a
normal WSS host. The direct control must increment the direct observer.
For mixed `auto`, assert that only the explicitly configured WSS
destination produces a direct attempt and the explicitly configured
onion destination produces a Tor attempt. Label mixed results by relay;
a successful mixed run alone does not establish onion completion.

## Sample and execution bounds

Take three paired cold replicates per route and ten warm commands per
route, distributed 4/3/3 across the replicates. Alternate which route runs
first in the pair. Run one owned cohort at a time with one finite command
in flight per client. Fault cases run separately and never enter success
percentiles. Use a 600-second absolute ceiling per replicate or live fault
run, including a final 30-second graceful cleanup reserve. Cap the full
campaign at 120 minutes and do not extend deadlines or replace failed
samples. Use the joined process-group and owner cleanup pattern in
`command_lifecycle.rs` and the installed fixture. On cutoff, signal
owned processes, escalate and join within the reserve, then confirm
private profiles, keys, Arti and relay state were removed. When a verified
owner cannot be joined, preserve its private allocation for cleanup and
mark the run red. Keep raw logs and temporary secrets outside Git.

In `docs/validation/`, record commit, build features, OS/architecture,
route mode, per-stage readiness/latency, timeouts and retry counts, sample
count, outcomes and cleanup. Use nearest rank `ceil(p * n)` for p50 and
p95, plus min/max and the number of censored observations. Small cold
samples make p95 the maximum. Report first-attempt failures and internal
retries separately. Publish no keys, handles, relay addresses, private
paths, raw wire payloads, or raw debug logs.

## Decision gate

The measurement run passes its baseline when all 3 cold and 10 warm
samples per route produce byte-exact results with zero missed deadlines,
all deterministic checks pass, and every owned run has verified cleanup.
Unavailable relay/Arti, an incomplete sample set or an unclassified
failure is recorded as incomplete qualification, never as a command-wait
finding. Retrying a campaign requires correcting or recording the cause
with separate evidence.

Change a timing budget only after the measurements show which existing
boundary is limiting. Require at least two independently reproduced
deadline hits at the same boundary with the previous marks intact and
passing interleaved direct controls, and a paired diagnostic that
demonstrates recovery of the same operation. For a client observation
timeout, that may be the existing explicit longer `--wait-seconds` and
the original handle. An IPC, bootstrap, recovery, server-policy or
server-execution failure does not justify increasing the client wait.
If current defaults pass, publish the measured outcome and keep them.

A limiting boundary triggers a separate detailed design and fresh
independent review, starting with agy and falling back to Claude if
needed, before any behavior changes. That design must name the exact
field and flag, unit, strict bounds and precedence, policy treatment for
`off`/`always`/`auto` including mixed sets, and any schema or error
compatibility impact. It must retain direct controls and the existing
handle recovery contract, and update `docs/agent-spec.md` if behavior
changes. Tor remains experimental after this characterization.
