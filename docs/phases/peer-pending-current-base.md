# Current-base joined Peer Pending, decline and expiry

Design for `marmish-dwt.3.4`. Independent design approval covers only the native qualification spike below. Source
reference `23bc7c346dbc426901c5efa5501cad940ef3fdfb`, with locked MDK
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2`. Begin only after the parent
confirms publication of the reviewed Offer baseline and verifies the exact
baseline dependencies. Keep this ticket open for installed Pending.

The parent verified the Offer publication at commit
2805eed7f6f47cd5b6ab9ac9be360409f92ea96f, claimed the Beads issue, and
recorded the user authorization. Agy Claude Sonnet 5.5 High approved the
exact bounded design in session 9e8383d3-5e3e-44bf-a44d-9c93d9f36c59.
The reviewed document SHA-256 was
eff7899970c11a393d170db92db45e40dad9509139e4278b418d6e5ef0d6f564.

In this conversation the user authorized joining and consuming an invitation
package under Pending custody, with application approval separately controlled
by the user unless auto-accept is enabled. The parent must record that decision
in Beads with the disposition. Scope ends at a genuine local MLS join in an
offline fixture. If later installed, the resulting member and consumed package
have consequences independent of the application's approval state. The
founder already committed the invitation to its group and can keep an MLS
member for this account. Decline or expiry here only retires local state.
Nothing in this phase proves a SelfRemove was emitted or group membership
changed remotely. That is a documented trust cost. Update `docs/agent-spec.md`
when the joined-custody candidate lands, and surface this limit in the
independent review and user handoff before installed ingress is considered.

## Separate approval gates

1. The [offline Offer wire foundation](peer-offer-wire-foundation.md) qualifies
   an authenticated Offer. Its serialized ciphertext proves no physical origin.
2. Approve and run only the **current-pin native qualification spike** below.
   It owns offline, test-only source. Use synthetic native fixture input and
   local bounded test ownership. It makes no claim about Consent/Delivery or a
   real origin capability.
3. Review Consent/Delivery and origin capability separately. The exact
   current-pin authenticated transcript, native artifact adapter, and
   owner-scoped production origin must be verified before any custody join
   implementation uses them. Provisioning and durable join may be separate
   increments. Both require their own design and code review after the gates.
4. Install Pending only after an independently approved receiver/IPC design
   proves the onboarding acceptance criteria. Active, application ACK,
   automatic approval, execution grants, native leave and confirmed departure
   are further increments.

### Implementation approval requested now

Review only a throwaway, `cfg(test)` Linux native qualification fixture.
Allowed runtime source is a private `#[cfg(test)] mod peer_pending_native_probe;`
declaration in `crates/marmish-native/src/lib.rs` and the new sibling
`crates/marmish-native/src/peer_pending_native_probe.rs`. Use existing locked
dependencies. The fixture may share audited immutable production helpers
through their existing visibility. If a helper is inaccessible, copy its
protocol steps into the test and compare against the cited source. Production
helpers, package options, Cargo features, lockfiles, migrations and live entry
points are outside the approval. Use a sanitized validation receipt and check
normal build, focused offline fixture, rustfmt and strict package Clippy. Code
and evidence require a separate review. Maintainers will decide whether to keep
the test-only regression fixture after that review.

Use disposable signers and temporary private SQLCipher directories. Compose
an offline inviter with the same Current profile. Create actual native
founding MLS parameters, a stage-issued package and a native Welcome for its
local account. Feed the checked DTO directly to the stage; a test-local
constructor assembles synthetic fixture coordinates and cannot become an
origin/Delivery capability. No relay, loopback listener, keychain lookup,
ambient profile or native egress turn. Take bounded local timeout and resource
measurements, with at most two stage attempts per positive/negative case,
seven minutes overall, and temporary state cleanup. Require explicit live
and cold closes for every completed test directory.

In the fixture, require and record these gates separately.

- Provision exactly one native package. Derive the account and Nostr proof
  from the same local signer. Confirm native package owner/reference and
  validity via storage, capture its lifecycle, and verify the durable package
  again in a closed/reopened stage. A standalone artifact without an owned
  native bundle/reference fails this gate.
