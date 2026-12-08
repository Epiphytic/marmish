# Journal transaction for stream hold retirement

Beads `marmish-2ac`. Base
`60f6b6b116f2be83a351213e15661d3189d6c470`. The
[operator design](backlog-stream-reconciliation.md) and
[read-only inspection](stream-hold-inspection.md) define the public behavior.
This increment adds the journal primitive and two replay checks while
retaining journal format 8. Independent Agy Sonnet design approval
`ec5f17c4-5e55-4c2e-9e34-24a23933a223` followed two rounds of changes. Keep the transaction entry point behind `#[cfg(test)]`
until the owner can check transport ownership and ACK evidence in the same
turn. Do not expose a production resolution caller in this increment.

## Transaction

Use a private method on `Journal` with an exact ASCII handle, a positive
`i64` observed revision, the owner's typed `HoldOwnership` observation
and a sampled Unix second converted to a positive `i64` only for a fresh
write. Today the tests supply the observation. The future caller must
produce a fresh observation on the leased owner immediately before the
transaction, after exact available ACK settlement, with no intervening
await. The journal cannot query MDK or prove that precondition on its
own. It cannot use the watch projection or an IPC-supplied value.

Use the existing validators, typed hold fields and `Error` categories.
Read the scoped handle from the current profile in a single SQLCipher
transaction and apply these outcomes in order. ACK and operator history
are mutually exclusive states in one table. The primary key is
`(group_id,event_id)` and `handle` has a unique 32-lowercase-hex
constraint. ACK history reclamation filters only `transport_acked` rows.
Only the owner holding the profile lease may write the journal. A
SQLite busy error during transaction upgrade propagates without a
partial resolution.

1. Reject malformed input with `invalid_request` and a missing handle
   with `stream_hold_unknown`.
2. For an operator record, require a positive original revision, a later
   current revision and a positive resolution time. An invalid stored
   value, including `resolved_from_revision >= revision`, returns
   `stream_hold_integrity` before comparing the requested revision.
   Return the original
   resolution and current redacted annotations when the supplied revision
   equals the original. Otherwise return `stream_hold_stale_revision`.
   A closed typed disposition distinguishes the retry. Current ownership
   or time samples do not alter an established resolution. Clear,
   active and unknown ownership, missing time and invalid time all
   return the same redacted established resolution for the original
   revision. Input handle and positive revision checks still precede
   lookup. A retry performs no write, leaves the dirty flag untouched
   and consumes no capacity.
3. For retained ACK history return `stream_hold_already_acked` at any
   positive revision. Let the existing ACK-history retention stand.
4. For an uncertain hold, load the exact outbox key and verify that its
   current state is `uncertain` before checking revision. A different
   live state returns `stream_hold_not_uncertain`. Missing rows or a
   mismatched stream key indicate `stream_hold_integrity`. This is
   the outbox state, separate from the attached stream's lifecycle.
   Prepared and queued outbox states remain ineligible. The test-only
   primitive does not replace exact native ACK checks in the owner.
5. Reject stale revision, then return the corresponding stable error for
   active or unknown ownership. Clear ownership is temporary and applies
   to the exact handle and outbox row established during the actor turn.
6. Reuse `MarmotAppEvent::decode` and `validated_frame` to verify
   the canonical event ID, account, exact kind/tag, stream binding,
   server/client author, category and logical digest. Require a
   corresponding `stream_attempts(k,digest)` row with positive integer
   `created` equal to the authenticated local application's event time
   and a positive integer retry count. Production `queue_stream_frame`
   builds the event using exactly that attempt timestamp. The normal
   path protects the attempt while the uncertain publication exists.
   The exact-frame pending check in `stream_attempt` prevents normal
   advancement of that same digest while held. A missing, superseded
   or tampered attempt is inconsistent in this state. Return
   `stream_hold_integrity` without deleting the publication and leave
   the authoritative ACK path intact. A different digest can advance
   independently inside the existing per-stream bound.
7. Require checked revision increment and resolution time plus a count
   below 4096 retained operator records. Full capacity returns
   `stream_hold_capacity` without consuming ACK-history capacity. The
   partial digest index is intrinsically bounded by those same records.
   Never age out the operator records with stream or attempt retention.
8. Set outcome, next revision, original revision and resolution time on
   exactly one undecided row. Preserve the verified logical digest and
   closed evidence already present. Delete exactly one live uncertain
   row with the same group, event and key. An unexpected row count or
   SQL error rolls back both operations. Set `stream_holds_dirty` only
   after commit. Produce the typed redacted result from the updated row
   before commit and return it only after commit; leave the stream, runner, attempt counter, cancellation,
   slots, ACK history and child state as they were.

