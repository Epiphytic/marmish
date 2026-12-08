# Inspect uncertain stream publications

Read-only increment for `marmish-2ac`. This follows the format-8 journal
increment and the approved [stream reconciliation design](backlog-stream-reconciliation.md).
The review baseline is `612a05d` plus the journal increment in
`marmish-stream-holds`. Rebase the implementation on the reviewed journal
increment and record its exact commit before verification.

## Local IPC

Add the top-level `stream_hold_list` variant to the existing closed
`ipc::Request` enum. It accepts optional `after` and `limit`. Return
a dedicated typed success field in the existing response envelope,
containing exactly `schema: 1`, `holds` and `next_cursor`. The list
client rejects mixed envelopes, unsupported schemas and unexpected or
duplicate fields. The fixed failure categories are `invalid_request`,
`stream_hold_invalid_cursor`, `stream_hold_not_ready` and the existing
frame and exchange errors. Reject invalid limits in `invalid_request`
and malformed, nonexistent or wrong-profile cursors with
`stream_hold_invalid_cursor`. No diagnostic includes the supplied cursor
or arbitrary error text.

Each entry exposes exactly `handle`, `observed_revision`, `state`,
`category`, `hold_since_unix_s`, `transport_owner` and `evidence`.
Reuse the design's closed enums and nullable first-uncertain timestamp,
including the existing `unknown` category for unclassifiable legacy rows.
Validate the 32 lowercase hexadecimal characters on input. Use ascending
byte order, the exclusive handle cursor, default 25 and range 1–64.
Search the immutable sorted snapshot for the cursor, then copy up to the
requested page size. Set `next_cursor` to the last returned handle only
if a following entry exists. Insertions before a cursor can appear on
a new traversal. ACK history eviction can invalidate a cursor between
requests. Each page is coherent for one committed snapshot, and owner
observations in the snapshot are advisory.

In [ipc.rs](../../crates/marmish-native/src/ipc.rs), route in
`serve` beside the `Status` match before `queue.try_send`. Preserve
the private profile socket, existing bidirectional same-UID peer
checks, 64-listener-task limit, 65,536-byte frame cap and the same
absolute 15-second exchange budget used by existing local command IPC.
Clone the current `Arc` and drop the watch borrow before search,
serialization or write. A full owner queue does not change an
inspection result. An initialized empty snapshot is a valid empty page.
An unavailable snapshot returns `stream_hold_not_ready`. Keep the
read-side listener independent of the journal, native SDK, and owner
task. Make the owner dispatch reject a misrouted list request before
doing work. Keep status and existing stream IPC behaviors intact.

This increment exposes the typed Unix-socket operation. The frontend
`marmish stream holds` and publication resolution are deferred. Existing
`marmish stream-reconcile --acknowledge-possible-live` addresses
orphaned processes, and the current `stream` parser accepts a destination
alias followed by `-- argv`. A later CLI change must preserve both
forms when exposing the new command.

## Owner and journal

Read the hold rows in a bounded committed journal snapshot on the
owner task. Add a read-only projection to
[stream_hold_store.rs](../../crates/marmish-native/src/stream_hold_store.rs).
It reads the redacted columns for the watch result and keeps any
`(group_id,event_id)` and intent/native IDs needed for ownership
classification in a separate owner-only representation. Use a left
join against the live publication for uncertain rows. Missing or
inconsistent live rows yield unknown ownership. Invalid persisted
handle, revision or enum values fail the projection without exposing
raw values. Limit the query to 6145 rows, refuse a result over 6144
and report unavailable. This is the sum of the planned 1024 live
holds, 1024 transport ACK audit rows and 4096 operator audit rows.
Neither the read query nor the watch needs frame contents, attempt
digests, raw evidence, stream keys, argv, peers, or relay addresses.

In [daemon.rs](../../crates/marmish-native/src/daemon.rs),
`serve_owner` currently seeds the independent Status watch before
`owner.activate`, and aborts and joins the listener before the owner
shutdown path. Seed the hold watch from the migrated journal before
binding or publishing activation readiness, with live ownership unknown
until classified and finalized ownership clear. Use a separate
immutable `Arc` snapshot with a single owner sender and receiver clones
only in IPC. Carry no journal handle or private ownership keys in the
watch type. Keep observation optional for standalone/test owners that
have no listener. A failed initial projection exposes unavailable and
a controlled diagnostic, never a fabricated empty result. On a later
projection failure, invalidate the current watch instead of leaving
an old clear result visible. Reset classification after restart and
after ownership-affecting failures; it is a runtime observation, not a
journal audit field.

Publish after first uncertain and authoritative ACK retirement commits
before the next suspending operation. These commits happen in
[`submit_stream_publications` and `reconcile_stream_publication`](../../crates/marmish-native/src/stream_runtime.rs).
The uncertain transition in reconciliation is also reached when
prepared/queued publication no longer has retained MDK work. Successful
ACK updates the hold and can evict an earlier ACK row, so the watch
must incorporate both changes from one commit. Duplicate callbacks
leave the view unchanged. Current effect projection records
publication/queue transitions and native publication information, and
does not independently establish a hold's transport ACK.

