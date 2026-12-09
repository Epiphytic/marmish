# Durable Peer custody admission and start barrier

Proposed first custody increment for `marmish-dwt.3.4`. Baseline
`c9e602537c8b20a46e61ce9ab4362e7c951c9878` with locked upstream MDK
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2`. Start implementation only after
independent approval of this increment.

## Evidence and boundary

The [R4 preflight](../validation/peer-pending-native-spike.md) correctly
stopped at the former requirement for bundle disappearance. The
[R6 fixture](../validation/peer-pending-native-retained-package.md) supersedes
that acceptance criterion and the same assumption in the R4 later-custody
proposal. R6 observed consumption on the exact pending lifecycle entry, the
processed Welcome, the pending application receipt, and the continued
presence of the same sole usable last-resort bundle. The locked native
source (`cgka-engine/src/group_lifecycle.rs:1940–1981`) places those state
writes in a single transaction. R6 also
qualifies the recovery observation of the exact stored `GroupJoined` replay,
with an empty second drain and no new distinct or publication effects.
Production custody will need local retirement to contain the retained bundle.
Local retirement does not change the other party's MLS membership. R6 uses a
surviving process witness and therefore leaves persistent one-attempt admission
unproved. Its alternate native Welcome uses the same founding package inputs
and carries the same transport event-ID claim. An independently decoded MLS
reference and actual native reuse are outside that proof.

There is a viable seam ahead of any native await. The sole R6 `Owner::ingest`
call makes `Owner::begin` check an exact candidate before invoking
`AccountDeviceSession::ingest_delivery`, and `Observer::inspect` separately
reads existing evidence. Replace that logical barrier in a new isolated
journal qualification using a counted dummy consumer only. The existing R6
fixture and both immutable R4 plans stay byte-identical. The
[Offer verifier](peer-offer-wire-foundation.md) authenticates only a test-only
Offer and the signed route. Physical origin, the full Consent/Delivery
transcript, real package provisioning and native ingest need separate
proofs before the journal can be mounted. This increment has no socket,
client/daemon/IPC path, production module, active state, command grant or
publication. Add a private `peer_pending_retained_custody_probe` module in
`crates/marmish-native` under `#[cfg(all(test, target_os = "linux"))]`. Put
the focused cases under one test named `peer_pending_retained_custody`
with `#[ignore = "serial offline Peer custody qualification"]`. Use
existing locked dependencies.

## Journal and owner

Use a fresh controller SQLCipher file in an owned temporary directory. It
is independent of the isolated stage that will eventually own MDK and of
both ordinary `journal.db` and `mdk.db`. Use the existing
`marmish_engine::initialize_storage` barrier and the
`SqliteAccountStorage::open_encrypted_with_options`/`open_hardened_sqlcipher`
contracts exercised by R6 as the reference for explicit keyed opens. The
controller uses the native hardening helper on a checked non-symlink
controller path, requires keyed schema access, and configures DELETE and
FULL. Check `PRAGMA journal_mode` and `PRAGMA synchronous` on the same
controller connection before any mutation. Verify its schema version and
exact fixture profile/account on reopen.
Use a random fixture root key with a distinct controller HKDF label, and
prove a separate context yields a different key. Production key derivation,
the durable profile manifest and stage filesystem ownership are later work.
The fixture holds a single exclusive lifetime lock over create/open, all
transitions and permit consumption, using the existing `FileExt` lock pattern
in `identity.rs::ProfileLease::acquire`. Use an owned lock file and a fixed
fixture profile context on reopen. A `ProfileLease` without a manifest draws
an ephemeral ID, so it cannot supply the round-trip identity in this test.
Keep create-new and reopen separate. Reopen uses read/write without CREATE,
refuses an empty or missing file before opening it and refuses wrong-key
or incomplete schema before writes.
Use `rusqlite::TransactionBehavior::Immediate` for state, uniqueness and
capacity changes. Finish the transaction before returning any permit.

The fixture supplies private stage, Offer and Delivery witnesses with the
shape below. Their constructors are test inputs only. Persist canonical
typed coordinates and digests, with exact comparisons over all fields.
No plaintext transport, MLS data, secret keys or synthetic physical-origin
claim enters storage. Treat each hash as a commitment to prevalidated bytes,
whose reauthentication from encrypted transcripts is a later mount gate.