The durable binding is the pre-existing tuple of profile, group,
application event, stream key and canonical frame digest. There is no new
metadata column for raw native IDs or payload. Late evidence starts in a
separate phase and must be independently proved by the SDK's exact native
and application event binding. The lack of such evidence leaves the
operator record untouched.

## Replay routing

Keep the live-row ownership check in both branches of
`stream_runtime::project_stream_publication_effects` and the stream
invalidation check. Switch both the published and failed loops in
`command_runtime::project_application_publications` to a combined
exact group/event test for a live stream publication or an operator
resolution. A retired stream failure must bypass command ownership
diagnostics and any group invalidation from that loop. In
`stream_queue_publication`, suppress an exact retired group/event/key
before the 992-row threshold prune of acknowledged outbox rows and
before any capacity or eviction bookkeeping. Ignore callbacks to the
deleted stream live row until the separately reviewed late-evidence
increment. Keep ordinary group invalidation semantics and ACK history.
The event ID commits to the application account, kind, tags, content
and creation time and command and stream frames have different kinds or
tags. A genuine canonical command cannot share that event ID in the
same group with an unrelated canonical stream. The SDK callback carries
the canonical application event ID and does not give the caller a stream
key. Treat an artificial duplicate of that exact key as stream-owned
in command projection and test that it cannot resurrect a command.
Preserve ordinary command projection for distinct canonical event IDs
and the same ID in another group. For direct outbox queue calls with a
retired exact group/event but a mismatched stream key, fail integrity
before capacity bookkeeping instead of appearing to enqueue the new
binding. The retained record permanently fences that exact stream key
and digest, subject to the 4096-record capacity for operator resolutions.

`Journal::stream_enqueue_attempt` is the production caller of
`Journal::stream_attempt`; `MdkOwner::queue_stream_frame` supplies the
canonical frame and builds the outgoing event. In `stream_attempt`, check
the partial `(k, logical_digest)` tombstone index immediately after hashing
the bytes and before reading live attempts, computing retries or evicting
attempts. An exact match returns the existing no-publication result without
invoking the closure. A later event carrying the same logical frame stays
retired. A different digest or independent profile follows the existing
path. Every profile owns a separate SQLCipher journal.
`StreamRecord::key` encodes both the group and wire stream ID via
`stream_service::key`, so different groups with the same wire stream
ID have distinct `k` values. Neither fence manufactures an ACK, a remote command result or a new
attempt. Keep the outbox savepoint for ordinary frames.

## Acceptance

Use temporary SQLCipher journals and canonical frames produced through the
usual event builder. Cover exact retirement, full live outbox capacity,
immutable retry and stale revision, ACK precedence and bounded ACK history,
unknown handle/profile, active and unknown ownership, non-uncertain live
state, invalid event/category/digest/binding/attempt timestamp, signed
overflow and 4096 capacity. Inject a failure on the exact outbox delete
and prove both writes rolled back and the dirty flag stayed clear.
Assert the untouched record, live runtime, slots, attempts and their
timestamps. Exercise every owner state and invalid/missing timestamp on
established retries, unknown/malformed revisions, exact separate
command/stream effects, a full outbox, uncalled closure, untouched
attempt priority, and matching frame bytes and wire stream ID in an
independent group and profile. Test late published and failed callbacks
without any ownership diagnostic or group invalidation, a retired exact
key at prune capacity with every acknowledged row still present, a
corrupt stored original revision at or above the current revision,
and checked overflow on a new resolution at `i64::MAX`. Confirm the
single-row ACK/operator outcome constraint and ACK pruning behavior.
Test prepared, queued, missing and superseded attempts across refusal
and subsequent ordinary recovery/ACK. Test two repeated operations
through the single-writer lease with independent connections after
handoff. An unleased competing writer is outside production design;
if a SQLite contention test is included, one contender may return
busy but neither can partially apply. Verify format-8 fresh, upgraded
and reopened state and existing index definitions. Verify both replay fences
on reopen and after maintenance, including when the historical stream and
attempt rows have aged out. Check that unrelated traffic still progresses
and repeat the existing hold inspection, publication and copy regressions.
Run strict default and installed-feature Clippy and regenerate the ontology.

A later increment will add the same-UID action, no-await actor fence,
ACK-first reconciliation, exact late evidence, retry after lost replies,
subprocess crash cuts and installed tests. Keep the series on its feature
branch until those gates pass.
