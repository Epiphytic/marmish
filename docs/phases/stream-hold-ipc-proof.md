# Stream hold reconciliation over authenticated local IPC

Proposed increment for `marmish-2ac` at
`6a3ad8857cc2456c8929c0bdd4e1f43249f68978`. This follows the
[reconciliation design](backlog-stream-reconciliation.md),
[hold inspection](stream-hold-inspection.md) and
[leased owner turn](stream-hold-owner-turn.md). Obtain independent design
review and human approval before implementation. Record a separate review of
the integrated implementation and its test results.

## Scope

Use a Linux test-only operation to exercise the actual profile AF_UNIX listener,
peer checks, framing, bounded owner queue, and reply path with a disposable
leased native owner and SQLCipher storage. Add one serialized fixture driver
for the existing synchronous owner turn. It owns the only mutable native
owner, constructing and running it on a separate thread with its own
runtime. The listener and client run independently on a current-thread
runtime. Controlled barriers around dequeue, final admission, and reply can
park the owner without blocking the listener. Use the actual owner
implementation for decisions and mutations.
Keep this operation compiled out of both shipped daemon and client builds,
including `installed-checks` builds. Ordinary command, stream and hold-list
operations retain their present behavior. The running daemon continues to
have only the published read-only hold endpoint.

This increment establishes socket-to-owner behavior and recovered results
after losing a reply. Later increments cover late native effects, cross-process
crash cuts, production scheduling and promotion, public CLI, and installed
cross-platform qualification. Keep the existing `marmish stream reconcile`
administrative operation and arguments untouched. Make no schema, storage
retention, remote protocol, action execution, relay, drain, or publication
change. Fixture ACK fault modes and time barriers stay outside the wire.

## Ingress and egress

Bind the fixture through the normal `ipc::bind` at its leased profile path.
The private same-owner directory, `0600` socket, kernel peer UID checks on
both ends, and single-request length-prefixed JSON connection remain in force.
Do not accept an identity, account, profile, path, binding, owner disposition,
or proof from the caller. A handle is a locator within the selected profile's
journal. The lease and authenticated connection provide the access boundary.

Add the request variant and dedicated response field only under
`cfg(all(test, target_os = "linux"))` in the existing IPC types. Reuse the
listener implementation through two internal entry points. The ordinary
`serve_with_holds` never admits the test operation, even in a unit-test
build. A Linux unit-test-only entry point enables it for the fixture before
queueing. It passes no such request to the production owner scheduler. The
ordinary daemon dispatcher explicitly refuses the conditional variant in a
Linux unit-test build as a second boundary. No environment switch, public
flag, Cargo feature or release parser case activates the operation. One
listener implementation continues to own credentials, framing, budgets,
queueing and reply handling.

- The closed request is `{"operation":"stream_hold_resolve","handle":"…",`
  `"observed_revision":1,"acknowledge_possible_execution":true}`. Require the
  existing 32-character lowercase hex handle, a positive existing `i64`
  revision, and literal `true`. Reject absent or duplicate fields, unknown
  fields, type errors, invalid handle or revision, and non-consent. Validate
  before enqueue, then use the existing resolver's binding checks before
  any owner effect.
- Only the dedicated `stream_hold_resolution` response field carries success.
  It contains `schema: 1`, the existing redacted `hold` projection,
  `disposition` (`resolved` or `already_resolved`) and the recorded
  `resolved_from_revision`. The test client checks envelope exclusivity,
  exact schema and enumerations, handle and revision consistency with its
  request, and redacted projection validity. An operator-resolved projection
  has state `operator_resolved`, clear owner, and a current revision greater
  than the recorded source revision. All other IPC readers reject this
  field in their responses. Malformed, mixed, or unrecognized responses
  carry no authoritative outcome.
