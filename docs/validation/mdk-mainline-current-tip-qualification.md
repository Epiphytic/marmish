# MDK master dependency and compiler qualification

Bead `marmish-315.6`. This evidence covers a detached dependency-only candidate at Marmish `3a9429b08929610dfd28b9d0489cc3b6f81d6fef`. The approved phase plan SHA-256 is `d15bdd19d79b4e753980d351100eddd91a4a64d1c650d99e8e9dd71816785683`. The plan reviewer was Claude Code Opus, review `bf81b28d-ec71-4528-9266-baae867a297c`. This candidate is available for completed-increment review.

## Provenance

- At 2026-12-09 19:59:30 UTC, a fresh bare fetch from `https://github.com/marmot-protocol/mdk` observed canonical master at `d3e1dd3f771e70074d74cfa3f81732feaed5d0bc`. Global and system Git configuration and object replacement were disabled. Git verified the previous sample `f8903e00d370816355b658e96301c124f66b8efe` as its ancestor, nine commits earlier.
- One unlocked `cargo metadata --format-version 1` generated the exact root lock. All ten MDK package entries use `git+https://github.com/marmot-protocol/mdk?branch=master#d3e1dd3f771e70074d74cfa3f81732feaed5d0bc`. The canonical reference returned the same SHA after resolution at 19:59:50 UTC. The branch declaration allows later resolution to move and the generated lock controls this experiment.
- The manifests are byte-identical to the historical dependency candidate. Compared with the production baseline lock, the new lock has 740 packages versus 753, with 93 exact identities removed, 80 added, and 10 retained identities with changed records. Compared with the historical qualification lock, all 740 package identities and dependency lists match after normalizing the MDK revision. The only package-record changes are the ten MDK source revisions. The upstream HPKE app dependencies remain outside the audited Marmish dependency graph.
- Root lock SHA-256 `792db98397f6dc4c5f066d71fea12be7aa7fe704b3a907dea53fbfaddd64aaba`. Three-file dependency patch SHA-256 `aea7bd7fe16c4c6b4ed1c11c5fded4d464333cea5a7c4b9ee640f2e692ca3fdf`. Staged tree `ca44b96e345e33c7393fa01a53a462ac41343330` includes the two manifests, the generated root lock and the matching ontology inventory. The exact staged patch SHA-256 is `1f274c03d55ab45ff55627c09601341a03439a8ccd1686d342829e58d6eed1e5`. Offline staged ontology update and check passed for 465 source files, 16,063 symbols and 94,155 references.

## Locked graphs

All 156 offline `cargo metadata --locked` and `cargo tree --locked` invocations passed. Scope included Linux AMD64, Linux ARM64 and macOS ARM64. Each target got five selections covering workspace production, native production, workspace tests, installed-checks and engine fault injection, with inverse trees for reached provider and feature boundaries. The 15 forward trees and 132 inverse trees matched the prior qualification after normalizing the checkout path and MDK revision. Rust and Cargo were 1.97.1.

| Boundary | Result |
| --- | --- |
| SQLCipher | Each selection reaches one package with `links = "sqlite3"`. `rusqlite 0.41.1` uses `libsqlite3-sys 0.39.1` patched to `0f1ab7393ae5d62d44a94a5a5107c00b23d4ed58`, with `bundled-sqlcipher`, vendored OpenSSL and no second SQLite provider. |
| Arti and Nostr | Native selections use registry Arti and tor-rtcompat 0.49.0, with 35 distinct Tor package names at one version each, plus `nostr 0.45.7` and `nostr-sdk 0.45.6` from `4904ffb85f60178375a1dda659a61793f36f03b8`. Engine-only selections do not reach the Tor line. |
| OpenMLS and hax | OpenMLS and the resolved support crates share `d8f4c85cd43e8ee62723e4ba1d28ec618dd90562`. The hax 0.3.7 macro patch `8f9cb576e58f6cc7e9ed249a7d4439b0f7ed0da7` is selected in the full lock and unfiltered graph but absent from the 15 filtered trees. |
| Feature separation | No `test-support`, `test-policy-overrides`, `test-crash-hooks` or `pq-ciphersuites-experimental` in production selections. `marmot-session/test-support` appears in the dev selections that reach the native crate. |
| RSA | Native graphs still reach `rsa 0.9.10` via the previously identified Arti edges. Engine graphs do not reach it. Advisory review remains with `marmish-940`. |

