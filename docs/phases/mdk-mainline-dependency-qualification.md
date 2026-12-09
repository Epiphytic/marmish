# Qualify the native MDK dependency refresh

Beads `marmish-315.6`. This phase qualifies the dependency graph and turns
the adapter compile failures into an exact port checklist. The
[native port design](mdk-mainline-native-port.md) owns changes to transport,
publication evidence, and database startup. Review this phase independently
before any dependency resolution edits. Keep candidate manifests and locks in
a disposable worktree until the native port and its gates are complete.

## Baseline and upstream resolution

The integration baseline is Marmish master
`585f63a91d4a3d1317ad2a5412f9386f08c2a6a9`. Its native manifest has six
production MDK Git dependencies and one dev declaration of `marmot-session`
with `test-support`, all pinned at
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2`. The root and both Oddlang
application locks each contain nine MDK packages. The installed-fixture
tool has an independent lock with no MDK dependency. The three application
locks currently resolve rusqlite 0.40.1, libsqlite3-sys 0.38.1, Arti and
tor-rtcompat 0.47.0, and RSA 0.9.10.
The dependency files match those on master at `3a9429b08929610dfd28b9d0489cc3b6f81d6fef`.
Record the integration HEAD and recheck those files when opening the candidate.

The upstream sample is `f8903e00d370816355b658e96301c124f66b8efe`, fetched
from `https://github.com/marmot-protocol/mdk` into
`refs/remotes/upstream/master` on 2026-12-08 around 20:42 UTC. It follows
`e402c5f1` (prior compile assessment) and `ab1707f7` (outbound external
ratchet-tree reference custody and migration 247). Its own change concerns
session/app reopen and publish timing. Audit the complete delta from the
previous sample and the actual source objects before approving adoption.
[Prior aligned compile assessment](../validation/marmish-mdk-mainline-tor-runtime-report.md)

1. Capture the actual fetch URL, refspec, UTC timestamp, and full
   `rev-parse` result. Verify the observed ref is the exact reviewed object;
   use `git merge-base --is-ancestor` against the fetched upstream branch
   when its history is available. If a shallow fetch prevents the ancestry
   check, fetch the needed history before drawing a conclusion. Verify a
   canonical fetch and reject a fork, local Git replacement, or other source
   override. The observed tip and reviewed candidate must agree at the
   start, after Cargo resolution, and at the adoption decision. If it
   advances, preserve the evidence under the old SHA, audit the delta
   including registry/custody and resolve again after review. Movement after
   adoption does not invalidate the qualified locked object. The next
   intentional refresh records and reviews the new delta.
2. In the disposable worktree change all seven declarations to canonical
   `git = "https://github.com/marmot-protocol/mdk", branch = "master"`.
   Update direct `nostr` and `nostr-sdk` together to the selected MDK's
   revision. The sampled manifests specify
   `https://github.com/nostrdevkit/nostr` at
   `4904ffb85f60178375a1dda659a61793f36f03b8`. Preserve Marmish's explicit
   features unless a documented compatibility change requires review.
   Resolve the root SQLite provider and hax patches using the exact upstream
   source contracts. Align direct Arti and tor-rtcompat together. The
   previous result with both at 0.49.0 is a starting point, and this phase
   must verify the selected graph independently.
3. Allow one intentional dependency resolution in the isolated checkout.
   Inspect the lock diff package by package. Verify every selected MDK
   package has the same canonical `?branch=master#<full-commit>` source
   in the lock and metadata, and the lock covers exactly the MDK package
   set present in the approved target graph union. Derive the candidate
   count from that graph. The earlier sample resolved ten packages. Record
   exact package IDs, target set, dependency source changes, root lock
   digest, toolchain, and application baseline. Repeat using
   `--locked` with a clean target directory or isolated Cargo cache. Verify
   the lock digest before and after every exercise. No general
   `cargo update`, upstream lock substitution, manually edited lock
   package IDs, or chasing a new upstream tip during CI.
4. Prepare the lock-policy checker in the isolated worktree. Land it in the
   same integration change as the native adoption, with its policy in
   `.github/mdk-lock-policy.toml`. Record the accepted root lock digest, exact
   MDK package set and canonical source at the approved commit. Review policy
   changes as part of each lock refresh. Call the checker before native CI
   compilation. Check the expected
   production/dev manifest declarations, canonical branches, full source
   IDs, exact approved package set, and approved lock digest using structured
   TOML. CI consumes that immutable lock without fetching a live head for
   policy verification. Exercise an approved lock plus separate rejection
   cases for an absent package, a mix of MDK sources or revisions, an extra
   MDK package, a fork URL, a fixed MDK `rev` declaration and an unapproved
   digest. This checker and its tests need their own reviewed diff. A fresh
   upstream branch check is part of each explicit refresh.

