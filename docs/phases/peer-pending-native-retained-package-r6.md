# Peer Pending native qualification with retained KeyPackages

Proposed R6 design for `marmish-dwt.3.4`. The [R4 preflight receipt](../validation/peer-pending-native-spike.md)
records why the prior approved fixture stopped before coding. Claude Code
Sonnet reviewed R5 in session `dbf45ffa-5656-4066-aa3d-2ee40002cefd`,
confirmed the retained-package contract, and required exact publication
inputs, a defined clock domain, and a reproducible alternate Welcome.
Implementation awaits independent review of R6. The pinned R4 base design
and preflight receipts have SHA-256 digests
`711cac6fc3dce132295b5d0a2f44e3c6a364197645cfc3d9450b69364f731a6b`
and `2f2659da3345de003e765cf132de13d06a6665729f176cd8ad1b19eac221cad5`.

Use published Marmish baseline `2805eed7f6f47cd5b6ab9ac9be360409f92ea96f`,
locked upstream MDK `8abc51befbf71a1ae3bdbb25eb0860c731e75db2`, and the
same dependency and Git checks as R4. Current upstream master audited at
`ab1707f7260ae7041728cf6140931ab7c3bfa85e` has the same ordinary
last-resort behavior. Its new ReInit-only, sibling and ciphersuite lifecycle
APIs are outside this fixture. Do not change Cargo, the lock, migrations,
production visibility, normal routing, session defaults, package type,
membership, approvals, configured trust or native join semantics.

## Offline implementation boundary

The only allowed Rust changes are a private declaration gated by
`#[cfg(all(test, target_os = "linux"))]` in
`crates/marmish-native/src/lib.rs` and its new sibling
`crates/marmish-native/src/peer_pending_native_probe.rs`. No ordinary
profile, keychain, adapter, relay client, resolver, socket or runtime route is
available. Use the literal `wss://peer-probe.invalid/` only as fixture
routing data. For each stage, read Unix epoch seconds once just before
staging and use that value as the fixed injected clock for every session
in its case. Use a deterministic fixture jitter source. The injected clock
supplies event creation, refresh scheduling, joined and consumed timestamps.
OpenMLS generates the lifetime and validates it using native time. Assert
that the injected time is within the generated package lifetime. Compare the
event creation timestamp with a fresh native time reading and require it to
be within the production future-skew bound. If these time domains diverge,
report the gate and stop. Gift-wrap signing noise and OpenMLS entropy remain
native. Use a fresh random SQLCipher key and private temporary folder for
each isolated store, including each recipient case. Store the controller
witness outside the stage in fixture memory.

For each initial stage, use `AccountDeviceSession` directly with the
Current protocol, Nostr peeler, same-account Nostr proof signer, and
`default_group_components()` plus `NOSTR_ROUTING_COMPONENT_ID`. Copy only
the inaccessible, pure steps from `mdk_adapter.rs:688–702,710–744,749–774,
946–957`. Call native `stage_key_package_replacement` under the declared
fixed clock. Pass a fresh `KeyPackageLifecycleState::slot_only` with slot
`peer-probe-slot` and one fanout target at `wss://peer-probe.invalid/`
with zero attempts. Build the kind-30443 event in memory with that single
endpoint, `NostrKeyPackagePublication::to_event_at`, and the copied signer
steps. Persist the artifact in the pending replacement via the typed
`put_key_package_lifecycle`, mirroring just the offline half of
`marmot-session/src/runtime.rs:1501–1555`. No publisher object is needed.
The local fixture has exclusive use of a new stage across these steps.
This sequence does not establish the atomicity of signing and its local
write across a production crash. If a required API rejects these declared
inputs, record the exact failed gate and return for review.

Verify the artifact signature, event kind, author, event ID, slot, native
bytes, credential proof, exact OpenMLS reference, Current profile and
validity. Use the authored event ID in the founder's `KeyPackageSource`
and required Welcome tag. Confirm via native storage that the pending
record has that exact ref, content and event ID, unconsumed lifecycle and
zero publication attempts. The only durable usable bundle is that same
last-resort package. Verify the same prejoin state after an explicit close
and reopen. Receipt sizes separately cover native MLS package, signed event,
MLS Welcome, transport Welcome payload and combined relevant bytes.

Create a two-account Current group with `marmish/peer/1/<fixed-case-room>`,
description `marmish-peer/1 peer transport`, and the exact encoded
`NostrRoutingV1` containing the case transport group ID and fixture URL.
Provide exactly the founder as admin. Take the one recipient Welcome from
native founding effects. Retain the account, local and native group
coordinates, envelope, MessageId and payload digest as local fixture
witnesses.

## Admission and native state

For each bounded case, bind a unique stage generation and native package
ref to one expected exact candidate envelope, message ID, complete payload
digest and local recipient. A non-clone fixture owner grants one
`Eligible → Started` transition before calling native `ingest_delivery`.
Do not grant it during qualification or from a readback observer. A
fixture-scoped proof-only observer can inspect results but has no ingest
entry point. No candidate starts a second attempt, including after
injected loss of the result after join, qualification failure, native
error, refusal, or retirement. Recovery constructs a new observer using
the surviving controller witness. It can return exact already qualified
evidence or inspect and qualify existing closed state. Missing or
inconsistent evidence holds the stage for cleanup. It never reconstructs
an eligible grant. Duplicates, changed envelope/digest/ID and cross-stage
attempts produce no second call. Compare call counters before and after.
The controller survives the simulated loss. This proves an at-most-one
native attempt with readback recovery, only within the fixture process.
The engine also deduplicates Welcome content IDs. The fixture fence runs
before native ingest and therefore does not exercise the engine's native
duplicate disposition.

