# Operator reconciliation of uncertain stream publication

Design for `marmish-xyi`, against source baseline `788d05d`. Independently
approved by `agy` in session `24b1be14-0e9f-44c2-8b7d-04d61bf060ed`.
This phase covers the specification for recovering a local publication
hold. Resolution explicitly accepts that the remote action might have run
and retires only the local publication obligation.

## Local API

Add `marmish stream holds [--after CURSOR] [--limit N] [--json]` and
`marmish stream reconcile HANDLE --observed-revision N --acknowledge-possible-execution [--json]`.
Both honor existing profile selection. Reconcile requires the named option
even in a terminal, and help explains that the request may have been
delivered or executed remotely and will not be reissued. Use two typed,
closed variants on the existing same-UID profile socket:

| Operation | Request fields after `operation` | Success fields |
| --- | --- | --- |
| `stream_hold_list` | optional `after`, optional `limit` | `schema: 1`, `holds` (array), `next_cursor` (string or null) |
| `stream_hold_resolve` | `handle`, positive integer `observed_revision`, `acknowledge_possible_execution: true` | `schema: 1`, `hold`, `disposition` (`resolved` or `already_resolved`), `resolved_from_revision` |

Use dedicated typed success payloads in the existing IPC response envelope.
Each hold exposes exactly `handle`, `observed_revision`, `state`,
`category`, `hold_since_unix_s` (null when unavailable),
`transport_owner` and `evidence`. States are `uncertain`,
`transport_acked` or `operator_resolved`. Categories are `negotiation`,
`command_open`, `copy_open`, `exchange`, `cancel`, `status`,
`response` or `unknown`. Classify from the canonical
`marmish_stream::wire::{RequestBody,ResponseBody}` and
`stream_publication_is_cancel` (including cancel responses). An inconsistent
or malformed hold displays `unknown` and cannot be resolved. No argv,
payloads, digests, keys, stream/group/peer/native IDs, relay addresses,
intent or evidence bytes, remote errors or execution outcomes enter this
projection. Unknown time includes a backfilled hold, not the upgrade time.
Typed failures use only stable codes. CLI text and JSON preserve the
distinction between actual transport ACK and accepted uncertainty.

Generate each handle from 128 bits of OS randomness and encode as 32
lowercase hex characters. Enforce uniqueness in the journal and regenerate
on collision. A handle maps privately to a publication key and is neither
authorization nor derivable from a peer identifier. Keep it stable through
restart and resolution. A wrong-profile handle returns `stream_hold_unknown`;
transport peers cannot invoke these methods. Use the handle as an exclusive
keyset cursor in ascending byte order, with default page size 25 and
allowed range 1–64. An invalid cursor or one absent from the selected
profile returns `stream_hold_invalid_cursor`. Rows remain in the listing
through disposition changes. Later inserts behind a cursor may require a
fresh traversal. Each page comes from one committed snapshot and reports a
next cursor only if more rows remain.

Extend [`ipc::serve`](../../crates/marmish-native/src/ipc.rs)'s watcher
path used by `Status` in [`daemon.rs`](../../crates/marmish-native/src/daemon.rs) with
an immutable, redacted hold index. Give each listener task an `Arc` snapshot
and release the watch borrow before building the page. Seed the index from
the migrated journal before network activation. The owner publishes updated
snapshots at durable mutations and before it awaits a transport operation
that can change ownership. The list handler does no SQLite I/O and never
queues behind `owner.tick`; a full owner queue or stalled transport has no
effect on it. An unavailable index returns `stream_hold_not_ready`.
Ownership in the snapshot is the last observed value and is rechecked by
the writer. Reconciliation goes through the existing bounded owner queue,
uses the existing 15-second exchange budget, and checks the deadline and
reply channel before starting the transaction. A full queue returns `busy`.
A reply lost after dispatch returns `operation_uncertain`; the original
request is safe to retry. These paths use the existing peer-credential
check and private profile lease.

## Journal representation