- Request SQLCipher DELETE and FULL on every native open. The locked
  `SqliteAccountStorage` has no public connection accessor. The fixture
  therefore proves the FULL setting through the exact locked source path
  (`storage-sqlite/src/base/connection.rs`, `apply_operational_pragmas`)
  and confirms that no test-process relaxation is invoked. It cannot
  instrument full fsync or independently query the live native connection.
  After each explicit close, require a clean single-file stage and matching
  device/inode. Check the 16 MiB closed size after native join and its cold
  reopen. Before a cold native open, check for sidecars and inspect journal
  mode on an exact private byte-copy opened read-only with
  `open_hardened_sqlcipher` and `SqlCipherHardening::cipher_only()`, querying
  `PRAGMA journal_mode` and a keyed schema read. Require DELETE. Refuse WAL, wrong key or an
  uninspectable copy, without opening/normalizing the original. Verify
  the original witness before and after inspection and remove only the
  owned probe copy and any sidecars that the probe itself created.
- Bind the audited one-message peeler to one exact allowed native Welcome
  envelope, MessageId and payload digest. Mutated payload or wrong local
  recipient fails before usable join effects. Compare actual stored proof
  bytes and forbid group/wrap/other-message peeler calls. Additionally create
  a real Welcome from the wrong inviter and require that native authenticated
  welcomer evidence distinguishes it and that the fixture compares it to the
  expected account before considering the proof qualified. Inspect that
  mismatch after native join and record its member and package effects.
  Reseal a valid Welcome under an unrelated disposable transport identity
  and verify that the native welcomer remains the MLS founder. Compare
  persisted candidate and package inventories across refused inputs.
- Require exact Processed `IngestEffects` and one authenticated GroupJoined
  as spelled out below, then verify the original package disappeared from the
  owned bundle inventory and the lifecycle references that same consumed
  package. If lifecycle metadata does not bind the consumed package, stop.
  Preserve unrun package-replacement metadata without producing egress.
- Cold reopen via a fresh handle, verify one processed exact Welcome and one
  stored GroupJoined and sole group, compare purpose/profile, exact transport
  group and routing coordinates, live roster, admin, local leaf and inviter.
  Confirm no mutation, resubmission or second group manufacture on inspection.
  This is storage evidence only. Future transcript proof must still bind
  Welcome and real origin before any application custody permits these calls.

Record exact native sizes, closed-state sizes, runtime and peak memory.
Linux process descriptor witnesses must show closed stage/probe handles
and no new sockets. Exercise refusal of a WAL-mode original and verify
the witness remained intact. Disable network paths and keep fixture-only
inputs and time deterministic where the locked API permits. Record any
native entropy or time outside fixture control.

An unavailable API, mismatch in native effects or welcomer provenance,
missing durable consumed package binding, inconsistent exact message/receipt,
open/close/DELETE failure, wrong-key success, retained sidecars, dirty file
witness, oversized closed state, or timeout makes the proof unsuccessful.
Record that precise failed gate and stop. Do not loosen the acceptance
criteria or change MDK in the spike. A positive fixture is evidence for the
specified locked pin, not a design approval for durable or installed custody.

## Preflight result

The locked ordinary-Delivery package API issues a reusable last-resort bundle.
Native Welcome processing records an exact reference in the lifecycle and
retains the private bundle. The separate single-use issuance is sibling-only.
This conflicts with the approved disappearance gate, so the fixture stopped
before implementation. See the [preflight receipt](../validation/peer-pending-native-spike.md).
An amended design must qualify either a mainline ordinary one-time package API
or explicit isolated last-resort custody and retirement before proceeding.

## Later custody proposal

The subsequent owner ends at durable Pending, Declined or Expired with
sticky application denial and recoverable local retirement. The proposed
owner does not expose an Active transition, application ACK, general group
route, commands, permissions, status report, publication, or listener.
Ordinary inaction remains Pending until its deadline. The rest of this
document gives later-phase constraints and test obligations. It is outside
the implementation approval requested above.

## Audited sources and dependencies

Current master pins upstream MDK `8abc51befbf71a1ae3bdbb25eb0860c731e75db2`
(`marmot-session 0.15.0-dev`, Cargo.lock). It has no native Peer custody owner,
Offer receiver or Peer CLI. It has real Current-profile encrypted group creation
and Welcome ingestion in `src/mdk_adapter_tests.rs:130-205`, including the public
`prepare_create_group_with_audit_context` and `ingest_delivery` calls.
`src/mdk_adapter.rs:1240-1350` checks canonical membership, Current profile,
purpose, admin, components and route for existing Foundation/Command purposes;
its `allowed` check and journal projection confer existing authority and must
not be reused to admit a Pending Peer. `src/command_adapter.rs:134-210` retains
independent command authorization. The existing local IPC UID checks in
`src/ipc.rs` are reusable for later mounting, not a remote authorization source.

