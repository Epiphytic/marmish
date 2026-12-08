# MDK mainline compile assessment with aligned Tor runtime

Beads `marmish-315.6`. This Linux AMD64 follow-up to the
[original assessment](marmish-mdk-mainline-compatibility-report.md) and the
[Arti-only assessment](marmish-mdk-mainline-arti49-report.md) tested a single
additional manifest change. The direct `tor-rtcompat` requirement moved
from `=0.47.0` to `=0.49.0`, retaining disabled default features and the
`tokio` and `rustls` features. The Arti client remained `=0.49.0` with
its existing features. Independent approval was recorded in Agy session
`9b776178-edcd-42bb-98f3-ac8a7416daec`.

## Provenance and graph results

- Marmish base `23bc7c346dbc426901c5efa5501cad940ef3fdfb`.
- MDK master `e402c5f1a4909348e1ccd037183280e885354d0b`, in all ten MDK
  entries in the lock. The inspected Marmot protocol master snapshot remains
  `11309eee7f3c9cc8eaa9d742ea220dd345d39871`.
- Target and host `x86_64-unknown-linux-gnu`, Rust and Cargo 1.97.1, four
  build jobs, separate private worktree, home, Cargo home, and target.
- Candidate root lock SHA-256
  `ec3b489918a161b73693d214b365e75feacc7777eef6ea67e7924e639f3a1bcc`.

Unlocked Linux-target metadata resolved, and locked metadata passed for
the default graph and both feature-enabled selections. The graph audit
also checked the locked dependency trees for the precise four workspace
or package scopes, the production feature tree, and inverse SQLite trees.

| Input | Verified resolution |
| --- | --- |
| Tor | One registry package ID each for `arti-client`, `tor-rtcompat`, `tor-error`, `tor-general-addr`, and `tor-dirmgr`, all 0.49.0. The default workspace, all-targets workspace and native installed-checks trees reach these packages. The engine-only tree reaches none of them. |
| SQLite and SQLCipher | Every row reaches one `rusqlite 0.41.1` and one `sqlite3` links provider, `libsqlite3-sys 0.39.1` from `0f1ab7393ae5d62d44a94a5a5107c00b23d4ed58`. The production path selects `bundled-sqlcipher-vendored-openssl`, with `sqlcipher-src 420.0.0+sqlcipher-4.20.0-sqlite-3.54.1-libtomcrypt-1.18.2`. |
| Nostr | One `nostr 0.45.7` and one `nostr-sdk 0.45.6` at `4904ffb85f60178375a1dda659a61793f36f03b8`. |
| OpenMLS and hax | `openmls 0.10.0-rc.1` and its resolved companions come from `d8f4c85cd43e8ee62723e4ba1d28ec618dd90562`. The lock retains patched `hax-lib-macros 0.3.7` at `8f9cb576e58f6cc7e9ed249a7d4439b0f7ed0da7`. |
| Production features | The native normal/build tree excludes `test-support`, `test-policy-overrides`, `test-crash-hooks`, and `pq-ciphersuites-experimental`. |

Each of the three trees that reaches Tor contains 35 distinct `tor-*`
package names, with a single package ID for every name.

## Locked compile checks

All four Linux AMD64 rows ran sequentially with the same lock and target
directory. Wall time includes any dependency compilation still needed
when a row began.

| Arguments after `cargo check --locked` | Exit | Wall time | Outcome |
| --- | ---: | ---: | --- |
| `--workspace` | 101 | 109 s | 22 native library errors. |
| `--workspace --all-targets` | 101 | 24 s | 22 native library errors and 51 library test target errors. |
| `-p marmish-native --all-targets --features installed-checks` | 101 | 17 s | 22 native library errors and 51 library test target errors. |
| `-p marmish-engine --all-targets --features fault-injection` | 0 | 5 s | Engine and its test targets compiled. |

## Remaining API mismatches

The previous Arti-only workspace row emitted 832 native library errors.
The aligned row emitted 22. Compiler output from the aligned checks
contains no Tor runtime type split, no diagnostic at the Arti connector
in `transport.rs`, and no remaining Arti-specific failure. This is
compile-only evidence.

| Boundary | Representative compiler findings |
| --- | --- |
| Nostr SDK bounded acquisition | `mdk_adapter.rs:1449` reports “unresolved imports” for `AcquisitionEnd` and `AcquisitionLimits`. Line 1462 reports “no method named `acquire_events`”. Preserve bounded collection and relay observation before selecting new SDK APIs. |
| Nostr SDK readiness | `mdk_adapter.rs:409,424,472,478` references removed `RelayStatus::Pending` and `RelayStatus::Terminated` variants. The same readiness patterns account for all nine native library warnings in the failed builds. |
| MDK routing and recovery | `mdk_adapter.rs:642` reports “not all trait items implemented, missing: `inbox_target`”. Line 668 needs typed `MissingInboxRouteCause` handling. Line 542 lacks endpoint failure fields `pre_send` and `size_class`. Line 2361 needs explicit handling of `GroupRecovery` and `InboxSealed`. |
| MDK session construction and lifecycle | `mdk_adapter.rs:946` requires an inbox sealing dependency for `SessionConfig::with_storage`. Line 950 needs an entropy source and wall clock for `NostrMlsPeeler::new`, and `with_welcome_signer_arc` is absent. Lines 916 and 918 need the key-package ciphersuite argument. |
| MDK outgoing messages | `SendIntent::AppMessage` requires `only_to_members`, for example in `command_runtime.rs:412`. `command_evidence.rs:51` and `stream_runtime.rs:1736` report “missing field `publication_observation`” on `PublishedApplicationMessage`. Use the candidate's first-acceptance observation to preserve the durable publication contract in a later port. |
| Test fixtures | Failed all-targets checks also reach changed constructors for publication and key package lifecycle. For example, `mdk_adapter_tests.rs:1701` reports “missing fields `artifact` and `size_class`” in a `GroupEvent::QueuedIntentRefused` fixture. |

Separate reviewed work is required to port these contracts and address the
candidate's schema registry 246 against Marmish's preflight ceiling 166.
Runtime, storage, replay, Oddlang, release, and advisory qualification
require separate evidence.

The upstream branch ref matched `e402c5f1` before resolution and again
before the matrix. The final ref check returned
`ab1707f7260ae7041728cf6140931ab7c3bfa85e`. Each compiler row used
the audited `--locked` graph. The results apply only to `e402c5f1`.
The new head includes ratchet-tree reference delivery and storage migration
247. Reassess storage, custody, and API behavior at the adopted revision.
See the [upstream revision range](https://github.com/marmot-protocol/mdk/compare/e402c5f1a4909348e1ccd037183280e885354d0b...ab1707f7260ae7041728cf6140931ab7c3bfa85e).

The disposable checkout passed `git diff --check`. Its only changes were
the two approved manifests and the generated lock. The worktree,
download and build caches, and private logs were then removed. No
candidate source or lock was published.
