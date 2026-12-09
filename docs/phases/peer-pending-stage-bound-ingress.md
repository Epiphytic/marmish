# Stage-bound offline Peer Pending ingress

Proposed successor, revision 2, for `marmish-dwt.3.4` on
`3a611d625b147a7cf868284414da67e2c63ff12e`. Keep locked upstream MDK
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2` and the existing dependency,
feature and production configuration. This design requires independent
approval before implementation.

## Scope and interfaces

[The transcript proof](peer-pending-next-exact-handoff.md#successor-after-those-gates)
authenticates the exact Offer, Consent and Delivery before native ingress.
[The no-stage controller](peer-pending-retained-custody.md) separately proves
the committed start barrier using a dummy consumer. This increment connects
those two contracts to one real native Welcome and cold joined-state readback
in an isolated Linux test. A second case proves that loss of acknowledgement
after controller commit grants no ingress. Neither case uses the installed
profile, relay, sockets, DNS, transport adapter, daemon, IPC or scheduler.
Literal `.fixture.invalid` URLs are route data. Keep native confirmation,
Active state, command authority, decline, expiry cleanup, SelfRemove,
retirement and publication outside the fixture.

The only Rust changes are test-local under the Linux gate already present in
`peer_offer_wire.rs:3–4`. Add `mod stage_bound;` to
`peer_offer_wire/consent_delivery/fixture.rs` and implement in its new child
`peer_offer_wire/consent_delivery/fixture/stage_bound.rs`. The child can call
the existing fixture helpers without widening visibility. In the parent,
factor only the minimal shared seams needed to expose the founder's returned
local `GroupId` with its Welcome and to supply the restricted ingest peeler
to the existing SQLCipher session setup. Keep the original opt-in no-ingress
test and its cases independently runnable with the same assertions. Leave
`consent_delivery.rs`, the Offer verifier, and both previous custody probes
unchanged. The existing fixtures separate transcript production from wire
verification and the successor preserves that boundary.

The locked native `AccountDeviceSession::ingest_delivery(&TransportDelivery)`
in `marmot-session/src/session.rs:1374` is available for this offline call.
The existing `peer_pending_native_probe.rs:673–695` builds an AccountInbox
delivery with native source and no endpoint, subscription, wire or group-ID
hint. That API passes audit context and the message to the engine. It cannot
establish that a physical AccountInbox endpoint received the message.
`SqliteAccountStorage::open_encrypted_with_options` and native session methods
provide typed cold inspection. The locked storage open can run migrations and
there is no read-only native open in this path. Use that supported open only
on the previously initialized fixture stage, plus a separate keyed read-only
snapshot before any new open when proving no ingress. Do not add production
visibility, imitate a native receipt, or add an MDK adapter if a gate fails.

## Prepare one exact admission

Use a fresh private fixture root and independent private directories, random
keys and accounts for each founder/recipient pair. A separate controller key,
fixture namespace, profile ID and nonzero stage generation are local to each
case. Hold the exclusively owned controller lock from creation until permit
consumption and release it before inspection reopen. The stage factory owns
the recipient directory and the key. Before offering it to the controller it
closes the preprovisioning session and captures the R3 exact file witness
(regular file, device/inode, length, SHA-256, no sidecars or descriptor). Keep
the factory object and private-directory ownership live until case teardown.
Use distinct files and no symlinks. A missing file or wrong witness stops
before ingress. There is no import or adoption path for a file or controller
from outside the owning case.

Reuse the R3 fixture producer for a real retained last-resort KeyPackage and
the two-account Current group. The group keeps the R3 name and description,
the exact ordered signed route, and the sole founder administrator. Use
`open_offer`, `open_consent` and `open_delivery` on independently produced
signed frames. Reconfirm the founder-provided message matches the checked
Delivery event ID, exact raw payload digest, expected Welcome recipient and
transport identity. Reparse the founder result's payload with the existing
Nostr DTO after that digest comparison and require equality for the whole
`TransportMessage`, including timestamp and causal dependencies. Use
the founder's returned native group ID as a separate fixture witness. It is
distinct from the signed routing group ID and is never supplied as an ingress
hint. Preserve the existing canonical, origin-as-data, time, package and
native provenance validation. The controller accepts a private typed
constructor taking the checked `Offer`, `Consent` and `Delivery`, native
stage witness and exact message. It cannot admit unchecked wire claims or
an arbitrary caller-serialized row.

Choose one epoch sample `t` for the signed positive flights and MDK's
injected maintenance clock in each case. Preserve the one-day Offer and
use Consent expiry `t + 1800` and Delivery expiry `t + 900`, assuming both
fit the real package interval. The locked mint adds 30 days to the actual
OpenMLS wall clock (`cgka-engine/src/key_package.rs:51,504`). Sample the
controller reserve wall time after that package has been created and
closed, so the actual package end can pass the prior 30-day imported
limit even when the mint crosses a second boundary after `t`. Take that
sample after wire fixture production as well, use it for the live
controller transitions and still independently enforce signed verification
time and package eligibility. The signed data and native maintenance clock
stay unchanged. Use injected samples only for boundary cases.
R3's shorter transcript expiries would fail the prior controller's 300-second
start margin. Keep the R3 fixture unchanged and use the longer times only
here. Use integer checked arithmetic with exact conversion for SQLite
integers. Preserve the no-stage contract's bounds for this one live slot:

- `provisioned = min(offer_expiry, reserved_at + 3600, package_end - 300)`.
- `hold = min(provisioned, delivery_expiry - 300, package_end - 300,
  admitted_at + 3600)`.
- `cap = min(delivery_expiry - 300, package_end - 300, started_at + 86400)`.

Pass controller samples explicitly for bounds and durable high water. Require
strictly before the applicable deadline and within native package validity
for new work. Apply the existing imported/future-skew and replay bounds,
retaining the maximum applicable Offer, Consent and Delivery replay limits
and package expiry plus skew within the prior absolute horizon. Verify
deadline/clock refusal changes no charged row or high-water value. For these
isolated cases the cap constrains admission and is also recorded for review.
There is no explicit expiry turn or release.

## Controller and permit

Create a fresh SQLCipher DELETE/FULL controller journal, distinct from the
recipient store. Use `marmish_engine::initialize_storage`, the existing
locked `open_hardened_sqlcipher` and the `fs2::FileExt` exclusive lease
pattern from `peer_pending_retained_custody_probe.rs`. Validate mode, exact
schema tag and fixture context before transactions. Use a separate table
inventory and private types for a native-stage fixture. This controller never
opens a no-stage journal, accepts a no-stage token, or exposes expiry or
disposal. Reopen without CREATE, reject absent/empty or wrong-context files,
and expose only an inspection type. Keep this separate from ordinary profile
format and migrations. An independently typed class and singleton charged
row suffice because the fixture has exactly one stage per controller. It can
neither release its charge nor replace or allocate another stage.

Persist bounded canonical commitments, never keys, plaintext MLS or raw
transport frames. Bind all of the following in the checked immutable tuple:

- Controller profile/account/namespace, stage generation, device/inode and
  pre-ingress size/digest, founder, recipient, purpose, room ID, native group
  witness, signed transport group ID, ordered canonical route.
- Offer ID and rumor revision, checked Consent and Delivery rumor revisions,
  signed time bounds and replay cutoff, package event ID/reference/slot,
  signed package artifact digest, native package digest and validity interval.
- Delivery carrier ID and raw digest, exact nested Welcome event ID and raw
  digest, native Welcome rumor ID and normalized payload digest, native
  transport source and Welcome envelope recipient.

Under `IMMEDIATE` transactions reserve `Provisioned` with the stage/package
coordinates and charge. Freeze the checked Delivery and deadlines as `Held`
using an exact whole-tuple comparison against the existing reservation.
Fresh start performs the guarded `Held → JoinStarted` update for exactly one
charged row in the same transaction as advancing the high-water mark. The
predicate compares the exact canonical stage and admitted candidate BLOBs,
namespace, class, generation, stored hold deadline and live charge, then
checks the current time against that deadline and the computed cap. Use the
same canonical typed encoding for writes and comparisons. A mismatch, exact
repeat, rolled-back write or non-singleton update creates no authority and
does not update retention.

Return a borrowing, private non-`Clone` permit only after a successful
commit acknowledged to the fresh owner. The single consumer takes it by
value. Verify the exact closed stage and message at use. Increment the
native-call count immediately before calling the locked ingestion API.
The permit constructor lives at the acknowledged CAS boundary. The
inspection owner has no start/permit API. Reply loss after a committed start,
or any uncertain `COMMIT` result, emits no permit and poisons the fresh
owner. The poisoned owner refuses further reads, writes and permits.
Inspection reopen requires dropping that owner, reacquiring the same
exclusive `fs2` lease, and reopening the exact journal with the surviving
fixture context and key. Keep the lease until the inspector closes. A reopened
`JoinStarted` or `Held` row cannot authorize a retry even if the native store
is still unjoined. There is no rollback, rewind, release or reconstruction of
the permit after loss. In particular a durable start with a lost permit may
produce zero calls. This measures controlled close/reopen with a surviving
test harness, not process death, power loss or atomicity across controller
and MDK databases.

## Native ingest and observation

Use the permit to open the verified original stage for the sole writer turn.
Implement a new provenance peeler based on the R6 exact-candidate boundary
(`peer_pending_native_probe.rs:543–607`) and the R3 verifier's provenance
checks (`consent_delivery.rs:432–449`). Extend R6's candidate with the exact
transport source and check it alongside the envelope, MessageId and raw
payload digest. Inside the wrapper's `peel_welcome`, call the inherent
`NostrMlsPeeler::peel_welcome_with_provenance` at the locked MDK
`transport-nostr-peeler/src/peeler.rs:218`. Before returning the peeled
Welcome, compare the peeled sender to the checked founder,
`provenance.key_package_event_id` and the peeled Welcome's package event ID
to the checked Consent, `provenance.rumor_event_id` to the checked Delivery,
and the SHA-256 of the exact normalized Welcome bytes to the checked
Delivery digest. Refuse group peeling and both group and Welcome wraps,
including `wrap_group_message_with_metadata` and `wrap_welcome_with_metadata`.
The locked trait defaults delegate these wraps to the refusing base methods
(`traits/src/peeler.rs:129–151`). Use the configured Current session,
same-account proof signer, default components plus Nostr routing, and fixed
maintenance clock/jitter from the existing fixture. Set the delivery fields
as in the earlier AccountInbox probe, with no transport endpoint hint or claim
of physical origin. Call `ingest_delivery` exactly once with the verified
message, require `Processed`, a persisted object, no valid proposal groups,
and no publication, queued or convergence work. Require one expected
`GroupJoined` with the native group ID, authenticated MLS founder and
`explicitly_confirmed: false`. Capture the writer's joined epoch pin and
own-leaf hash for exact subsequent comparison, then close and check the
stage before cold readback. Only the successful permit-consuming writer
turn yields a private non-`Clone` post-ingest outcome after those checks.
It binds the exact stage witness, candidate and joined evidence, and carries
no live native handle. A failed or ambiguous writer outcome grants no native
readback authority in this fixture.

Consume that outcome by value in the sole observer entry point before
opening a fresh keyed session on the same checked closed file. Only this
entry point may open the typed native observer. It returns exactly one
fixture Pending receipt on success and never exposes the session to the
caller. A failed observation consumes the outcome too and cannot retry.
Controller inspection, a stored row and the returned Pending receipt cannot
construct an observer or reconstruct the outcome. Use an observer peeler
that rejects all input and egress. Compare the durable
`MessageState::Processed` record via `MessageStorage::get_message` including
exact stored raw transport and digest, the Welcome event-ID ingress dedup
marker via `MessageStorage::has_ingress_dedup_marker`, the singleton
persisted application receipt, the Current group name and description,
exact ordered route and room,
canonical two-account roster and founder-only administrator, active local
leaf, joined epoch and own leaf hash against the writer's observations.
Use `group_record`, `app_component`,
`canonical_group_membership`, `admin_pubkeys`, `epoch_pin` and `own_leaf_hash`
as in `peer_pending_native_probe.rs:790–862`. The locked join transaction in
`cgka-engine/src/group_lifecycle.rs:1926–1978` writes the processed message,
ingress dedup markers, pending application event and consumed package
lifecycle. The exact lifecycle reference and consumption timestamp must
match, and the same sole last-resort bundle and signed artifact remain.
Compare zero publication, promotion, replacement and retirement attempts.
Cold session opening may replay the same singleton pending receipt in its
first drain. Require that exact replay, an empty second drain and no new
effects. Never acknowledge or confirm the application event. Close the
observer explicitly, capture the final closed-file witness and use a fresh
keyed read-only copy to record the joined SQL observations. Require one
expected group, processed Welcome and pending event, the exact event-ID
ingress dedup marker, and one lifecycle row. Retain the exact matching row
coordinates and record bytes or digests in fixture memory for comparison.

The SQL controller stays charged at `JoinStarted`. Qualified observation
returns a fixture-only Pending receipt. Unqualified or absent observation
leaves the stage fenced under the same charge. No fixture operation creates
Active Peer state or any execution grant. There is no authority promotion
API, and the only durable inventory belonging to the fixture is the
controller and native stage. Do not claim coverage of production policy or
installed profiles from their absence in this fixture.

## Required checks

Use one ignored current-thread test `peer_v2_stage_bound_pending_native`
under the new child, serialized and separately selectable. Before the
positive start, mutate the bound stage identity and one complete candidate
coordinate independently, then check exact-Held deadline and clock rollback
refusal. Require no permit or native call, and an unchanged row, high water
and closed file in each case. Then perform one valid call and check the
cold typed receipt above.
With the fresh controller dropped, reopen for inspection and present both
the exact authenticated replay and an authenticated rewrap with the same
rumor revision and different carrier ID/digest. Return evidence of the
existing charge and no permission; distinguish exact replay from the changed
carrier collision. The call count stays one. Verify the post-observer
closed-file witness is unchanged after replay and rewrap and compare the
joined SQL observations with a second keyed read-only copy of that closed
file. These checks use the `Stage::inspect_copy` pattern and joined counts;
never open a second native observer session. Test from the same transcript
that the replacement coordinates never acquire a second permit. Before
joining, a separate keyed read-only snapshot confirms no group, processed
Welcome or pending event and an unconsumed exact package.

Use a separate authentic pair and native stage for simulated acknowledgement
loss after the start commit. Follow the same journal code path and bound tuple
flow as the positive case with a fresh journal file, key, namespace and
generation. The cut occurs after the successful SQLite commit and before
constructing a permit. Before dropping the poisoned owner, verify that its
read, write and permit paths all refuse without further database effects.
Reacquire the exclusive lease on inspection reopen and require exact charged
`JoinStarted`, no permit, zero ingest calls, unchanged original file witness
and a keyed read-only copy confirming no native join and exact unconsumed
state. The inspection type can only report the charge or refuse a mismatch.
Cover wrong controller namespace or class through exact open refusal, with
the candidate DB unchanged. An earlier synthetic no-stage fixture remains
ineligible.

Keep the fixture state until assertions finish. After the handles close,
ordinary owned temporary directory teardown removes only disposable test
state. It does not discharge the controller row as a product capability.
Capture sanitized author and reviewer evidence with baseline, lock,
staged tree, case/call counts, cold native and controller observations,
elapsed time, and network syscall evidence. Use an offline locked build,
external `timeout --kill-after=5s 420s`, cooperative checkpoints between
bounded SQLCipher stages and an elapsed assertion of at most 180 seconds
inside the opt-in test. Check the opt-in status, original exact R3 transcript,
the no-stage controller proof and Offer tests, strict native all-target
Clippy with `installed-checks`, scoped formatting, staged whitespace and
ontology. Trace the exact fixture with no IP network calls. Stop for review
if the locked native API cannot produce the declared typed receipt, the
existing test gate or fixture bounds cannot be preserved, or validation
would require a live endpoint. Physical origin, installed path, decline,
expiry and retirement still require their own reviewed increments.