Historical reference is `a71e97299a2aa3c44bdf55f6f7029586dde0f9ec`, whose lock
resolves MDK `e4421e86a6c73f336b0154ee09c13826d8fafff5` / 0.18.0-dev. Its
`peer_invitation.rs`, installed-recipient candidate cfg and schema overlays are
not current-base prerequisites that can be assumed present. No wholesale merge,
MDK update, historical schema migration or old custom-cfg runtime is authorized.
Historical design/proof landmarks are:

- `2145259`, joined-custody proof; `docs/phases/peer-pending-join-custody.md`
  describes Held → JoinStarted → Pending and authenticated stored GroupJoined.
- `d30347a` / `7c87f9a` / `646ae3c`, branch variants of terminal-custody source;
  all three patches and their eleven resulting source blobs match. Only
  `d30347a` is an ancestor of `a71e97299`; none is an ancestor of this
  base. The terminal checkpoint at `d30347a` (blob
  `f8996425cf0f3e588a88b72260204f4417cf834e`) depends on historical cursor,
  Consent outbox, stage binding, file witnesses and deletion triggers. Reuse
  those state invariants with a fresh schema. `6609151` is a later regression
  check. Historical
  `docs/phases/peer-terminal-custody.md` and validation explicitly establish
  no-egress local retirement, with membership removal Unconfirmed.
- `529b7f0`, test-only persisted SelfRemove recovery after missing group route;
  it does not prove installed leave, relay delivery or membership removal.
- `023f9e6`, subsequent native leave design; `ac43b0a` and `7c43454` record C1/C2
  review/validation. Actual C2 implementation variants include `65c55ea` /
  `684644e`. C2 stayed Fenced and charged, with no relay socket or physical leave.

The verified-identifier feature (`3aed3a37`, `e9cd49ff`, current integration tree
`a4c54c6bcea5a92570af52ebe075206168469aec`) is separately frozen for review.
It resolves HTTPS identifiers to exact canonical keys and provides explicit local
confirmation for execution grants plus separate publication consent. No source
from that worktree is changed here. Its merge and integrated approval precede
later onboarding UI mounting. This core must accept canonical authenticated keys,
not NIP-05 text; identifier lookup neither manufactures an invitation nor grants
Peer or command authority. No feature/dependency/lock changes are needed for
this first core slice unless the current-pin qualification reveals an actual gap;
a gap stops implementation for review instead of silently updating MDK.

## Authentication and isolated ownership

The offline foundation yields a private `VerifiedPeerOffer`, with a signed
V2 rumor revision, inviter and local recipient, Offer and room IDs, signed
transport group ID, exact configured canonical route, and authenticated
creation, expiry and replay bound. The original carrier and authenticated
rumor are separately identified. Before custody can use it, a reviewed
owner-scoped origin capability must bind the exact frame to one configured
canonical WSS origin and the local checked profile/account. The proof fixture
may supply this origin from local in-process custody. Future production
must derive it from the authenticated connection, with exact carrier
ID/timestamp correlation. Custody accepts exactly one configured canonical
WSS URL, with the signed Offer route equal to that singleton. A caller-asserted URL, NIP-05 string or native
routing hint cannot grant origin authority. Provisioning requires
`created_at <= now + 300s` and `now < offer_expiry`; the signed one-day
TTL also gives an absolute maximum future Offer expiry of 86,700 seconds
from that local wall sample.

A private, non-serializable `VerifiedPeerDelivery` is constructed only by
fresh verification of the exact signed Offer/Consent/Delivery transcript
and bound Welcome. Its later review must qualify the current-pin bounded
artifact parser, exact signed package bytes/reference/lifetime and
Welcome bytes/event ID/SHA-256. The proof fixture supplies real disposable
signers and the complete transcript through that verifier. An independently
observed raw kind-1059, caller-asserted account or captured IDs cannot
construct it.

Bind profile/account, canonical inviter, Offer ID/revision and coordinates,
positive local generation, qualified origin, specified Peer purpose, exact
native package reference and validity, and Delivery and embedded Welcome
IDs/digests. Admission compares the complete Offer/profile/origin/route,
package and generation binding against provisioning before advancing the
stage. Reauthenticate from retained encrypted bytes on reopen before
exposing readback authority. Keep keys, transcript bytes, room IDs and
native coordinates out of validation artifacts.

One checked profile lease serializes checkpoint and native operations. An
independent private SQLCipher stage owns only this candidate's MDK state; the
ordinary command owner's database is never opened or shared. Use fresh versioned
custody schema, separate key domain derived from existing secret material with
typed profile/generation scope, 0700 directories, 0600 one-link files and checked
non-symlink ancestors. Never persist plaintext secrets or fall back from keychain
to files. No migration of historical overlays. Maintain exact file identity and
owned native-handle lifetime; no transaction spans native calls or filesystem I/O.