In [`journal.rs`](../../crates/marmish-native/src/journal.rs), bump
`JOURNAL_FORMAT` from 7 to 8 and accept input formats 0 and 3–8. During `Journal::open`, after checking the
profile binding and creating the stream tables, create and backfill the
operator table and commit the format change in one SQLCipher transaction.
Formats 0 and 3–6 run their existing migrations before this step. Formats
that already reject continue to reject. A format-7 store may be reopened
by its old binary only until the version-8 commit. Afterwards, the old
binary refuses it with `journal_schema` and leaves the store unchanged.
A failed upgrade never starts the daemon with a partially initialized
hold index.

Add `stream_publication_holds`, keyed by `(group_id,event_id)`, with a
unique handle, persisted `revision`, first-uncertain timestamp or null,
category, outcome, `resolved_from_revision`, resolution timestamp,
`k`, logical frame digest, and bounded evidence classification. A write
that first makes a publication uncertain also creates the hold, revision 1.
Migrate existing uncertain rows the same way, with a null timestamp.
Validate the stored application event ID, self author, kind, tag, and
the decoded frame's stored stream binding against the publication and
`live_streams` as in `submit_stream_publications`, without network access.
Validate the matching attempt digest when resolving. Preserve a malformed
legacy row and expose it with a stable handle and `unknown` category. A
missing match fails closed with `stream_hold_integrity`.

A hold's revision is a checked positive signed-64-bit journal counter. It
advances on durable changes to its disposition or evidence classification.
An identical callback does not advance it. Transient ownership observed
from local futures or MDK storage is not an amendment to the record and
does not change the revision. Refuse writes on revision overflow. Keep the
immutable resolution timestamp and resolved-from revision separate from any
later evidence annotation. Keep the lookup index on `(k,logical_digest)`
for operator-resolved records independent of the publication and attempt
retention schedules. Store no frame contents in the hold table.

Keep the existing live outbox limits of 992/1024 globally and 124/128 per
peer, with reserved cancel headroom. An operator-resolved row occupies a
compact tombstone in the hold table, outside those outbox limits. Bound
each profile to 4096 operator-resolved tombstones, the 1024 most recently
committed `transport_acked` audit entries, and up to the normal 1024
concurrent held publications. At 4096 operator resolutions, refuse a new
resolution with `stream_hold_capacity`. Keep ordinary ACK available by
pruning the oldest ACK-history entry in the transaction that adds another.
Break ties by handle. Never prune an operator-resolved tombstone in this
phase. If a handle has aged out of ACK history, resolving it returns
`stream_hold_unknown` and using it as a cursor returns
`stream_hold_invalid_cursor`. Start a new traversal in that case. Capacity
exhaustion requires a separate design for safe tombstone reclamation and
does not block authoritative ACK, normal non-hold traffic, or inspection.

## Ownership and state precedence

The daemon's `MdkOwner` serializes state-changing IPC with native send,
effect projection and journal writes. Ownership is conservatively present
while a local send, published-effect projection or native ACK turn for
the publication is in flight, or while the pinned MDK storage retains a
fanout with exact group/application-event ownership or a matching queued
intent. Use `list_outbound_fanouts` and
`list_queued_outbound_intents` as in `reconcile_stream_publication`. If an
intent cannot be identified from the journal, a nonempty group queue
keeps the hold owned. Storage errors or conflicting IDs mean ownership is
`unknown`. The exposed `transport_owner` enum is `active`, `clear` or
`unknown`. Return `stream_hold_transport_owned` for `active` and
`stream_hold_owner_unknown` for `unknown`. Finalized audit entries
report `clear` because they carry no live local obligation.

Use the existing bounded actor tick deadline and
`submit_stream_publications` send timeout. After timeout, the local send
future must be dropped or joined; the durable publication is uncertain
and the next owner turn checks both MDK stores. Detached means no live
local operation and no retained or ambiguous MDK work. A previous relay
send may already have taken effect. A timeout, a stale timestamp or an
operator request alone cannot detach a still-owned MDK operation.
Permanent native retention stays visibly owned until the ordinary MDK
retry, acknowledgement, refusal or existing verified owner teardown
makes both stores clear. This design does not add a force-drop for MDK
work or a way to drop an intent by group alone. Verify in a controlled
stalled send that the local future does not survive its timeout. If the
dependency has an untracked background transmitter, treat ownership
as unknown until verified teardown. The stalled-transport exit criterion
requires a detachable no-retention case and a retained case that remains
safely ineligible.

Order each write on the actor. Consume already available exact native
ACK proof before attempting unsupported manual retirement. Resolve with
the following precedence:

