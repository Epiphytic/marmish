# MDK mainline candidate dependency qualification

Bead `marmish-315.6`. The qualification used an isolated dependency candidate at Marmish baseline `3a9429b08929610dfd28b9d0489cc3b6f81d6fef`. The root and native manifests, the root lock, and the independent manifest and lock files were identical to the reviewed `585f63a9` baseline before the candidate changes. The approved [qualification design](../phases/mdk-mainline-dependency-qualification.md) has SHA-256 `8be4207cad547750d0e725a9694e62dfcfd890be279d521b784237a93da70bac`.

## Provenance and lock

- Canonical URL `https://github.com/marmot-protocol/mdk`. The reviewed local sample was present in the prior canonical evidence checkout. A new bare fetch, without global or system Git configuration, used `+refs/heads/master:refs/remotes/canonical/master` and observed `f8903e00d370816355b658e96301c124f66b8efe` at 2026-12-08 21:12:08 UTC. Ancestry was verified in the fresh canonical object history. The post-resolution fetch at 21:13:54 UTC agreed.
- The two commits after prior compile sample `e402c5f1` are `ab1707f7` and `f8903e00`. The former introduces outbound external ratchet-tree reference sender custody, new invite modes and storage migration `0247_ratchet_tree_reference_send` (Git blob `567bbd38a4836f62b0299095a25f5feec1b2e657`). It creates durable outbound blob custody and per-invitee tables. The latter modifies session post-join maintenance and app push timing on large-group reopen and makes no storage or manifest change. Only the unchanged two-account/two-leaf integration is in scope for a subsequent adapter phase.
- One unlocked `cargo metadata --format-version 1` ran to completion in 33 s. It resolved seven manifest declarations from canonical MDK `branch = "master"`, aligned direct Nostr with the selected MDK SDK, aligned direct Arti and tor-rtcompat to `=0.49.0`, selected root rusqlite `=0.41.1`, and applied the exact SQLite/hax patches from the fetched MDK workspace. Existing explicitly listed dependency features were preserved. No lock entry was edited manually. Root lock SHA-256 `5ccc0a67a3e86051aae788c4ae2b06322b2ac49dd31fbce7074fafdc1f45a006`, with baseline `9c5f7dde5c0f7d340e22dbefaa8a1c6ddb94c119011ba3e49ac8044c9b4cb0b3`. Exact three-file patch SHA-256 `dba891b1bece693acc606ac54f45ab504636ac3876ab2c4f4a850728af564682`.
- The root lock changed from 753 to 740 package records. Exact ID comparison found 93 removed, 80 added, and 10 retained IDs with changed dependency records. All ten canonical MDK packages are `0.23.0-dev` and use only `git+https://github.com/marmot-protocol/mdk?branch=master#f8903e00d370816355b658e96301c124f66b8efe`. The target-tree union reaches exactly `cgka-engine`, `cgka-traits`, `fs-private`, `marmot-forensics`, `marmot-pairing`, `marmot-session`, `media-store`, `storage-sqlite`, `transport-nostr-adapter`, and `transport-nostr-peeler`.

## Locked graph reproduction