### Current-pin public native interfaces

Use the lower `AccountDeviceSession` directly. Derive the account bytes
from the checked profile's `IdentityMaterial::public_key()` and load its
local signer with `IdentityMaterial::signer() -> Arc<Keys>`. Reuse the
production proof-signer contract at `src/mdk_adapter.rs:686–705` and
session composition at lines 946–957. The `AccountIdentityProofSigner`
first compares request account bytes to the local key, finalizes
`request.proof_event()` with that signer and extracts the proof signature.
Qualify a dedicated, exact subset of supported components including
authenticated Nostr routing and the Peer purpose; select
`ProtocolProfile::Current`. The Current profile can read actual
OpenMLS state through public MDK APIs without direct OpenMLS tables or
schema reuse. Keep the command runtime, transport adapter, SDK, publisher,
discovery, KeyPackage directory and relay connector outside this owner.

Every live provision/join and cold verification open uses
`SqliteAccountStorage::open_encrypted_with_options` with explicit
`journal_mode: SqliteJournalMode::Delete` and
`synchronous: SqliteSynchronous::Full` plus existing SQLCipher defaults.
The native default is WAL. `SessionConfig::with_storage(storage, opened_in,
account_bytes, peeler)` uses this open connection and does not apply its
own storage options (`marmot-session/src/session.rs:152–177`). The owner
holds `storage.closer()`, shared by the OpenMLS and app handles. It drops
the session, requires `DatabaseCloser::close()` to succeed, and checks a clean
witness of the closed single-file stage within 16 MiB before reopening or
committing any verified transition. A second, separately scoped open runs
cold storage checks. Close it explicitly and recheck the same inode and
closed witness before committing Provisioned or Pending. Filesystem
durability, owner/mode/known file set and an absence of hot sidecars must
hold at both closed boundaries. No other SQLite connection may open the original stage between
those checkpoints. A read-only inspection of an exact, separately
owned copy does not alter the original.

Provisioning uses `fresh_key_package`, `key_package_metadata` and
`durably_owned_key_packages` to confirm exactly one stage-local owned
bundle/reference. After join, `key_package_lifecycle` must identify
`last_consumed_key_package_ref` and the original reference must be absent
from the owned bundle set. The native Welcome transaction records that
reference with the stored Welcome and GroupJoined
(`cgka-engine/src/group_lifecycle.rs:1935–1994`). An unrun replacement
obligation is permitted durable bookkeeping. No replacement package,
maintenance or publication turn runs. Tests must verify that standalone
stage package provisioning actually supplies the required lifecycle
binding on this pin. An API that only proves artifact construction stops
the phase for design review.

Only the private `VerifiedPeerDelivery` join projection constructs a
`TransportDelivery`. Decode the exact verified inner event into
`NostrTransportEvent::from_nostr_event` and use `to_transport_message`.
That DTO checks event hash/shape, so the typed wire proof must first check
the signature, exact local recipient, ID and raw digest. Separate the
signed artifact byte digest from the MDK DTO serialization digest.
`to_transport_message` reserializes the event. Verify the resulting
serialized payload against a digest recomputed from the same verified
artifact, not against an unrelated raw JSON encoding. Require its
`TransportEnvelope::Welcome`, exact local `MemberId` and MessageId,
no group hint, no causal dependencies, local verified receipt wall time and
an AccountInbox source with no subscription token. Source metadata is
diagnostic and does not supply origin or identity authority.

A stage-local `TransportPeeler` wrapper is initialized with exactly this
MessageId, envelope, and payload digest in the one JoinStarted turn. It
matches all three before delegating `peel_welcome` to
`NostrMlsPeeler::new().with_welcome_signer_arc(local_signer)`. Provisioning
and cold readback have no matched Welcome to peel. Refuse and count
group peeling, group wrapping and Welcome wrapping, including the metadata
variants. Qualify actual native unwrap, rejection for a changed
message, and zero unexpected calls in the encrypted fixture. A valid
relay event is no substitute for binding `GroupJoined.welcomer` to the
verified inviter, through authenticated MLS evidence. Require
`welcomer == Some(inviter_member_id)`, `via_welcome` equal to the exact
transport MessageId and `explicitly_confirmed == false` for this first join.

`AccountDeviceSession::ingest_delivery(&TransportDelivery)` returns
`IngestEffects` at `marmot-session/src/session.rs:1374–1404`. Require
`outcome` Processed, `left_object_unpersisted == false`, empty
`valid_proposal_groups`, empty `effects.publish`, `effects.queued` and
`effects.pending_convergence`, and exactly one `effects.events` entry of
GroupJoined. This excludes EpochChanged and unrelated events. The group
join can retain the unrun native replacement obligation in encrypted
storage without an outgoing effect. Qualify that distinction explicitly;
outcome alone is insufficient.