- Immutable stage identity includes profile/account, nonzero fresh random
  stage generation, canonical inviter, signed Offer ID/revision, Peer
  purpose, room/transport group, local fixture origin binding, exact package
  ref, signed package event ID/slot/digest, validity and Offer replay bound.
- Admission freezes the exact Delivery and Welcome event IDs, distinct
  raw carrier/Welcome and MDK payload hashes, and recipient/envelope
  coordinates. Compare the full stage identity and package commitment before
  admitting. The test uses one canonical configured WSS route as data.
- Enforce separate uniqueness of generation, Offer selector, package ref,
  Delivery ID and Welcome ID per profile with typed constraints or unique
  indexes. Full duplicate equality is inert and tested before deadline
  classification. A collision with any differing bound field refuses and
  mutates neither a row, the clock mark nor its retention.

## Transitions and charge

This slice begins from a fixture `Provisioned` seed with bounded checked
deadlines and no stage file. It models reservation charging and the handoff
barrier. It does not implement real provisioning or physical retirement.

| State | Checked transition | Durable result |
| --- | --- | --- |
| Empty | Seed exact fixture stage under both quotas and before the provisioned deadline | `Provisioned`, active and history charged |
| `Provisioned` | Supply matching case-bound Delivery before the provisioned and hold deadlines | `Held`, exact commitments and frozen hold deadline |
| `Held` | Guarded update of one exact Held row strictly before its hold deadline | `JoinStarted`, immutable start time and Pending deadline cap. Return one live permit only after commit |
| `Provisioned` or `Held` | Explicit owner expiry turn at or after the applicable deadline | `Expired` with sticky replay history, active charge retained pending disposal |
| `JoinStarted` | Reopen or lose the permit before consumption | The committed state is inspection-only. Never reissue a permit or rewind to `Held` |
| `JoinStarted` | Dispose the interrupted fixture generation with the exact local no-stage witness | `RetiredLocal` before the cap, `Expired` at or after it. Release only its active charge |
| `Expired` | Verify its same local no-stage witness | Release only that active charge |
| Released | Trusted owner maintenance strictly after the replay cutoff | Delete at most 64 exact released rows per turn |

Capacity follows R4's unknown partition. Cap one active slot and 256 retained
history rows per profile, and four retained rows for the same inviter. Check
capacity in the same immediate transaction as reservation. A conflict or
saturation does not evict a row or extend a tombstone. History includes all
unreleased, blocked and released rows until eligible reclamation. This slice
allocates only that partition. The separate future local reservation class
and its larger protected capacity stay outside its API. `Declined` and its
24-hour cooldown are also outside this slice.

Require checked R4 time arithmetic. The fixture simulates the reserve wall
time, signed Offer timing, package lifetime and local samples. The seed
requires `offer_created_at <= now + 300s`, the one-day Offer lifetime,
`now < offer_expiry`, and live package validity. Derive the seeded
`provisioned = min(offer_expiry, reserved_at + 3600s, package_validity_end - 300s)`.
Require each phase's local time to be strictly earlier than its deadline
when accepting new work. At admit freeze
`hold = min(provisioned, delivery_expiry - 300s,
package_validity_end - 300s, admitted_at + 3600s)`. At start freeze
`cap = min(delivery_expiry - 300s, package_validity_end - 300s,
started_at + 86400s)`. Enforce the R4 30-day imported time limit and 31-day
plus 900-second absolute replay horizon. Store the maximum applicable
Offer/Delivery replay bound and package expiry plus skew. Owner time samples
below durable high water refuse any time advance or time-based transition.
Update the clock high-water mark in the same transaction as each
successful time-based transition or explicit local maintenance turn.
Refusals, exact repeats, and rollbacks leave the mark unchanged.
Use deterministic elapsed time for clock boundary tests, without adding a
service clock, automatic timer or reanchor. Production wall/monotonic drift
and reopen quarantine handling remain prerequisites for mount.

Perform the start CAS using `UPDATE ... WHERE state = 'Held' AND ...`.
The predicate checks the profile/account, exact generation, every frozen
stage and Delivery/Welcome bound field, held deadline and unreleased
charge. Enforce `now < hold_deadline` from the checked sample in the same
transaction. Require exactly one changed row, then commit the update and
clock mark before constructing a permit. A zero-row update returns no
permit. Any impossible multiple-row update fails closed and rolls back.

