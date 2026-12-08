# Stream hold retirement on the leased native owner

Revised design for `marmish-2ac` on the independently reviewed journal commit
`b4addcc74c9c3df955f4177daebd3cd6ffe0c697`. Claude Code Sonnet reviewed the
initial owner proposal in session `cb7479f9-bc88-4e05-8db8-c8eceea7ed00`.
This phase adds a test-only owner operation with no CLI, IPC, storage format
change, or change to ordinary scheduling.

## Validate before the owner turn mutates state

Read current hold and publication rows directly from the leased journal
under the owner turn. Share read-only helpers with the journal resolver for
handle syntax and lookup, resolved and acknowledged outcomes, current revision,
outbox key and state, bound account, decoded frame/category and digest, attempt
identity and checked revision. Carry the native application coordinates and
any stored evidence together. A missing or mismatched binding fails before
native reads or writes. Keep the existing journal-only error precedence
for its callers. In this new test-only owner operation, finish all binding
validation before classifying native work. Exact resolved retries return
the immutable result without reading native state or any clock.

Extract a side-effect-free per-binding observation from
`settle_stream_hold_observations`. Reuse the existing matching and
classification for duplicate/conflicting event IDs, retained fanouts,
queued intents, cancellation and groups in recovery, unhydrated or
quarantined states. Absence can support a clear finding only if recovery,
possible surviving work, unhydrated and quarantined flags are all false.
The watcher remains a projection. Sample the deadline immediately before the
first mutation in the synchronous owner turn. Once admitted, finish local
bookkeeping in the same turn without awaits or a second deadline decision.
For tests, route both branches through one checked pre-mutation wall sample.
Pass its milliseconds to a private test-only wrapper around
`stream_publication_state_at` for ordinary ACK. Convert the same sample to
Unix seconds for the existing resolution transaction. A bad clock sample
leaves both stores unchanged.

## Choose exactly one branch

- **Ordinary ACK takes precedence.** Require one exact matching fanout in the
  unfiltered native inventory, with the same group, application ID, native
  ID and published evidence facts. Treat a collision by either application
  ID or native ID within the group as disagreement. An unhydrated, recovering
  or quarantined group, conflicting/queued work, or a non-acknowledgeable
  fanout leaves the hold untouched. Check positive acceptance, complete fanout
  and non-Pending MLS state before mutation. A retained fanout is ACK work
  even though retained work prevents operator retirement.
- **Operator retirement.** If neither retention nor committed ACK evidence
  exists, require a fresh Clear ownership result and the existing retirement
  transaction. A cancelled publication follows the existing cancellation
  classification. Record no ordinary ACK for mere absence. Expired or unknown
  proof leaves both stores unchanged.
- **Recorded evidence with missing retention.** The test operation can retry
  ordinary ACK only with an in-memory exact completion witness from this owner
  proving that it saw the retained fanout before its own local ACK and its
  absence after. Bind the witness to the validated handle, revision and full
  publication coordinates and evidence. Without the witness return unknown.
  The existing ordinary reconciliation, including restart behavior, stays
  unchanged in this phase.

For the ordinary ACK branch, derive missing `PublishedEvidence` from the
exact current fanout using the established reconstruction fields. Preserve
matching committed evidence. Refuse malformed, partial or contradictory
evidence. Persist derived evidence with the publication still uncertain
before invoking the native ACK. If this write fails, do not invoke ACK. Call
only synchronous `acknowledge_published_app_messages`. Compare the unfiltered
native inventory again. Require disappearance of the exact fanout and
absence of matches by either ID, with unrelated rows unchanged. A return
of `Ok(())` alone is not proof. An ACK error or an unproven disappearance
retains the committed evidence with the uncertain hold. A subsequent turn
with matching retained work can retry the ACK. Freeze the exact completion
witness after observing deletion and before writing the journal ACK. If that
journal write fails, the same live owner may retry it using the witness.
A new owner never reconstructs this witness from missing retention. The
fault fixture must inject failure after observed deletion and prove this
in-process retry path without claiming a new cross-process guarantee.

Return separate finite outcomes for newly observed transport ACK and
newly recorded operator resolution and preserve established repeat/refusal
dispositions. Apply the normal journal `acked` transition in the ACK branch
and the existing test-only resolution in the Clear branch. Refresh the read
projection only after the committed disposition. Do not call the broad
stream reconciliation path, publish, drain, cancel, or handle late evidence.

## Validation

Use disposable two-account native fixtures. Check ordinary ACK precedence,
unacknowledgeable fanout (zero acceptances, incomplete, MLS Pending), failed
ACK, missing evidence reconstruction, injected post-ACK journal failure,
bad clock, and expiry before any mutation. Exercise stale, unknown,
already-ACKed and resolved retries before native effects. Cover queued and
cancelled work, detached Clear retirement, native ID conflicts and duplicate
fanouts, recovery, unhydrated and quarantined groups, capacity and revision
overflow. Verify the committed results after reopen and exact repeats of
resolved holds. Snapshot unrelated fanouts in the same and other groups,
queued intents and hold cancellations. A test-only publisher counter must
show no attempted send. Check the live stream and runner state, ordinary
no-drain behavior and affected read projection. Use strict default and
installed-checks Clippy and record the focused SDK owner tests.

Request independent design approval before implementation and exact-code
review afterward. Same-UID mutation IPC, lost caller replies, cross-process
crash cuts, restart proof beyond existing recovery, and late native evidence
remain separate work.
