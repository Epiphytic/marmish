# Port the native transport adapter to upstream MDK master

Beads `marmish-315.6`. Keep the existing two-account, two-leaf authority model.
Marmish `585f63a91d4a3d1317ad2a5412f9386f08c2a6a9` is the intended integration
base. The earlier aligned assessment used Marmish `23bc7c3` and MDK
`e402c5f1a4909348e1ccd037183280e885354d0b`. It aligned Arti and direct
`tor-rtcompat` to `=0.49.0`, resolved a single SQLite graph, and still found
22 native library errors and 51 test-target errors. These are compile-only
results for that earlier graph. Repeat the matrix on the selected commit and
capture the resulting graph separately.
[Aligned compile assessment](../validation/marmish-mdk-mainline-tor-runtime-report.md)

A fetch from the real `https://github.com/marmot-protocol/mdk` repository
recorded `refs/remotes/upstream/master` at
`f8903e00d370816355b658e96301c124f66b8efe` on 2026-12-08 around 20:42 UTC.
The inspected intermediate commit `ab1707f7` adds outbound external ratchet-tree
custody and account migration 247. The subsequent `f8903e00` delta changes
session-runtime self-update ownership and post-join timing, plus app
push-announce pacing. Its scale thresholds are 10, which is above the two-leaf
scope, but its ownership/reopen handling also affects ordinary recovery.
Include two-leaf restart, post-join and no-duplicate-publish tests. The delta
contains no manifest or migration changes.
[Inspected upstream range](https://github.com/marmot-protocol/mdk/compare/e402c5f1a4909348e1ccd037183280e885354d0b...f8903e00d370816355b658e96301c124f66b8efe)

Keep `branch = "master"` for MDK and the adopted commit fixed in Cargo.lock.
Ordinary builds, tests and CI use `--locked`. The dependency-refresh increment
adds a repository lock-policy record and a checked-in checker called by CI
before Cargo compilation. Record the canonical repository URL, full commit,
expected MDK Git package names/count derived from the resolved graph, and
reviewed lock digest. The earlier assessment found ten Git packages. The
current pinned lock has nine, and the candidate count must come from the new
resolution. The checker parses Cargo.lock and the MDK manifest declarations,
rejects absent, extra, mixed, forked or non-approved MDK sources, and checks
the approved lock digest. A refresh also runs
`git merge-base --is-ancestor "$reviewed" refs/remotes/upstream/master` and
requires that ref's value to equal the approved commit at adoption. Record
fetch URL, command, remote ref, full ref value, UTC observation time and exact
candidate lock digest in the policy/evidence and Beads. Repeat the branch
observation after resolution and at the qualification boundary. CI builds the
approved immutable lock and never refreshes it. If the live ref moves, keep
existing locked evidence attributed to the old observation and stop the
adoption until the delta, exact API, storage registry and custody assumptions
are re-audited and approved.

## Refresh and adapter boundaries

1. In a disposable branch or worktree, resolve the six production MDK
   dependencies and dev feature selecting `marmot-session` from the
   same upstream branch. Match the native Nostr dependencies to the
   SDK revision the selected MDK uses and select the audited root
   SQLCipher feature/provider and necessary root hax patch. Keep the
   production feature audit from the assessment. Require one native
   SQLite provider, Arti and runtime, Nostr and SDK package each. Capture
   exact lock, dependency trees and compiler diagnostics. Keep Oddlang
   qualification on hold and keep Oddlang artifacts out of this candidate.
   The assessed Arti release still resolves the affected RSA package.
   Track its owner and disposition through `marmish-940`; record the
   candidate's affected scope and the release policy's decision before
   requesting qualification or publication.
2. Port discovery and relay readiness first. Preserve the current
   `discover` contract: one explicit endpoint per acquisition, a single
   deadline no longer than 15 seconds or the owner deadline, at most 17
   received event frames per request, fewer than 4 MiB cumulatively
   received before claimed event filtering or deduplication, at most 16
   distinct candidates, and affirmative completion on every selected
   endpoint. Preserve signature/author/kind verification and deterministic
   priority by newest creation time with an event-ID tiebreak. A partial
   result, a count or byte overflow, disconnect or timeout must fail
   closed. Inspect the new SDK primitive and enforce event count and
   wire-byte limits before buffering or deserializing into a result
   collection. Account for repeated IDs against wire/event budgets.
   For the 16-candidate cap, count each distinct event ID before
   signature, author and kind verification, as the current adapter does.
   A repeated ID still consumes event and wire budgets. Preserve failure
   on the exact existing byte and event boundaries. Before closing each subscription, require EOSE for its exact
   active request ID on the selected endpoint. Ignore EOSE for any
   other request. Freeze the result at the matching EOSE, cap cleanup at
   the remaining request deadline, and accept no events after closure.
   A timeout or teardown failure discards the partial result. If
   the pinned SDK cannot provide these guarantees, stop the dependency
   port at the acquisition boundary. Review a standalone adapter over
   the existing direct/Arti WebSocket connector, or an upstream fix
   integrated from a reviewed merged SDK commit. Neither unbounded fetch
   nor a fork is the fallback. Qualify the adapter against controlled
   relays for exact limits, duplicates, overflow, oversized input, wrong
   signature/author/kind, timeout, disconnect and mixed completion.
   Only `Connected` is ready. For this SDK reference the status mapping is:

   | SDK status | Readiness decision |
   | --- | --- |
   | `Initialized` | Explicitly invoke the existing bounded activation, then await connection within the same deadline. |
   | `Connecting` | Await the existing attempt within the remaining deadline. |
   | `Connected` | Ready while the observed link stays connected. |
   | `Disconnected`, `Sleeping` | Revoke readiness and await an SDK retry within the deadline. Avoid duplicate dials. |
   | `Idle` | Revoke readiness and explicitly activate once if the exact SDK contract requires it. Exercise the observed transition with a local fixture before approval. |
   | `Banned`, `Shutdown` | Terminal for this configured connection. |
   | A future unknown status | Revoke readiness. Refuse until the mapping is reviewed. |
3. Rebuild native session construction with the upstream signer/sealer,
   typed package ciphersuite, entropy and wall clock contracts. Share
   one account identity through the existing key-material provider
   and explicit relay configuration. Record how the same local account
   owns signing, peeling, and inbox sealing. Maintain the existing
   SQLCipher key separation and profile lease. Map
   `MissingInboxRouteCause`, endpoint pre-send/size classifications,
   `GroupRecovery` and `InboxSealed` explicitly. Keep existing direct
   command room trust, exactly two leaves and the permitted component set.
   The scoped outbound path uses
   `AccountDeviceRuntime::prepare_create_group_with_optional_app_components_and_audit_context`
   and its paired prepared-effect publisher. At the observed commit this
   forwards through the ordinary inline create with `WelcomeSizes`.
   Test `EngineError::EventTooLarge` classification before create persists
   anything, with no second mode. Exclude the separate reference path
   `prepare_founding_create_reference` /
   `commit_prepared_founding_create_with_audit_context`, all external
   invites, and any media uploader, locator fetcher or repair provider.
   Assert one actual acknowledged package publication before readiness.
   On inbound Welcome, authenticate and peel using the existing sealer,
   then classify `PeeledContent::Welcome::ratchet_tree_reference` before
   generic ingest. A present reference receives a finite refusal without
   inspecting or extracting any key, fetching, ingesting or settling
   even the wrapper. Ordinary inline input continues through its existing
   validation; malformed peel or unknown delivery fails closed. The
   upstream `inspect_welcome_for_ratchet_tree_fetch` is a non-consuming
   external-only pre-fetch helper, and it rejects an absent reference.
   Do not use that result to identify an inline Welcome. Apply the same
   classification before confirmation to any already supported rejoin
   path; refuse a route that cannot expose the pre-mutation detail. Reject the
   unsupported `SiblingWelcomeV4` at the existing device authority
   boundary before its join or wrapper settlement. Upstream has distinct
   non-consuming pre-fetch inspection in
   `marmot-session/src/session.rs` and distinct mutating ingest/settlement
   APIs. Verify the chosen public entry point exposes the required
   pre-mutation distinction on the adopted source. If it cannot, stop and
   re-review without adding a resolver, fallback or fork. Test a real
   counterpart's referenced Welcome and the unsupported sibling route over
   the controlled relay. Audit that the candidate does not advertise
   the receive capability `0xf2e1`. A fixture-generated reference may
   come from an opted-in test counterpart and be supplied in a correctly
   addressed, authenticated delivery to exercise refusal, without changing
   the installed candidate's capabilities. Assert finite refusal, untouched KeyPackage,
   no join, no group/offer/wrapper projection or inbound cache/custody,
   and zero fetch or egress outside that direct/Arti relay boundary.
4. Audit every `SendIntent::AppMessage` constructor. Verify its actual
   recipient set equals the current two-account membership for command
   and stream frames. Cover refusal with a third leaf or withdrawn
   authority. Keep the exact group/application event/native ID and
   existing source epoch, retention and authority fields. Share one
   bounded canonical encoder/decoder across command and stream recovery.
   Version 1 keeps its exact existing canonical bytes and denotes unknown
   observation. Marmish owns a closed nested
   `PublicationObservation { at_ms: u64 }` and copies only the upstream
   scalar. It never serializes the upstream type. Version 2 appends one
   required `"publication_observation":{"at_ms":<u64>}` after `authority`,
   preserving the exact upstream value including zero. Both versions use
   compact Serde field order and the existing 4096-byte cap. Reject
   missing/null v2 observation, observation on v1, unknown versions or
   fields, duplicate fields and noncanonical JSON. Define
   `PublishedEvidence::same_core_facts` over `source_epoch`, all retention
   fields and exact optional authority. Both writers also compare the
   group, app-event ID, native ID and owning publication/generation
   bindings at their existing trust boundaries. The schema version and
   observation never affect those comparisons, authority, admission,
   ordering, retention or retry selection.

   Apply this transaction-local decision in both
   `command_store::record_published` and
   `Journal::stream_publication_published`. The command writer replaces
   encoded-byte equality with canonical decode and core comparison. The
   stream writer replaces its unconditional UPDATE with atomic
   compare-and-preserve, including effect playback and fanout recovery.
   Stream runtime consumes the committed bytes/matching native ID returned
   by that decision and does not independently re-encode a later event.

   | Durable evidence | Incoming MDK `None` | Incoming MDK `Some(at_ms)` |
   | --- | --- | --- |
   | Absent, with valid current binding | Insert canonical v1, absent observation. | Insert canonical v2 with exact scalar, once storage gate is verified. |
   | Canonical v1 with equal core facts | Keep exact v1 bytes. | Keep exact v1 bytes. |
   | Canonical v2 with equal core facts | Keep exact v2 bytes. | Keep exact v2 bytes. Emit one stable sanitized diagnostic per conflicting processing occurrence only if the scalar differs. |
   | Malformed evidence, inconsistent null evidence/native ID, quarantined source, different core facts or binding | Preserve prior bytes for diagnosis, mark eligible publication uncertain/quarantined by its existing ownership rules, and suppress acknowledgement. | Same. |

   The comparison never revives already-acked, retired, expired or
   invalidated rows. Keep command's existing conflict quarantine,
   invalidation and bounded native-source checks. For a stream conflict,
   keep the old evidence and native ID, mark the live publication and its
   stream recovery uncertain, and suppress ACK, stream progress and
   resubmission on subsequent passes. Preserve terminal and failure
   precedence and unrelated publications. Explicitly test both writers'
   identical-effect replay, mixed versions, conflicting v2 observations,
   corruption/core mismatch, withdrawn authority and terminal replay.
   An actual durable fanout with no local row obtains the optional scalar
   with `OutboundFanout::first_acceptance_observation`. Effects read
   `PublishedApplicationMessage::publication_observation`. Legacy MDK
   records therefore legitimately produce v1. ACK
   reconstruction always uses the committed evidence and existing generation:
   v1 yields MDK `None`; v2 yields `Some(exact_value)`. At the observed commit
   `acknowledge_published_app_messages` matches by group, app event and
   outcome native message ID and checks terminal fanout/intent eligibility.
   It does not compare observation. Test a v1 ACK against an actual fanout
   with an upstream `Some`, and a v2 ACK with its retained observation, for
   command and stream recovery. Also cut between committed bytes and ACK,
   restart, and verify no second evidence row or send. Test the canonical
   largest typed record, noncanonical input of exactly 4096 bytes, and
   independent size rejection at 4097 bytes.

5. Fence the migration in read-only native preflight under the profile
   lease, before any write-opening MDK, journal or engine or starting
   network, recovery or workers. Qualify only the shipped format-7
   journal and exact v0.3.0/v0.3.1 account registry baselines. Refuse all
   existing journal formats below 7, including version 0, and unsupported
   existing registries before any writes. Do not fall through to
   `Journal::open`'s legacy migrations. The v0.2.3 installed format-six
   upgrade has a separate qualification phase and is outside this port's
   acceptance. Its offline result cannot substitute for either live
   format-seven fixture.

   Use exact ordered `(version,name)` lists extracted from the shipped
   MDK `8abc51befbf71a1ae3bdbb25eb0860c731e75db2` and current reviewed
   MDK `f8903e00` account `MIGRATIONS` in
   `storage-sqlite/src/base/migrations.rs`. They have 156 and 222 entries
   respectively. The old entries are 1–149 and 160–166. The new entries
   are 1–153, 160–180 and 200–247, with unchanged names on their
   intersection. Bind the checked-in lists and name digest to both source
   commits. An existing journal-7 profile accepts the full old list, the
   fully migrated list, or exactly the old list plus an initial segment
   of the successor's ordered missing migrations (150–153 first, then
   167–180 and 200–247). Reject gaps, duplicates, unexpected names,
   unapproved historical subsets, malformed/missing ledger or nonempty
   DB without one. Check the old supported shape and relied-on
   lower-version/engine constraints before mutation. Production fresh
   initialization or retry requires authenticated, candidate-created
   initialization state bound to that profile before any DB creation.
   Define the allowed fresh on-disk checkpoints from the audited substrate:
   no DB, only valid empty ledger/origin tables, or exact prefix reachable
   through the atomic baseline through 227 and ordered tail. Accept a
   missing journal there only before journal creation; accept an unfinished
   candidate-created journal only if its distinct, reviewed bootstrap
   invariant can prove the provenance. An existing ambiguous, damaged or
   manually partially initialized profile refuses. If source inspection
   or package tests show more legitimate shapes, stop and review them
   explicitly before widening the allowlist.

   At `f8903e00`, `apply_migration` commits each migration body and its
   ledger row together; the fresh baseline records the covered ledger and
   schema through 227 in one immediate transaction. The account open
   gate rechecks the full durable registry after migration and independently
   confirms the journal is format 7, before any command or stream send,
   ACK or new v2 evidence. A restricted retry path resumes an admitted
   intermediate ledger and must reach that gate before normal work restarts.
   Test a failed migration within a transaction and interruption at a
   committed intermediate boundary, including old-range backfills before
   167, immediately after the first new version, and before v2 evidence.
   Test both candidate-fresh bootstrap interruption and historical profile
   retry under the owner lock, verifying exact persisted prefix, rollback
   of partial body effects and preservation of historical v1 evidence.
   Unrecognized intermediate state or wrong post-migration registry fails
   closed. Test controls stay outside release artifacts. Old releases
   accept only migration versions through 166 before opening the journal
   or decoding publication evidence. Consequently the durable registry
   gate is the downgrade fence for every v2 row, despite journal format
   remaining 7. Test installed old-binary rejection on an already migrated
   profile proven to contain v2 evidence, and verify the refusal happens
   at MDK preflight before any journal or evidence access. Use separate
   copies and compare existing file bytes and protected metadata, accounting
   only for explicitly recorded empty WAL/SHM sidecars a read-only
   SQLite open can create.

   Source inspection confirms migration 247 creates
   `cgka_outbound_ratchet_tree_blobs` and
   `cgka_ratchet_tree_invite_custody`. Migration 245 adds receive-side
   `held_ratchet_tree_welcomes`, `ratchet_tree_blobs` and
   `expired_ratchet_tree_invites`. Keep both sender custody tables empty
   for actual native two-account create, join, send, oversized-Welcome
   refusal, restart and recovery. Check the three receive tables stay
   empty for the referenced-Welcome refusal and positive inline fixture.
   Check failed admission leaves no other Welcome, KeyPackage or group
   mutations. Unexpected custody rows, an unbounded/reference fallback,
   otherwise unexpected durable changes, or loss of the inline and
   non-consuming refusal APIs stop the increment for new design review.
   Do not clear custody rows and retry. Inspect these predicates again
   at any change to the exact upstream commit or enabled features.

   Independently install v0.3.0
   (`72d730f0f99e5029ffcf6e4d83086da2c598fc0c`) and v0.3.1
   (`b666ae6aaa6063b1b30317d43fdb86bca3e4ec95`) in separate private roots
   for each shipped platform, recording manifest and file hashes. Both
   write journal format 7 and evidence version 1. Create and stop profiles
   with real command/stream history and historical v1 evidence. Take
   isolated stopped snapshots before opening with the candidate. Verify
   same identity and v1 bytes, completed registry migration, deliberate
   v2 creation by an accepted publication and bounded recovery/replay
   after restart. Verify historical refusal on the separate v2-bearing
   copies and use each exact historical binary to reopen and operate on
   independent restored copies of the original snapshots. Document
   restoration from the pre-upgrade snapshot as the downgrade procedure.
   A change to the journal's format itself requires a separate reviewed
   decision.