All 156 offline `--locked` commands (9 metadata and 147 tree) passed with lock checks before and after each invocation. Rust and Cargo were 1.97.1. Metadata and tree reruns used a clean, separate target location with the warmed default dependency cache. The target set was `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, and `aarch64-apple-darwin`. Each target included workspace normal/build, native normal/build, workspace with dev, native installed-checks with dev, and engine fault-injection with dev. This verifies reachability and feature selections for those targets. The compiler matrix below is host Linux AMD64.

| Boundary | Verified result |
| --- | --- |
| SQLite and SQLCipher | Exactly one package with `links = "sqlite3"` in each graph. `rusqlite 0.41.1` resolves to `libsqlite3-sys 0.39.1` from `0f1ab7393ae5d62d44a94a5a5107c00b23d4ed58`, in turn building `sqlcipher-src 420.0.0+sqlcipher-4.20.0-sqlite-3.54.1-libtomcrypt-1.18.2` and vendored `openssl-src 300.6.1+3.6.3` via `openssl-sys 0.9.117`. Inverse trees verify the same provider is reachable from Marmish engine/native, MDK `storage-sqlite` and `tor-dirmgr` where applicable. Cargo's `bundled` feature is enabled through `bundled-sqlcipher`. The graph selects a single SQLite source provider. Runtime key checks remain to be run with the adapter. |
| Tor | Exactly one `arti-client` and one `tor-rtcompat`, both registry 0.49.0. Each native tree reaches 35 names beginning with `tor-`, each with one registry 0.49.0 package. Engine fault-injection trees reach no Arti or Tor packages. |
| Nostr | All native graphs resolve one `nostr 0.45.7` and one `nostr-sdk 0.45.6` from `https://github.com/nostrdevkit/nostr` at `4904ffb85f60178375a1dda659a61793f36f03b8`. The MDK SDK dependency unifies `local-relay` in the tree. No relays were contacted by this run. |
| OpenMLS and hax | Selected upstream OpenMLS `0.10.0-rc.1` and five resolved support crates share `d8f4c85cd43e8ee62723e4ba1d28ec618dd90562`. The root `hax-lib-macros 0.3.7` patch resolves at `8f9cb576e58f6cc7e9ed249a7d4439b0f7ed0da7` and replaces the crates.io entry in the full lock and unfiltered metadata. The edge `hax-lib 0.3.7 → hax-lib-macros 0.3.7` uses the patched package. Both hax feature/tooling lines are absent from the three release target trees. The separate 0.4.2 line remains registry-sourced in the full lock. |
| Production feature separation | No `test-support`, `test-policy-overrides`, `test-crash-hooks`, or `pq-ciphersuites-experimental` in any native normal/build graph. `marmot-session/test-support` appears in the native dev and installed-checks/dev selections as expected. |
| RSA | Registry `rsa 0.9.10` is selected once on every native target, with immediate inverse edges from `ssh-key-fork-arti 0.6.7`, `tor-key-forge 0.49.0` and `tor-llcrypto 0.49.0`. The engine graph does not reach RSA. Bead `marmish-940` records GitHub alerts 9–11, affected `0.9.10` and first fixed `0.10.0`. The blocked ticket owns the advisory assessment and remediation decision. |

## Independent locks

| Path | Unchanged SHA-256 | Handoff |
| --- | --- | --- |
| `oddlang/application/Cargo.lock` | `5e320004a414fc7d2a365847de1a06a494efeb8aa3f123b5a32c3b0bca9e7b0a` | Holds nine historical MDK Git packages at `8abc51be`, imports the changed native crate by path, and has its own root SQLite patch at `5ae7fdf8`. |
| `oddlang/application/full/Cargo.lock` | `194579b08977f62337dd5ee326d22859ba9ca53db0e5d640d667079114a18118` | Same source and root-patch constraint. |
| `tools/installed-fixture/Cargo.lock` | `6acd8c25f0e1fdfab28b44287639d12779fcadb1e511b52e0b8c83c6b924aa20` | No MDK dependency and neither its root manifest nor lock changed. |

When separately authorized, each held Oddlang root requires its own `libsqlite3-sys` patch moved to `0f1ab7393ae5d62d44a94a5a5107c00b23d4ed58`, the root hax patch at `8f9cb576e58f6cc7e9ed249a7d4439b0f7ed0da7`, and an intentional lock regeneration with the same selected root MDK SHA, followed by the graph/advisory checks. This change invalidates the old held Oddlang locks through the shared path dependency even though their files are unchanged. The owner must approve an explicit held-lock disposition before landing. No Oddlang root was resolved or compiled.