- Use a closed mapping for effects distinguishable at the owner boundary.
  A pre-admission refusal may return `invalid_request`, `busy`,
  `stream_hold_unknown`, `stream_hold_stale_revision`,
  `stream_hold_not_uncertain`,
  `stream_hold_integrity`, `stream_hold_transport_owned`, and
  `stream_hold_owner_unknown` for the corresponding faults, with
  `stream_hold_clock` for an invalid wall sample and
  `stream_hold_unavailable` for other pre-admission local failures. These
  codes guarantee no durable store or visible hold change from that request.
  Keep any errors discovered after mutation admission in the uncertain
  outcome even when a particular operation could prove rollback. The journal
  retains its existing internal categories, including capacity and overflow.
  The test IPC intentionally omits a capacity-specific response unless the
  later public design establishes a no-effect result for that branch.
- `stream_hold_already_acked` in the error-shaped envelope is an authoritative
  transport result, which the test client decodes separately from refusals
  and operator resolutions. It covers a newly committed ordinary ACK and a
  retained transport-ACK audit entry for **any** positive requested revision.
  After that history entry is evicted, even a retry of a lost ACK reply
  returns `stream_hold_unknown`. That response does not recover the earlier
  outcome. All other loss of a definitive result after possible dispatch
  is `operation_uncertain`. Never forward native or SQLite details, raw
  identifiers, routes, payloads, credentials, or user-supplied text in error
  responses or diagnostics.

## Admission and ordering

Explicitly exclude the conditional variant from `Request::is_command`.
Select two independent deadlines at the listener. The existing 15-second
exchange/write deadline applies to commands, hold-list reads and fixture
resolve requests. The owner deadline, 100 ms before the exchange deadline,
applies to commands and admitted fixture resolve requests. Preserve all
other modes and time budgets. The ordinary daemon and fixture driver share
the same pending-item test for elapsed deadline or abandoned reply. The
ordinary daemon continues applying it to commands only. The fixture sends
valid resolve requests through a 64-slot owner queue using the same
nonblocking enqueue as the ordinary listener. A full queue returns `busy`.
The existing 64-client socket limit also applies. List still reads the
watch snapshot without consuming an owner queue slot.

The fixture driver discards an expired pending request or one whose reply
receiver is closed before dispatch. The synchronous owner turn reads the
binding and native inventory, then samples the wall clock. The shared final
gate checks the same deadline and live reply receiver after sampling.
If the gate permits the turn, a bad sample is a guaranteed-no-effect clock
refusal. A valid sample authorizes the first durable or native effect with
no intervening work. Apply the gate to all three branches.
These are retained-fanout ordinary ACK before its first evidence or native
write, in-process witness retry before its journal ACK write, and Clear
retirement before its resolution transaction. A refused final gate drops
the oneshot sender without sending a response. The waiting listener can
return `operation_uncertain` or the client may receive no reply. A denied
gate leaves the journal, native storage and visible hold unchanged. This
guarantee excludes the existing in-memory witness housekeeping, which may
invalidate an obsolete witness or remove one for which retention has
reappeared. An admitted turn finishes synchronously with no new expiry
check or rollback based on the reply. Record and refresh a committed
disposition before attempting to deliver it.

Carry pre-admission refusal, no-reply gate rejection, and post-admission
failure as distinct internal cases. Do not infer the effect status from the
shared owner error string. For example, pre-admission unknown ownership
can return `stream_hold_owner_unknown` with the no-effect guarantee, while
failed deletion proof after a native ACK attempt returns
`operation_uncertain`. A native ACK error after its evidence write or a
journal ACK failure after observed deletion also returns
`operation_uncertain`. Those paths can leave committed derived evidence,
changed native inventory, or the in-memory completion witness. The IPC
error never asserts that the stores remained unchanged after admission.

Once bytes may have reached the authenticated listener, loss of a complete
validated reply leaves the caller uncertain. A client closing its socket
does not by itself prove the actor's reply receiver is closed. The existing
framing half-closes the write side on normal requests, and a full disconnect
may be detected only when writing the response. An uncertain operator can
inspect the same profile again and repeat the exact original handle and
revision with consent. Confirmed malformed input and `busy` never enter
the mutation turn. IPC adds no automatic retry or cancellation.