Use `MessageStorage::list_pending_application_events()` and
`get_message(&MessageId)` to verify the exact durable one-receipt and
processed Welcome. Decode its `StoredMessagePayload` and check the
derived MDK transport bytes and identity against that typed proof.
Use `GroupStorage::list_groups()` for the sole owned inventory. Session
`group_record`, `group_authority` and `canonical_group_membership`
verify Current profile, group purpose, routing, authenticated accounts
and live membership. Persist application Pending only after comparing
live and cold evidence and closing the stage again. Do not ACK/remove
the native receipt. These methods are public on 8abc51be; the exact
readback fixture, including round-trip raw Welcome payload and no
incidental native work, remains required. Exercise provision and join with DELETE and prevent
recovery from silently opening a previously WAL-mode stage. Indeterminate close, native
side effect, or stored evidence retains charged custody and returns a
fixed local error.

## Durable state and recovery

Use orthogonal immutable disposition and retirement progress. App state
moves through Provisioning, Provisioned, Held, JoinStarted, Pending, and
irreversibly into Declined, Expired, Rejected or RetiredLocal. RetiredLocal
is an interrupted local provisioning or join with no usable state; it carries
no remote blame or cooldown. Cleanup state is None,
CleanupIntent, FilesRemoved, Released or CleanupBlocked. CleanupBlocked
never changes terminal reason, retained replay evidence, or cooldown.

Reserve a random stage ID and matching deterministic basename in a committed
Provisioning row before filesystem creation, under the profile lease and
capacity admission. Use exclusive mkdir under the checked dedicated parent,
create the private stage DB and sync the parent and directory. Record the
device and inode witness in the reservation before opening native storage.
At reservation record the complete verified Offer and origin binding. Set
`provision_start_deadline = min(offer_expiry, reserve_time + 3600s)`.
Native package generation starts only after that witness commit. Once it
returns, cold evidence is checked and all handles close, record the exact
reference, valid interval, stage file witness and
`provisioned_deadline = min(provision_start_deadline, package_validity_end - 300s)`
as Provisioned atomically. Reject overflow/underflow and a deadline at
or before commit time. The package lifetime must cover the issuance and
current local time. Expose the stage-bound package only after that commit.
Advance that same row to Held before Provisioned expires, after full
Offer/profile/route/origin/generation equality and matching exact package
ID/reference, slot, digest and validity. Enforce one use across stages.
A checked local decline can fence Provisioned/Held. Expiry fences either at
its respective deadline.

An interruption before witnessed stage creation is recoverable under the
exclusive lease. A missing directory has no material and may release only
after recording retirement intent. A reserved-name 0700 owned directory
that is empty or has exactly the expected owned 0600 one-link empty seed,
with no native open possible yet, may be witnessed and retired. Any other
entry or sidecar leaves custody blocked. After a durably witnessed open
begins, reopen uses only verified file identity and checks closed storage.
Fence an interrupted Provisioning stage as RetiredLocal and never
regenerate a package under that generation. Reopen a clean witnessed stage
only to examine it, then retire without exposing a package. Local declines
and expiry from Provisioned record their own reason before unlink.
A hot rollback journal or inconsistent owner/witness retains the entire charge.

Admission commits the exact transcript and
`hold_deadline = min(provisioned_deadline, delivery_expiry - 300s,
package_validity_end - 300s, admit_time + 3600s)`. Before the only
native join await, require `now < hold_deadline` and commit JoinStarted with
`join_started_at` and
`pending_deadline_cap = min(delivery_expiry - 300s,
package_validity_end - 300s, join_started_at + 86400s)`. Require valid
checked nonzero future deadlines. Use the verified owner's clock described below and treat equality as expired. Decline
before the cap and expiry at/after the cap use mutually exclusive exact CAS.

On live join require Processed and exactly one GroupJoined with
authenticated welcomer equal to inviter, exact `via_welcome`, and the
explicitly bounded `IngestEffects` above. Cold reopen verifies the one
durable receipt, processed exact Welcome and absence of any other group. Both paths require
Current protocol, exact Peer purpose/allowed components and signed
transport/group coordinates, live leaf multiset exactly
one local account and one inviter, sole admin exactly inviter, own leaf
equal to local account, exact signed canonical origin constituting the
complete authenticated MLS relay list, and matched native consumption from
this stage. Compare the stored transport serialization and its ID to the verified
Welcome-derived transport digest, while retaining the original signed raw
Welcome digest in the replay binding. This transition triggers only the
durable local state update.