The root and independent locks were checked before and after each audited command.

| Independent lock | SHA-256 |
| --- | --- |
| `oddlang/application/Cargo.lock` | `5e320004a414fc7d2a365847de1a06a494efeb8aa3f123b5a32c3b0bca9e7b0a` |
| `oddlang/application/full/Cargo.lock` | `194579b08977f62337dd5ee326d22859ba9ca53db0e5d640d667079114a18118` |
| `tools/installed-fixture/Cargo.lock` | `6acd8c25f0e1fdfab28b44287639d12779fcadb1e511b52e0b8c83c6b924aa20` |

Oddlang remains held. No Oddlang root was resolved or compiled. Its path dependency would change if this candidate were adopted, so the owner still needs to decide the independent locks' disposition.

## Linux AMD64 compile diagnostics

The checks ran sequentially with four Cargo jobs, offline, in a fresh target directory. The SQLite build script emitted `static=sqlcipher`. Workspace production failed on the Marmish native library with 22 diagnostics. Twenty-one diagnostic records match the `f8903e00` compiler sample exactly. The remaining record was already a failing initializer in `mdk_adapter.rs:542`. It now also requires `TransportEndpointFailure.required_pow_difficulty`, in addition to `pre_send` and `size_class`. Treat synthetic transport failures and legitimate relay PoW refusals as distinct inputs to the adapter. The unchanged library blockers include bounded SDK acquisition, retired relay-status variants, typed inbox route and failure conversion, session initialization and sealing, KeyPackage ciphersuite, explicit member restriction, publication observations, and new inbound variants.

| Arguments after `cargo check --locked --message-format=json` | Exit | Wall time | Result |
| --- | ---: | ---: | --- |
| `--workspace` | 101 | 138 s | 22 native library errors. |
| `--workspace --all-targets` | 101 | 28 s | 22 native library and 51 native library test-target errors. |
| `-p marmish-native --all-targets --features installed-checks` | 101 | 22 s | 22 native library and 51 native library test-target errors. |
| `-p marmish-engine --all-targets --features fault-injection` | 0 | 8 s | Engine and its test targets compiled. |

Both all-targets commands matched the historical 73-error multiset except for the two occurrences of the same initializer diagnostic, one from each native library target. The production check matched the earlier multiset with the single same substitution. No Arti connector error was emitted. Native compilation still blocks any runtime inference. No test binaries ran, no SQLCipher databases were exercised, and no relays or Tor endpoints were contacted. Linux ARM64 and macOS ARM64 evidence is dependency graph coverage.

## Adoption gates

The canonical reference recheck at 20:03:17 UTC matched the start and post-resolution checks. Final candidate input hashes, independent locks and staged whitespace checks passed. The historical candidate and production root lock stayed unchanged. The isolated candidate contains the generated dependency inputs and the matching ontology, with no adapter or schema-policy edits.

Source inspection confirms 225 explicitly registered migration IDs at the sampled tip, ending in 250, with gaps after 153 and 180. Registry source SHA-256 `5c05c09c6e9b8dc279065dbff78f64975275e547958bdb562140fb6b25b0e356`. Current Marmish preflight accepts through 166. An adoption phase still needs reviewed storage admission rules and runtime tests for encrypted migrations, wrong keys, old-profile and downgrade behavior, and ReInit lineage across wipe and restart. Transport adoption still needs a scoped adapter design addressing both the inherited API changes and the new PoW metadata, and subsequent cross-platform installed and relay testing.

Production adoption remains contingent on the separately reviewed lock checker, the owner disposition for held Oddlang locks, and reviewed resolution of `marmish-940`. Recheck the canonical master and any intervening delta before proposing adoption. No commit or tag was created.