Native evidence is read under that same serialized owner. Exact complete
retained proof present before the turn follows the existing ACK precedence,
including evidence-before-ACK and proof of exact deletion. Queued, ambiguous,
or active native ownership cannot be overridden. Clear ownership can record
one operator resolution and atomic replay fence. At most one caller gets
the initial resolution and identical retries get the stored result. The
existing in-process witness remains the only extra authority to finish a
journal ACK after observed native deletion. Reopening never recreates that
witness. Late proof processed after operator commit will require an
annotation-only path designed and reviewed in a future increment. This
fixture neither processes those callbacks nor adds a path to ACK, publish,
reopen, or erase an operator resolution through IPC. Persisted operator
outcomes and their fences continue to determine exact retries even if native
facts later differ.

## Acceptance

1. On a real disposable Unix socket, list a native hold, resolve it and inspect
   the returned revision and projection. Exercise a second owned profile,
   peer UID acceptance and the existing foreign-UID predicate, socket
   permissions, and rejection of malformed or unconsented requests before
   enqueue. Report a foreign-UID predicate test as such if the runner cannot
   start a foreign-UID process. With the same raw fixture frame, verify
   rejection at the ordinary listener in the Linux unit-test build and at
   the socket of a genuinely non-test `marmishd` process in both the default
   and `installed-checks` configurations. Run both subprocess probes with
   disposable credentials and a local relay. First obtain a normal status
   response from the same socket, then assert `invalid_request` for resolve.
   Launch the actual built executable, not a unit-test binary running with
   either feature set. Stop both subprocesses and their relay cleanly.
2. Test closed request and response schemas and compare exact JSON keys and
   result codes. Reject mismatched handles and revisions, unknown schema,
   mixed success/failure envelopes, and the dedicated resolution field in
   other IPC readers. Include sensitive sentinels in fixture state. Install
   the thread-local diagnostic recorder on the owner thread during the
   operation and capture listener-side diagnostics on its runtime thread.
   Check both captures and the response bytes for those sentinels.
3. Park the owner and seed the same owner channel with 64 inert fixture
   items without using socket permits. Send a real, valid request and
   prove `busy` and zero resolve turns. This isolates the owner-queue
   limit from the simultaneous 64-client socket limit. Check expiry and
   receiver retirement while queued and at each of the three final gate
   branches. Confirm the fixture driver did not send on its response channel
   and check unchanged durable stores plus visible hold, independently of
   any `operation_uncertain` returned by the listener. While the owner is
   parked inside a synchronous gate, list must finish within one second
   and schedule no owner work. Use barriers and bounded waits to control
   these cuts without relying on socket EOF or a wall-clock race.
4. Test two valid callers of one revision, a lost success reply after commit,
   and a retry of the original request after graceful close and reopen of
   the same profile. Check one durable disposition, precise stale/unknown
   categories, the same handle and original source revision, and the payload
   and attempt replay fences. Include the exact native ACK-before-turn case
   and a lost reply after ordinary ACK, a successful read of the retained
   ACK disposition at another positive revision, and `stream_hold_unknown`
   after ACK-history eviction at the existing bound. Seed older audit rows
   through the journal fixture and exercise the real eviction path. Active
   or unknown ownership findings before admission must leave durable stores
   and the visible hold unchanged. Exercise post-admission ACK errors,
   failed deletion proof, and journal ACK failure after exact native removal.
   Assert the uncertain result and each branch's evidence and retention state.
   Reuse the owner fixture fault controls. Verify same-owner witness repair
   and why the same missing-retention case without the RAM witness stays
   unknown on reopen.
5. Assert zero publisher attempts, unchanged unrelated rows/fanouts and
   queued intents, and no execution, drain or cancellation. Run the focused
   Linux IPC, owner and journal suites, then default and `installed-checks`
   formatting, build and strict Clippy checks. Report the exact build and
   test scope before requesting code review. Graceful reopen evidence does
   not qualify subprocess crash recovery or enable the shipped operation.