On JoinStarted reopen with exact valid evidence promote to Pending only
before the persisted cap, else commit Expired and retire. A clean image
with neither group nor receipt cannot re-ingest. A clean, evidence-free
interrupted JoinStarted can fence RetiredLocal before the cap or Expired
at or after it, with retirement as LeftUnconfirmed. Remote invalidity with intact
closed custody yields Rejected plus a retained replay fence and retirement
so a malformed invitation cannot occupy the slot indefinitely. A hot
journal, mismatched own file/state identity, unverifiable native effect,
conflicting stored local evidence or unknown contents retain custody and
charge. Reopen never calls ingest a second time.

Compare exact encrypted full binding on repeat. Conflicting reuses of
`(profile, inviter, invitation_id, revision)`, package reference, Delivery
ID or Welcome ID with different canonical binding fail closed. Compare
duplicate binding before time classification so exact repeats remain inert.
The per-inviter uniqueness applies only to unreleased stages. A newer
generation cannot overwrite a live generation or an immutable terminal fence.
Declined retains a 24h inviter reprovision cooldown. Expired, Rejected
and RetiredLocal retain their applicable replay fences.
Early states retain the complete Offer selector/origin and generation; add
package bindings only once committed, and Delivery/Welcome only if held.
If an early stage never admitted a Delivery, authenticate any late one
against its Offer and the tombstone before returning the terminal result.
An older Released generation can coexist with a new Offer after cooldown. The local
retirement result LeftUnconfirmed confers no peer authority or evidence of
native membership removal.

## Bounded local retirement

Retire immediately after the immutable terminal fence because this slice has no
native convergence owner. First close every owned native handle and deny new
ones. Persist exact CleanupIntent with LeftUnconfirmed before deleting any
candidate-owned file. Descriptor-relative unlink requires current matching
profile/stage device+inode, private mode/owner/link checks and no unknown entries
or sidecars. A missing file before Intent, a replacement inode, unknown sidecar
or directory mismatch cannot be treated as successful cleanup. Ordinary I/O
interruptions retry the same intent. Never unlink or repair an uncertain hot
journal outside a separately qualified native recovery contract.

After directory sync persist FilesRemoved. Recheck absence, then atomically
release only the same generation's reservation. Retain the encrypted terminal
record and authoritative replay coordinates through the maximum of
`offer_replay_safe_until`, admitted Delivery replay bound if any,
committed package validity end plus 300s if any, and the decline cooldown
end for Declined rows. Missing later-stage values contribute nothing.
Reject overflow at the original state write. A separate private
`reclaim_released(now, limit)` owner API reclaims only Released rows
strictly past that cutoff, ordered by cutoff then fixed stage ID, with
at most 64 rows per turn under persisted monotone wall. It cannot touch a
charged stage or bypass a required cooldown. No daemon scheduling is
added here. Delayed inputs cannot reprovision a retired generation.
Provision and admission reject signed package validity ends or Delivery
expiries more than 30 days from original reservation time, or on overflow. Local hiding changes
only presentation. Limit each encoded
control frame and the sum of exact encoded transcript frame lengths to
64 KiB before allocating transcript storage. The transcript qualification
must prove a real native proof fits this combined limit. Cap the decoded
Welcome at the historical artifact limit of 20 KiB. Bound each
closed stage to 16 MiB, with exact expected closed file set of the one
stage DB only. Hot -journal, -wal, -shm and unknown entries are local
custody faults. An oversized but fully witnessed clean stage is rejected
and retired. The closed 16 MiB limit measures the file after native writes and again
after cold reopen.
Public ingress requires a separately reviewed storage admission/VFS contract
with a practical in-progress size bound. Stage cleanup never opens command
or runtime files.

## Retention capacity and clock for later custody

Charge one retained-history row when reserving a stage and one active native
slot per profile; no fallback between admission classes. An unknown inviter
can claim at most four retained rows of the same canonical signed key,
including active, terminal, CleanupBlocked and Released rows. All unknown
inviters together can claim at most 256 per profile, including one active
native stage. Of the existing proposed 4,096 total protected rows, keep
3,840 inaccessible to unknown inviters. No caller, wire value or NIP-05
lookup selects the reserved local class. This unmounted increment does
not use it. An authenticated inviter cannot exhaust its capacity even by
changing Offer IDs or Nostr carriers. A distributed set of distinct valid
signers can fill the unknown partition and denies other new unknown
inviters until clean rows age out. It cannot use the reserved local
partition, add active stages, evict fences, or hold up command service.
Physical custody failures can keep their charged native slot indefinitely
until separately validated repair. Installed public ingress needs its
own fairness/mount review before anyone can make that availability claim.