| Condition at the actor | Local result and transition |
| --- | --- |
| Missing/invalid handle, wrong profile, or absent acknowledgement | `stream_hold_unknown` or `invalid_request`; no transition. |
| Already operator-resolved from the supplied revision | Return `already_resolved` with the original resolution and current annotations, even if its revision has since advanced. |
| Already operator-resolved from another revision | `stream_hold_stale_revision`; no transition. |
| Authoritative ACK committed first, history retained | `stream_hold_already_acked` for any revision; no operator record. |
| Hold maps to `unsubmitted`, `prepared`, `queued`, `published`, `failed` or `retired_failed` | `stream_hold_not_uncertain`; no transition. Normal use only discovers handles on entering `uncertain`; the transaction enforces this condition even for a stale or inconsistent mapping. |
| Still `uncertain`, revision changed | `stream_hold_stale_revision`; list again. |
| Still `uncertain`, revision matches, owner active or unknown | Return the corresponding ownership error. Retry after observing a fresh state. |
| Still `uncertain`, revision matches, owner clear, validated binding and capacity | Commit `operator_resolved`. |

Transport can still take the ordinary paths `prepared`/`queued` to
`uncertain` when ownership disappears, `failed` to `retired_failed`
after definitive failure and no retained owner, and `uncertain` to
`acked` only after authoritative MDK settlement. Never transition
`uncertain` to retryable failure. Authoritative settlement uses the
existing exact `PublishedEvidence` reconstruction, successful
`acknowledge_published_app_messages` and absence of matching native
fanout, with the outcome committed by
`stream_publication_state_at`. Absence alone, a relay's response, a peer
reply and an unconfirmed effect do not establish that state. A
`transport_uncertain` or `terminal` `StreamRecord` describes the stream
itself and is not a publication disposition.

The actor checks owner state immediately before opening the short journal
transaction without an intervening await. A drop or ACK committed by
that actor before reconciliation affects the check. A mutation that gets
there first retains its disposition. After operator commit,
`project_stream_publication_effects` may annotate only an exact
`PublishedApplicationMessage` proven by an MDK-owned fanout or exact
settlement callback already bound to the publication. Persist a closed
evidence enum `none`, `native_publication_observed`,
`native_ack_observed`; allow only advances in that order. On a late
callback the actor may settle verified native ACK bookkeeping as in the
existing path, without enqueuing or transmitting an application
message. The outcome remains `operator_resolved` even if a later
settlement is observed. Check exact group, application event ID, native
message and authority against MDK's evidence. If no exact binding can be
proved, ignore the callback for hold purposes. Duplicate evidence has no
effect. Raw relay ACKs, peer execution/response receipts, authenticated
cancellation/errors and failed or invalidated native notifications cannot
amend the hold database. Normal authenticated stream handling and any
native invalidation still enforce their existing gates, independently of
the hold. An operator resolution never means successful delivery or
completion of the remote action.

## Atomic retirement and recovery

Within one transaction verify the hold and publication state/revision,
write the audit disposition and immutable digest fence, and remove the
exact row from `stream_publications`. Retire that row's encoded
`payload`, encoded `evidence`, raw `native_id` and `intent`.
Preserve the immutable group/application ownership key, stream binding
key, frame digest, category, resolution record and available sanitized
native-evidence classification. The transaction does no work on
`live_streams`, `stream_slots` or `stream_attempts`. Existing
`StreamRecord` launch identity, open digest, cancellation generation and
terminal flags, authenticated slot digest/sequence, attempts and existing
replay floors retain their present checks and lifetimes. Existing
SQLCipher and its secure-delete/WAL policy still apply. This transaction
removes logically retrievable journal values and provides no new
physical block-erasure guarantee.

Apply the lifecycle changes at the [stream journal](../../crates/marmish-native/src/stream_store.rs),
[owner runtime](../../crates/marmish-native/src/stream_runtime.rs) and
[daemon stop](../../crates/marmish-native/src/command_lifecycle.rs) call sites.

- `stream_publication_owned` includes resolved keys so the command and
  foundation projection paths in `command_runtime.rs` still skip those
  events. `stream_queue_publication` checks that ownership before insert.
  Stream effect projection checks resolved keys before the live-state
  transitions and takes only the evidence-annotation branch for them.
  Refused/invalidated update paths target live publications only.