The adoption is one revertible integration change containing the native
adapter, direct manifest declarations, root SQLite pin and provider patches,
root lock, and CI policy plus invocation. The revert test must restore the
historical fixed `rev` declarations and the root lock byte for byte at
SHA-256 `9c5f7dde5c0f7d340e22dbefaa8a1c6ddb94c119011ba3e49ac8044c9b4cb0b3`.
During the Oddlang hold, the active lock policy gates only the root Cargo
workspace. The policy records both held locks as known-stale inventory
and does not treat their historical packages as part of the root graph.
Do not land the shared manifest while those locks are invalidated without
an explicit reviewed owner disposition. Reverting code restores dependency
resolution. It does not roll back a migrated profile database. Format and
restore behavior stay under the native port design.

## Graph and compile acceptance

Capture locked, target-filtered metadata and exact `cargo tree` selections
for Linux AMD64, Linux ARM64 and macOS ARM64. Inspect default normal/build,
all targets with dev dependencies, installed-checks and the engine
fault-injection selection separately. For each selection record package
sources, inverse trees and effective features around these boundaries.

| Boundary | Required evidence |
| --- | --- |
| SQLite and SQLCipher | Exactly one reachable `sqlite3` links provider and one rusqlite identity in every graph that uses them. The selected upstream manifest accepts rusqlite 0.41.x and supplies vendored SQLCipher with OpenSSL. The older solved graph used rusqlite 0.41.1, libsqlite3-sys 0.39.1 at `0f1ab7393ae5d62d44a94a5a5107c00b23d4ed58` and SQLCipher 4.20.0. Verify actual versions and features, absence of system/plain SQLite, native normal/build feature separation, and both the application and MDK backends reaching that provider. After compilation succeeds exercise existing keyed test databases and record `cipher_version`, correct-key readability and wrong-key refusal. |
| Tor | Where Tor is reachable, verify a single source and compatible version for the Arti client, direct and transitive tor-rtcompat, the runtime/connector types, and the `tor-*` family in that graph. Engine-only checks must remain Tor-free. Verify configured route selection with deterministic connector tests and no Tor bootstrap. |
| Nostr and cryptography | One `nostr` and `nostr-sdk` identity in each graph that uses them. Compare the selected OpenMLS companion revisions and audit the hax patch independently. The sampled upstream root patches hax-lib-macros 0.3.7 from `8f9cb576e58f6cc7e9ed249a7d4439b0f7ed0da7`. Verify patch use rather than assuming the dependency's root patch propagates. Check that test-only or experimental capabilities are absent from native normal/build features, including `test-support`, `test-policy-overrides`, `test-crash-hooks`, and `pq-ciphersuites-experimental`. |
| RSA/advisories | After aligning the Tor dependencies, identify the exact resolved RSA package IDs and inverse paths for each root target graph. Record the versions, targets and known advisory references already tracked in `marmish-940`. This is dependency inventory. The separate ticket owns audit tooling, its advisory database revision, and the remediation decision. Require its reviewed disposition before qualification or release. |
| Separate locks | Inventory `oddlang/application/Cargo.lock`, `oddlang/application/full/Cargo.lock` and `tools/installed-fixture/Cargo.lock` by source and digest. The shared native manifest changes invalidate both Oddlang locks. Both roots use it by path and carry their own SQLite patch. Cargo applies `[patch.crates-io]` at the resolving workspace root, so they cannot inherit the root application's patched SQLite or hax dependencies. Record the exact patch, source and lock changes each would need when the hold is lifted. |

The held inventory digests are
`5e320004a414fc7d2a365847de1a06a494efeb8aa3f123b5a32c3b0bca9e7b0a`
for `oddlang/application/Cargo.lock` and
`194579b08977f62337dd5ee326d22859ba9ca53db0e5d640d667079114a18118`
for `oddlang/application/full/Cargo.lock`.

For a later, explicitly reviewed synchronization of affected separate roots,
apply only the required provider and hax changes at each affected workspace
root, generate that root's lock with the same selected native MDK SHA, and
rerun the source/provider/advisory graph checks against each independent
lock. Verify source consistency across the three application locks without
requiring unrelated packages to be identical. Leave the installed-fixture
lock unchanged unless its independent graph shows a new requirement. The
current phase does not regenerate either Oddlang lock or run Oddlang
builds, generated artifacts or qualification. If the root refresh invalidates
a tracked locked consumer, report the integration constraint before landing
the shared manifest; the owner must separately approve the disposition
while Oddlang qualification is on hold.