Retain a Released row through the latest applicable signed replay bound,
plus any separately applicable committed package or decline fence. Offer
replay is at most reservation time plus 86,700 s + 900 s. Declined additionally
retains 24 hours after the trusted terminal decision. Admitted Delivery
has expiry within 30 days of reservation, and its separately reviewed
authenticated replay bound must be at most expiry + 900 s. Committed
package validity end is within 30 days of reservation, plus 300 s skew.
Decline and its cooldown can occur only before the relevant already
persisted deadline. Reservation rejects any coordinate that makes the
absolute stage replay/cooldown horizon exceed reservation + 31 days
+ 900 s. A physically blocked row remains charged even past that horizon.
Rejected and RetiredLocal retain the same applicable bounds from already
committed evidence. They have no new Delivery-derived terms before Held
and no new package-derived terms before Provisioned. A late duplicate
must not extend any bound or reactivate work. Only the checked local
`reclaim_released` turn removes a clean Released row. It runs independently
of how many attacker frames arrive. Test four retained rows for one
inviter, the 256-row unknown partition, available local capacity,
duplicate floods, and reclaim at and just after cutoff.

Only the checked local owner samples time from the OS. Capture wall and
monotonic clocks under the exclusive lease at open, and sample immediately
before successful reservation, provisioned commit, admit, join intent,
Pending disclosure/update, terminal decision, recovery progress and
history reclamation. Persist a high-water mark only in the same
transaction as an authenticated successful transition or a scheduled
local owner maintenance turn. Invalid ingress and rejected duplicates
cannot update it. That monotonic wall discipline covers one profile,
not one timestamp per untrusted sender.

Compare a running owner's wall to its monotonic anchor with a 300-second
maximum deviation. A backstep below durable wall or a forward/backward
deviation beyond that bound enters ClockQuarantined. On restart, a wall
sample below the mark, or more than 24 hours ahead without a surviving
trusted process anchor, also enters ClockQuarantined. Do not advance
the persisted mark, report new Pending, join, expire or reclaim while
quarantined. Retain existing fences and allow idempotent completion of
already committed file cleanup that does not use time. Fix the host clock
and reopen with a qualified sample inside the expected window. After a
legitimate long offline period, a separately reviewed local operator-only
reanchor explicitly verifies wall time against an independent source,
gives a fresh local anchor, and preserves the original durable high-water
mark. No remote operation can initiate this or rewind time. There is no
reanchor interface in the test spike. If the saved mark is already ahead
of corrected actual time, wait for corrected time to reach it or keep the
profile fenced for local recovery. A production mount must supply and test
that recovery UX before exposing eligibility or automatic timers.

## Development of exact custody transitions

The following transitions are transactional over application state.
Native operations and descriptor-relative cleanup are performed between
transaction seams. Restart follows the same rows without synthesizing an
unrecorded prior step.

| Durable state | Trigger or crash observation | Next committed state | Charge |
| --- | --- | --- | --- |
| None | Authenticated fresh reservation under quotas | Provisioning, with Offer/origin/deadline and fresh generation | Native + history |
| Provisioning | Checked exclusive mkdir/file witness, before native open | Provisioning, with durable device/inode ownership | Native + history |
| Provisioning | Completed matching live and cold package proof with closes | Provisioned | Native + history |
| Provisioning | Interrupted, safe witnessed/empty stage or verified absence | RetiredLocal + CleanupIntent | Native + history |
| Provisioning | Unknown entries, changed identity, hot journal or indeterminate native state | RetiredLocal + CleanupBlocked | Native + history |
| Provisioned | Authenticated exact Delivery before the admission deadline | Held, with frozen transcript and hold deadline | Native + history |
| Provisioned or Held | Authorized decline or exact deadline reached | Declined or Expired + CleanupIntent | Native + history |
| Held | Valid one-turn join authorization before hold deadline | JoinStarted with recorded intent and pending cap | Native + history |
| JoinStarted | Fresh or recovered exact proof before cap, after both closes | Pending | Native + history |
| JoinStarted | Exact proof after cap, or clean local interruption without proof | Expired after cap, otherwise RetiredLocal + CleanupIntent | Native + history |
| JoinStarted | Authenticated remote mismatch, clean owned native inventory | Rejected + CleanupIntent | Native + history |
| JoinStarted | Contradictory local evidence, hot file or indeterminate native writes | RetiredLocal + CleanupBlocked | Native + history |
| Pending | Exact local CAS decline before cap or expiry at/after cap | Declined or Expired + CleanupIntent | Native + history |
| Terminal + CleanupIntent | Matching owned unlink and directory sync, or known absence after Intent with directory sync | Terminal + FilesRemoved | Native + history |
| Terminal + CleanupIntent | Interrupted syscall/sync, same witness still recoverable | Keep CleanupIntent, retry idempotently | Native + history |
| Terminal + CleanupIntent or FilesRemoved | Identity mismatch, unknown files, hot journal or lost proof of safe cleanup | Terminal + CleanupBlocked | Native + history |
| Terminal + FilesRemoved | Recheck exact generation and absence, commit release | Terminal + Released | History only |
| Terminal + CleanupBlocked | Any automated retry or remote input | Keep CleanupBlocked | Native + history |
| Terminal + Released | Checked local reclaim strictly after replay/cooldown cutoff | Remove exact record | None |