## Reviewed increments

Start with the dependency and upstream delta audit. Review and qualify
bounded relay acquisition as an isolated increment. Then review native
session, routing and policy changes, followed by publication evidence and
the storage upgrade. Approve each detailed design before editing that
boundary and review its code and tests before advancing. Use the
integration branch to combine increments for final validation. Keep
master on the existing reviewed graph until the integration gates pass.

## Tests and publication gates

Use a distinct dependency target directory and copy exact test executables
for process fixtures before other builds can replace them. For each
authorized native runner, record OS, architecture, runner cohort,
compiler, source SHA, locked graph digest and manifest/feature selection.
Build twice in isolated clean targets from the candidate SHA with the
same declared inputs. Report binary and archive SHA-256 digests and any
proven reproducibility limits, including signing variance. Retain build
provenance and the locked production dependency/feature graph as the
release SBOM input. Verify binaries and their package manifest against the
same immutable candidate SHA used for the tests.
Run locked default/all-target/installed-checks builds and Clippy, engine
fault-injection, transport readiness and bounded receipt tests, encrypted
identity and existing permission/recovery tests, and command/stream/copy
end-to-end on Linux AMD64. Run installed packages and the pre/post storage
checks on Linux AMD64, Linux ARM64 and macOS ARM64 on authorized runners.
Qualify direct and owned onion traffic independently. Record startup,
command roundtrip and payload throughput for matched old/new graphs and
list any omitted platform, relay or product modes. Track the RSA graph
and reachability evidence under `marmish-940`. The existing release
advisory policy applies, and any exception requires a recorded maintainer
decision and rationale. Run the ontology freshness check on the final
staged candidate. Publish qualification and any authorized release tags
only for the exact validated commit. Follow the repository's dual-mirror
source rules for completed reviewed increments.

The overall migration must be reviewed before coding. Each authority,
transport, evidence and storage boundary needs a scoped design review
before changes and an integrated code review after tests. Keep source
and ontology together for a completed increment. Continue to reject
current unsupported account-device shapes. A later phase may enable
pairing, cross-device history or terminal writer identity only with
explicit authenticated policy and positive device qualification.