Use one owner-side refresh path with a dirty indication from the
transaction seams. Build a new redacted index only when durable data
or ownership classification changes. If only ownership availability
changes, reuse the durable snapshot and replace its classification
view. Avoid scanning the index on every socket request, per ordinary
non-hold send, or once per hold during the same bounded refresh.
Read MDK fanouts once per refresh and queued intents at most once per
distinct group with a live hold. Coalesce identical watch values without
blocking the actor on listeners. Check the actor's turn budget during
cohort refresh and keep unfinished observations unknown. Refused or
invalidated publications and progress of the remote stream do not
change a hold's audit disposition.

## Transport observation boundaries

Before a known publication-specific send, mark the matching held
publication active when present. Use the same exact key for local
in-flight effect projection or ACK. For a group-specific operation,
invalidate potentially stale clear observations for that group before
suspending. For replay, drain or other account-wide turns with no
reliable scope, invalidate clear observations for all live holds.
Retain positive active evidence only while it is current or needed to
cover a running local operation. Finalized rows stay clear. A short
synchronous projection or ACK has no suspension, so it can publish
the resulting durable snapshot at its next boundary without ever
publishing a false clear.

Cover the production publisher paths together:

| Entry point | Observation required |
| --- | --- |
| `MdkOwner::activate` and `recover_transport` | The snapshot is readable during startup and recovery. Account-wide transport activation, replay and initial drain have no clear live observation before a verified quiet boundary. |
| `MdkOwner::tick_inner` and `receive_one` in [mdk_adapter.rs](../../crates/marmish-native/src/mdk_adapter.rs) | Drain and ingest can advance queued work in the runtime. Invalidate before the awaited work and carry this through `apply_effects`. Inspect replay and sync paths for the same behavior in the locked dependency. |
| `drive_retained` in `mdk_adapter.rs` and `advance_application_convergence` in [command_runtime.rs](../../crates/marmish-native/src/command_runtime.rs) | Retained Welcome delivery and convergence can move ownership. Use the known group when the MDK call is group-scoped. Audit adjacent finite and foundation send/group paths for any native queue drain and conservatively use their group or account scope. |
| `submit_stream_publications` and `project_stream_publication_effects` in [stream_runtime.rs](../../crates/marmish-native/src/stream_runtime.rs) | Mark before `runtime.send`, retain through returned effects, publish committed uncertainty before yielding, inspect exact native evidence and ACK in the reconciliation turn. |
| `stream_stop_progress` and `stream_stop_publish` | The current listener is gone before managed shutdown. Reuse guarded drain and publication paths where practical, and verify no read listener advertises a stale snapshot during teardown. |

The locked MDK `marmot-session` revision `8abc51b` makes
`AccountDeviceRuntime::drain` publish effects and resume account-wide
outbound fanouts. `advance_convergence` hydrates the selected group
before resuming its fanouts. Subscription activation and sync delegate
to the adapter rather than directly consuming queue entries. Account
activation remains conservative until the initial drain is finished.
Before marking clear, verify that the native storage query sees work
for a deferred or unhydrated group, or keep that group unknown.

At a quiet boundary classify `active` for a live local operation,
retained exact group/application-event fanout, or retained matching
queued intent. With no recorded intent ID, a nonempty group queue is
active conservatively. If exact ownership claims conflict, either
store is unavailable, or a task may survive the enclosing future, use
`unknown`. `clear` for a live hold requires successful reads of both
native stores, no matching retained work and no surviving local work.
Do not infer it from a successful relay answer, timer, disconnect,
stream state or missed notification. Existing recovery and ACK rules
remain the only writers of their ordinary dispositions. Before claiming
the detached case, inspect the version in `Cargo.lock` and test
cancellation against a stalled transport future. SDK-owned background
work with unverified teardown keeps affected live holds unknown. A
dropped or cancelled owner future must leave affected watch entries
conservative even when its normal post-await refresh never runs.

## Verification and exit criteria

- Run a real same-UID Unix-socket test with a disposable test profile and
  full actor queue. Use the actual listener and a deterministic
  barrier in the owner, record a successful holds page before
  releasing the barrier, and prove the queue count does not change.
  Exercise startup before network activation, unavailable/empty
  snapshots, independent Status, and peer-credential rejection.
- Exercise invalid limits, malformed/absent/wrong-profile cursors,
  empty/exact/overflowing pages, ACK history eviction, and publication
  of a replacement while a prior `Arc` is paginated. Check stable
  page order and schema, revision and closed-enum decoding. At worst
  frame size, the 64-entry response must fit the existing IPC ceiling.
- Seed raw sentinels in argv, stdout, digests, group/event/peer/native
  IDs, queued intent and MDK proof fields. Inspect the real serialized
  response and diagnostics and assert the exact allowed keys and no
  sentinel values. Verify the journal change counter is unchanged
  across a list request.
- With a controlled native transport, stall after ownership begins
  and before release, then list concurrently. Cover known local
  active, matched retained active across restart, unidentified queued
  intent, conflicting/failed native reads, and the no-retention case
  transitioning to clear only after the future is proved dropped or
  joined. Verify ambiguous background activity yields unknown.
  Include both a definitive ordinary ACK and a backend error path;
  neither may leave a misleading clear result during an in-flight
  operation. The native acceptance receipt must give sanitized
  state/stage counts and cleanup only.
- Run existing IPC Status/stream tests, journal migration and
  publication tests, exact native owner tests, formatting and ontology
  verification. Test the same-UID socket path on Linux and macOS
  where controlled runners are available. Record any platform coverage
  gap. The phase exits after independent integrated review and bounded
  owner/IPC evidence. No operator resolution transaction, digest
  enforcement, late-evidence mutation, or relaunch behavior enters
  this increment.