The Marmish baseline preflight in `crates/marmish-native/src/native_preflight.rs` accepts MDK migration numbers through 166 and opens storage read-only before model startup. The old MDK source registry at `8abc51befbf71a1ae3bdbb25eb0860c731e75db2` declares 156 migration IDs (1–149 and 160–166). The candidate registry declares 222 IDs (1–153, 160–180 and 200–247). Shared IDs retain their migration names. Registry source SHA-256 is `9e6952ccf5ff091af5426529dbdb5622a4ecef20475f5b797ac2425d62b23643` for the old version and `c07c48c524c002abe618ea0c545cf2647b7247accc18eac5c942f3ec38044514` for the candidate. These counts come from the upstream source registry. The compile qualification neither opened old profiles nor changed the preflight. The [native adapter phase](../phases/mdk-mainline-native-port.md) must use the exact registry and validate old-profile behavior before adoption. [Candidate migration registry](https://github.com/marmot-protocol/mdk/blob/f8903e00d370816355b658e96301c124f66b8efe/crates/storage-sqlite/src/base/migrations.rs).

## Linux AMD64 compile matrix

The candidate used a fresh dedicated target path, the previously downloaded dependencies, `CARGO_NET_OFFLINE=true`, two Cargo build jobs, and sequential `cargo check --locked --message-format=json` invocations. Lock digests were checked before and after each command. The SQLite build script reports `static=sqlcipher`, corroborating the graph. Native compile failures arise in the Marmish code adapting the candidate's public MDK/Nostr types. No candidate runtime startup, command execution, keyed database test, relay traffic, or Tor bootstrap occurred.

The workspace check produced the following native library port checklist.

| Source boundary | Diagnostics to address in the separately reviewed adapter port |
| --- | --- |
| Bounded SDK acquisition | `mdk_adapter.rs:1449` cannot import `AcquisitionEnd`/`AcquisitionLimits`. `mdk_adapter.rs:1462` has no `Client::acquire_events`. A replacement needs the approved finite request/event accounting and exact endpoint completion. |
| Relay status | `mdk_adapter.rs:409,424,472,478` use removed `RelayStatus::Pending` and `RelayStatus::Terminated`. |
| Inbound route and observation | `mdk_adapter.rs:542` needs `pre_send` and `size_class`. `:642` needs `inbox_target`. `:668` cannot convert the typed route error. `:2361` omits `GroupRecovery` and `InboxSealed`. |
| Session, peeling and KeyPackage construction | `mdk_adapter.rs:916,918` need the typed ciphersuite argument. `:946` needs the session inbox sealing dependency. `:950` needs the constructor's entropy/clock inputs and cannot use `with_welcome_signer_arc`. |
| Outbound authorization and publication | `only_to_members` is required at `mdk_adapter.rs:1715,2180`, `command_runtime.rs:412`, `command_check.rs:854`, `stream_runtime.rs:1604`. `publication_observation` is required at `command_evidence.rs:51` and `stream_runtime.rs:1669`. Both are authority/evidence fields and require intentional adapter semantics. |

| Arguments after `cargo check --locked --message-format=json` | Exit | Wall time | Outcome |
| --- | ---: | ---: | --- |
| `--workspace` | 101 | 186 s | 22 native library adapter errors. |
| `--workspace --all-targets` | 101 | 24 s | The same 22 library errors and 51 native library test-target diagnostics. |
| `-p marmish-native --all-targets --features installed-checks` | 101 | 18 s | The same 22 library and 51 native library test-target diagnostics. |
| `-p marmish-engine --all-targets --features fault-injection` | 0 | 8 s | Engine and its test targets compiled. |

The test targets exercise the same mismatched APIs and also require changes to test assignments for the new KeyPackage constructor, outgoing member scope, publication observations and queued-intent refusal fields. There was no compiler diagnostic at the Arti connector or from the engine. No native binary or installed fixture was exercised.

## Handoff and constraints

The final canonical ref observed at 21:19:20 UTC was still `f8903e00d370816355b658e96301c124f66b8efe`. The final candidate input and independent lock hashes matched the recorded values, and `git diff --check` passed. The isolated candidate patch contains only the root and native manifest changes and the generated root lock. This evidence documents the graph, package changes and compiler results for that exact candidate.

The dependency graph is reproducible. Adoption still requires the reviewed native adapter and storage registry port, a separately reviewed lock checker and policy to land with it, owner disposition of the held Oddlang locks, and reviewed resolution of `marmish-940`. Cross-platform runtime, SQLCipher correct/wrong-key behavior, and relay/Tor validation remain unverified. Recheck the canonical tip when any adoption is proposed. This source and lock snapshot has no independent completed-code review yet.