- `stream_enqueue_attempt` calls `stream_attempt` before enqueue inside
  its existing savepoint. Check the resolved `(k,digest)` fence before
  payload scans, backoff checks, creation dates, updates or retry count
  increments. This blocks a fresh Nostr event ID for the same logical
  frame after payload removal. The normal `stream_publications` cursor
  reads only the live outbox; resolved rows never reach
  `reconcile_stream_publication`, `runtime.send` or the cancel reserve.
- `stream_maintain` may still expire ordinary slots and attempt payloads
  under its existing retention checks. Neither it nor ordinary
  `acked`/`retired_failed` pruning deletes the operator fence; do not
  cascade it from `live_streams`. `stream_inspect_store.rs` gets a
  separate bounded `operator_resolved` count keyed to available stream
  records, independent of the normal outbox limit. Its existing
  classifications for live rows remain the same.
- `streams_idle` remains `no active live_streams AND no live publication
  outside {acked, retired_failed}`. Resolved audit rows are outside that
  predicate. `command_count_exit_ready` still requires service exit
  readiness, `streams_idle`, all command sources acknowledged and no
  pending MDK application events. Stream observation readiness in
  `stream_runtime.rs` still requires zero active/cancelling/uncertain
  server records, zero unfinished runners and no observation pending,
  with stop completion also requiring `stream_stop_confirmed`. Managed
  cleanup in `command_lifecycle.rs` still requires successful begun and
  journaled cancellation, finished runners, no active server records
  and no uncertain runner barriers before profile runtime cleanup.
  Independent MDK, engine and runner stop results retain their present
  semantics. Reconciliation changes only the specific outbox hold and
  its related diagnostic data.

If the daemon stops before commit, restart still sees the original
publication and revision; replay goes through normal ownership/ACK
checks. A crash inside the transaction rolls back both retirement and
audit data. If it stops after commit before publishing the snapshot or
reply, restart loads the compact record and same handle, and checks the
stored `resolved_from_revision` before the ordinary compare-and-swap.
Repeating the original request returns the same resolution even after
late evidence. There is no second cleanup pass and no interval between
writing the fence and retiring the payload. Recovery never regenerates a
frame, emits an application message or retries a remote action on the
operator's behalf.

## Acceptance and test coverage

- Run journal tests for every baseline/non-uncertain state, active and
  unknown owner cases, stale revisions, corrupt bindings/digests, exact
  retries and unrelated revisions. Assert the exact response code and
  transaction side effects. Two concurrent acknowledgements of one
  revision produce exactly one audit disposition and one idempotent
  result. Drive ACK-before, ACK-after, duplicate, contradictory and
  mismatched evidence through the actual owner paths.
- Cut off a subprocess before the transaction, after the SQL changes
  before commit, and after commit before publication of the IPC reply.
  Reopen the same SQLCipher journal. Assert both payload retirement and
  the digest/event fences, including after normal retention has removed
  eligible old attempts and publication records. Inject the same frame
  again with the same and with a regenerated event ID; assert zero
  additional native applications and commands. Test version-7 migration
  with held rows and old-build rejection of the resulting format.
- On the authenticated profile socket exercise wrong UID and wrong
  profile, absent consent, unknown fields, limit bounds, ordered pages,
  retained outcomes and ACK-history eviction. Assert that response keys
  and enum values match the allowlist and that sentinel content from
  each sensitive data class appears nowhere in responses or diagnostics.
  Block the actor on a simulated transport turn and fill its queue.
  Local inspection must finish within one second in the test and trigger
  zero actor turns, queue drains or native sends. Verify a timed-out
  detached owner is eligible and retained MDK work still blocks.
- Run the disposable installed client/server fixture through a real
  Marmot stream. Lose the publication observation after possible remote
  execution, enumerate and acknowledge locally, restart, and verify
  byte-for-byte journal fence behavior and a remote invocation counter
  that never rises on reconciliation or exact retry. Assert an
  operator-resolved publication never reports remote success and none
  of the independent active-work, transport, runner or cancellation
  requirements drop out of existing exit/cleanup checks. Record sanitized
  evidence and actual latency from the stalled-actor inspection case.