Untouched live states stay unchanged. No automatic path removes a
CleanupBlocked charge. A separately approved local repair would need fresh
proven file identity/contents or independently verified safe absence before
restoring the exact old CleanupIntent. Crash-injection tests cover each
reservation, witness, close, native return, terminal, Intent, unlink, sync,
FilesRemoved, release and reclaim seam. Test Release cannot follow
CleanupBlocked even during recovery, and forced crashes never produce a
second native join or permit an attacker to extend a fence.

## Proposed source boundary and local acceptance

The proposed private API is `provision(VerifiedPeerOffer, now)`,
`admit(VerifiedPeerDelivery, selection, now)`, `join_turn(selection, now)`, `read_pending(selection, now)`,
`decline(LocalDecision, selection, now)`, `expire_due(now, limit)`,
`retire(selection, now)` and `reclaim_released(now, limit)`. Selections
bind profile/account, canonical inviter, invitation/revision and generation.
Only the owner constructs native join permits.
Admit/read return a typed non-authorizing summary. Terminal calls return the exact
committed reason or closed unavailable/busy category, without exposing a transport
handle. Keep terminal/read/retirement usable after policy Off or block, but keep
clock, ownership and exact-generation guards; turning Off does not undo a fence.

New private `peer_pending` modules own binding/verifier, encrypted checkpoint,
stage-local peeler/join/readback and retirement. Use focused small modules,
with no new CLI route or daemon scheduler entry in this slice. Add a sibling
current-pin native fixture using real keys, real SQLCipher, real package creation,
real signed transcript and actual Current Welcome. Existing generic trust
helpers may be factored only if Foundation/Command behavior remains unchanged
and exact regressions prove that; otherwise implement independent Peer checks.
No historical schema framework or large Peer subsystem is a prerequisite import.

Owned in-process fixtures can prove actual package consumption, encrypted room
membership, durable stored GroupJoined verification, exact account binding,
restart recovery without a second join, Pending no-action/no-egress and sticky
decline/expiry. Owned loopback TLS relay/directory fixtures can additionally
prove transcript delivery/signature integrity and identifier display binding
without public credentials or publication. They cannot prove external relay
retention, deployed recipient fairness, remote departure or installed cross-host
support. No public network or ambient keychain is used for this design or core
qualification. A physically foreign-UID negative is a separate privileged fixture;
normal tests can prove only the existing UID predicate and same-UID local socket.

Required tests include wrong inviter/account/Welcome/package/purpose/roster/admin/
route, arbitrary 1059 rejection, unknown component/profile, exact/conflicting
replay, no-action until deadline, exact expiry and rollback, repeated decline,
duplicate delayed Delivery after Released, later invitation generation, interrupted
reply and cold reopen at Held/JoinStarted/join return/Pending/terminal/Intent/
unlink/sync/release, wrong inode/sidecars/partial schema,
capacities/cooldown, provisioning expiry at the exact deadline,
interrupted Provisioning with and without an uncommitted package, late Offer
and Delivery after early retirement, 64-row Released reclamation with
charged and current fences preserved, both explicit closes, exact stored
Welcome evidence and zero config or command-grant mutations.
Retained native post-join work must stay unsent on every reopen. Verify the direct session structurally has no
physical publisher or transport adapter and all collected egress effects
are empty. Command execution
and canonical npub behavior must pass their existing isolated regressions.

The test spike can run only after independent approval of its source
boundary and the parent's publication confirmation. Consent/Delivery,
origin ownership, durable custody and installed ingress have separate design
approval gates. The keeper of this plan records blockers and exact test
evidence, then requests code review limited to the approved increment.
Source publication follows the repository's dual-mirror rules. Installed
CLI/daemon mounting, approval/activation, actual SelfRemove, confirmed
departure and platform qualification each require separately scoped evidence.