A private, non-clone permit borrows the live checked owner and binds the
exact stage and candidate. The sole dummy handoff consumes it synchronously.
Neither journal inspection nor reopen can construct it. Do not serialize
it or accept a row's `JoinStarted` state in its place. A failed or uncertain
COMMIT gives no permit and poisons the owner immediately. The poisoned
owner refuses further reads, writes or permit operations. Drop it to
close the database and release the lock, then reopen and inspect durable
state. A durable start with a dropped permit can lose the
invitation and remains fenced. This gives an at-most-one handoff property,
including the deliberately allowed zero-call result. It gives no atomicity
across SQLite and MDK and no claim of power-loss durability.

No stage pathname, stage constructor or deletion operation exists in this
increment. The private fixture stage factory is the sole constructor of
the no-stage seed. Seed commits an immutable `FixtureNoStage` class and
factory namespace alongside the profile/account and generation. Opening
the journal checks that namespace against the local fixture factory held
outside the database. On reopen the same factory can mint an opaque
disposal witness only from a checked row from its own namespace with the
durable `FixtureNoStage` class. That class is never available to a real
stage, and the factory has no way to create a stage or open native handles.
Release compares the witness's exact namespace, profile/account,
generation and class against the charged row in the same transaction.
A witness for another generation and a missing or conflicting witness
leave charge unchanged. Future file-backed custody needs committed
retirement intent, checked file identity and sidecars, directory sync,
release and independent recovery evidence before any equivalent real-stage
release can be exposed.

## Acceptance evidence

1. Reopen the actual encrypted file at `Provisioned`, `Held`, and
   `JoinStarted`. Refuse a different key, profile/account or factory, a
   deleted or empty file, and missing or partial schema. Prove reopen
   never creates or initializes a replacement. Check DELETE and FULL
   directly and verify no ordinary profile, stage files, sockets or
   credential lookup.
2. Use two contenders for the same Held row. The first checked owner
   commits and retains the live borrow. The second owner is refused by
   the lock during that borrow. After the first drops the lock, the
   second reopens and gets no permit from the committed `JoinStarted`.
   Check the CAS independently against stale state, identity and bound
   fields. Inject rollback before commit, an uncertain COMMIT result,
   interruption after commit before handoff, and interruption after the
   dummy handoff before reply. Assert a poisoned owner does no further
   work. Committed starts produce zero new permits on reopen. An actual
   rollback to `Held` allows one later start.
3. Test exact repeat under deadline and after release, conflicting selectors,
   package ref, Delivery/Welcome ID, payload/digest, account, generation
   and route, cross-stage attempt, cutoff equality, backwards sample and
   overflow. Assert refused writes leave state, counts, deadlines and the
   clock high-water mark unchanged. Test each `min` input as the limiting
   term in the pure arithmetic, then test reachable limits and ties in
   journal transitions. A coherent Provisioned seed already caps hold at
   the package deadline and at reservation plus one hour, so those terms
   need not be independently limiting in reachable admitted state. Test
   equality and plus one second for the 30-day import limit and 31-day
   plus 900-second absolute horizon. Use the arithmetic helper for the
   latter boundary when tighter signed-time limits make it unreachable.
   Confirm the fixture cannot seed a deadline above the R4 formula.
4. Exhaust the active slot, four-per-inviter and 256-profile history bounds;
   show repeat traffic cannot consume more. Dispose only the exact empty
   fixture generation. Test missing/mismatched witness, repeated disposal,
   unchanged charge on witness refusal, rollback, reopen after disposal,
   and a distinct eligible generation after release. Reclaim at and immediately
   after cutoff, up to 64 rows, leaving all charged or unexpired rows intact.
   After reclaim, re-seed the same Offer and verify the trusted time gate
   refuses it with its old uniqueness row absent.
5. Run the exact finite offline test against the unchanged lock. The
   default filtered run must report it ignored. Run the non-test library
   check, scoped rustfmt, strict workspace Clippy, staged ontology check
   and exact Claude code review. Publish only sanitized counts,
   dispositions and timings. Move next to independently reviewed exact
   Consent/Delivery and owner origin proofs, then revisit real stage storage
   and native handoff. This slice makes no installed Pending claim.

```sh
timeout --kill-after=5 420 cargo test --offline --locked -p marmish-native --lib peer_pending_retained_custody_probe::peer_pending_retained_custody -- --ignored --exact --nocapture --test-threads=1
```