Run these locked compile rows on the isolated Linux AMD64 checkout, issuing
one command at a time with bounded build jobs, and record exit, wall time,
diagnostic category, and source boundary.

```sh
cargo check --locked --workspace
cargo check --locked --workspace --all-targets
cargo check --locked -p marmish-native --all-targets --features installed-checks
cargo check --locked -p marmish-engine --all-targets --features fault-injection
```

Run the same rows on the unmodified baseline if needed to distinguish
candidate API errors from pre-existing environment failures. A successful
resolve and an attributed list of native API compile errors are a valid
engineering report for this phase. A solver error, unexplained compiler
failure, engine failure or inconsistent security-critical graph blocks the
handoff until understood. A report with native API errors does not qualify a
mergeable dependency refresh. Require all four rows green after the adapter
port and repeat target-specific compile checks before release qualification.

## Adapter contracts and offline test selection

Confirm each candidate API in the exact resolved object, with a short
call-site map and a disposition per boundary. Exercise existing in-process
fixtures on the baseline. Reuse them with the candidate once it compiles.
Run with fresh private test state and warmed dependencies under an
offline Cargo invocation. Keep public and private relay traffic, live
Tor bootstrap, installer execution, and user profiles outside this phase.
A missing offline test fixture produces an explicitly deferred runtime check.

| Adapter boundary | Review and narrow tests |
| --- | --- |
| Relay readiness and discovery | Locate an SDK route that exposes completion by exact request ID and endpoint, pre-collection frame/byte accounting, and bounded cleanup. Confirm explicit selected destinations, 15-second or earlier owner deadline, at most 17 event frames, under 4 MiB, at most 16 distinct IDs, and deterministic signed peer selection. Use a fake connector or in-memory frames for matching/wrong EOSE, unavailable or partial endpoints, duplicate frames, exact limits, invalid signature/author/kind, and no post-close events. Enumerate actual SDK states. Initializing, sleeping, disconnected and terminal states cannot assert readiness. One acknowledged KeyPackage publication remains required. If the SDK cannot express this, stop that adapter seam and review the alternatives in the port design. |
| Account construction and inbound delivery | Check signer/sealer ownership, typed ciphersuite, inbox route classification, endpoint send failure types, typed recovery events, and two-leaf trust. Reuse `real_two_party_current_welcome_accepts_only_authenticated_creator`, `signed_welcome_with_disjoint_routes_is_acknowledged_without_poisoning_account`, and `command_authority_rejects_extra_accounts_leaves_and_admins` as exact fixture selections. Confirm the public API can classify the authenticated peeled Welcome **before** ingest, and reject both external reference and unsupported sibling delivery without consuming a KeyPackage, settling a wrapper or fetching external data. |
| Outbound create and durable replay | Confirm the ordinary inline create API and finite too-large outcome before persistence. Check explicit two-account recipient scope, withdraw/replay behavior, and optional first-acceptance observation on direct effects and recovered fanout. Reuse `paused_publication_preserves_exact_native_welcome_and_application_obligations`, `command_source_replay_states_defer_without_revocation_or_ack`, and `stream_authenticated_open_replay_and_grant_withdrawal_preserve_one_owned_child`. The port must preserve the native/application binding across restart and reconstruct ACKs from committed evidence; map the exact upstream match predicates and field types now. |
| Storage and recovery | Enumerate the registry IDs/checksums from upstream and record which source opens or mutates them. Verify how inline, app/session group reopen and self-update ownership affect ordinary two-leaf recovery. Map old-profile refusal boundaries and storage migration to the parent phase without opening real profiles, relaxing the ceiling, or enabling a migration during the dependency qualification. |

## Handoff

Keep a sanitized dependency and API report with the exact build baseline,
upstream ref observations, candidate lock digest and graph, test outcomes,
and unresolved compile, registry, advisory and application-lock constraints.
Dispose of the candidate checkout and owned caches after preserving the
approved evidence, or explicitly retain a quarantined worktree for the
next reviewed increment. Before any product changes, obtain independent
approval of the phase and resolve graph/policy blockers; a previously
approved upstream SHA does not approve its successor. Candidate runtime,
installed upgrade, cross-platform delivery and release remain separate
qualification gates.