The attempt uses a one-message peeler that asserts the exact envelope,
message ID and payload digest before delegating to the real Nostr peeler.
Group peel, wrap or unexpected inputs fail. For mutation and wrong
recipient cases, test the outer owner gate and independently exercise the
lower bound by calling the guarded peeler directly, outside any native
ingest. Use the isolated recipient's peeler for a valid envelope wrapped
to another recipient to confirm the cryptographic rejection separately.
Do not bypass the owner to invoke native ingest on refused material. Require native state before and
after still has no usable join, no Processed candidate and the same
unconsumed package. Track any actual refusal records separately.

Require Processed, persisted input, empty valid proposal groups and no
publication, outbound queue or convergence effects. Check exactly one
GroupJoined with matching native group ID, `via_welcome`, expected
MLS-authenticated welcomer and `explicitly_confirmed == false`. Validate
actual stored raw transport digest and payload, singleton pending
application receipt and sole Current Peer group. Verify routing, founder
admin, exact canonical membership and own active leaf. On exact positive
post-join state require the same sole last-resort bundle to remain and the
same lifecycle pending entry to mark that exact ref as consumed. Assert
zero replacement, promotion, publication or retirement attempts against
the package. Durable inventory confirms the private bundle remains present
until stage retirement. The fixture does not independently exercise reuse
of that bundle in native ingest. Never invoke an MDK
delete, promotion or expiration helper to manufacture this observation.

Use isolated stages for a genuine expected founder, a genuine Welcome
re-sealed by an unrelated disposable transport signer, a genuine wrong
MLS founder, a mutated payload and a wrong recipient. Re-sealing uses
unchanged authenticated MLS Welcome bytes with a different NIP-59 seal
signer. It preserves the real MLS welcomer reported by the locked engine's
`group_lifecycle.rs:1688–1700`. The wrong founder genuinely joins under
native rules and is then rejected by fixture comparison before qualified
readback. Record its local membership and exact consumption marker and
retire it. For the positive case, use a separate founder store to create a
second Current group with distinct group coordinates and the exact same
validated recipient KeyPackage bytes and `KeyPackageSource` event ID.
Use the native founder's alternate Welcome. Verify with the real peeler
that it opens for the intended recipient and carries the same event-ID
claim. Record equality of the founding package inputs and verify the two
Welcome payload digests differ. The peeled event ID is a transport claim.
The fixture does not decode an independent MLS KeyPackage reference from
the Welcome. Submit the alternate artifact to the positive stage's
already-started fence and verify no second native ingest. The fixture cannot
change the founder's MLS membership, even after retirement or rejection.

## File handling and local retirement

Carry forward R4 DELETE/FULL options on every native open through one helper,
same private byte-copy before cold reopen, read-only keyed schema query
and `PRAGMA journal_mode`, WAL refusal case, wrong-key refusal, clean
sidecars, closed stage/probe FD and new socket checks using `/proc/self/fd`,
and 16 MiB closed size bound. Cold inspection compares native state before
and after the readback and must see no new application output. SQLCipher
FULL is requested and source-inferred. Original bytes may change on
legitimate native reopen. Observed descriptor closure is separate from
proof of SQLCipher flush or fsync.

After explicit closure, verify the exact reserved stage path and
device/inode/size/digest, absence of sidecars and no surviving descriptor.
The controller moves the witness to retirement intent before it allows
the guard to unlink. The witness refers to a direct, owned temporary
child; the private fixture directory has one owner and no concurrent
writers, native handles or untrusted path arguments. Revalidate immediately
before unlink, sync the owned parent directory and check absence before
local release. A changed/replaced file is refused untouched and the fixture
state remains charged/blocked. Arrange that negative by substituting a
known fixture file while retaining the original inode under another owned
name. The test cleanup guard independently owns the whole temporary root
and removes it only after evidence capture. The final retired witness
continues to refuse an exact replay. Scope omits durable tombstones, true
process-restart/cross-process ownership, crash or power-loss recovery,
file-race defense outside the owned fixture, secure erasure and remote
SelfRemove or membership reduction.

## Exit criteria

Run serial Linux with existing locked dependencies, external `timeout 420`,
finite fixture ownership and scoped panic/timeout cleanup. Run the focused
offline test with `--test-threads=1` for isolated descriptor comparisons,
non-test library check, rustfmt and strict workspace Clippy. Compare Cargo
and scoped Git state, and use `cargo tree --locked -p marmish-native -e features,dev`
to check the test build does not activate the storage feature that relaxes
the requested options. Record sanitized
per-case disposition, bounded artifact and closed database sizes,
elapsed time and peak RSS. Report a failed gate instead of silently
changing a native assumption or the acceptance criteria.

The reviewer must independently verify the copied offline signing/config
steps, consumed-but-retained oracle, true one-attempt and lost-result fence,
each negative's intended layer, retirement evidence and exact code paths
before implementation. After implementation request a separate exact code
review and run. No change authorizes a production origin capability,
cross-process replay guarantee, actual Consent/Delivery transcript,
durable Pending owner, ordinary Marmot or Command trust expansion, installed
behavior or an MDK update.
