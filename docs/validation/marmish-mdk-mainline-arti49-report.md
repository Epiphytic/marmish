# MDK mainline compile assessment with Arti 0.49

Beads `marmish-315.6`. This Linux AMD64 assessment keeps the
[original dependency and trust boundaries](marmish-mdk-mainline-compatibility-report.md)
and applies only the separately reviewed change to the direct Arti client
requirement. The design reviews were ddc1c2fe-1dbc-4ea4-878b-aa95519d4554
and 8390478e-9df0-4174-8fac-b080d30ae837. The source base is Marmish
`23bc7c346dbc426901c5efa5501cad940ef3fdfb`. Cargo and rustc are 1.97.1.
The disposable candidate changed the root manifest, native manifest and
root lock. It kept `tor-rtcompat = "=0.47.0"` and application Rust source
as specified by the accepted amendment.

## Resolution and graph

Both initial and locked Linux-target metadata succeeded. The candidate
lock SHA-256 is
`de43d7b90ea34e86ed2e002e3876418a6d1a63811d0a3325f86218cab5cd505e`.
The incoming MDK branch and all ten resolved MDK Git package IDs matched
`e402c5f1a4909348e1ccd037183280e885354d0b`. Locked duplicate and feature
trees were collected before compilation. The results were as follows.

| Dependency | Observed result |
| --- | --- |
| Arti directory cache | `arti-client 0.49.0`, with `tor-dirmgr 0.49.0`, now shares `rusqlite 0.41.1` with the MDK/native build. |
| Tor runtime | The unchanged direct `tor-rtcompat 0.47.0` and Arti 0.49 resolve two versions of `tor-rtcompat`, `tor-error`, and `tor-general-addr`, from the registry. |
| Native SQLite | One `sqlite3` links provider, `libsqlite3-sys 0.39.1` from rusqlite Git revision `0f1ab7393ae5d62d44a94a5a5107c00b23d4ed58`. Built-in SQLCipher and vendored OpenSSL are selected by the production feature graph. `bundled` is enabled through the SQLCipher feature. The SQLCipher source version is `420.0.0+sqlcipher-4.20.0-sqlite-3.54.1-libtomcrypt-1.18.2`. |
| Nostr | One `nostr 0.45.7` and one `nostr-sdk 0.45.6`, both at `nostrdevkit/nostr` revision `4904ffb85f60178375a1dda659a61793f36f03b8`. |
| OpenMLS | `openmls 0.10.0-rc.1` and the resolved companions `openmls_basic_credential`, `openmls_rust_crypto`, and `openmls_traits` share revision `d8f4c85cd43e8ee62723e4ba1d28ec618dd90562`. |
| Hax | The full lock resolved patched `hax-lib-macros 0.3.7` at `8f9cb576e58f6cc7e9ed249a7d4439b0f7ed0da7` and a registry 0.4.2. Neither macro package appeared in filtered Linux target metadata. |
| Production features | The native normal/build feature tree excluded `test-support`, `test-policy-overrides`, `test-crash-hooks`, and `pq-ciphersuites-experimental`. |

The Arti client bump resolved the original `links = "sqlite3"` solver
blocker for the approved candidate graph. The Cargo checks below establish
which source still builds against that graph.

## Locked compile checks

Each row ran through the root workspace with the graph above and four
build jobs. Timing records the wall time of a sequential check with the
same target directory, including any remaining dependency compilation.

| Check after `cargo check --locked` | Exit | Time | Result |
| --- | ---: | ---: | --- |
| `--workspace` | 101 | 132 s | Native library failed. |
| `--workspace --all-targets` | 101 | 21 s | Native library and library test targets failed. |
| `-p marmish-native --all-targets --features installed-checks` | 101 | 16 s | Native library and library test targets failed. |
| `-p marmish-engine --all-targets --features fault-injection` | 0 | 5 s | Engine compiled, including test targets. |

The compiler emitted 832 native library errors in each failed row.
Most diagnostics came from the duplicate `tor-rtcompat` runtime types and
their downstream trait bounds. The [aligned-runtime assessment](marmish-mdk-mainline-tor-runtime-report.md)
reduced the native library count to 22. The Arti-only count measures
diagnostics for that graph and overstates the source changes Marmish
requires. The following findings identify distinct incompatibilities.

| Boundary | Representative compiler findings |
| --- | --- |
| Arti runtime types | `transport.rs:393` passes Marmish's direct `tor-rtcompat 0.47.0` `PreferredRuntime` to the Arti 0.49 builder, which expects the distinct `tor-rtcompat 0.49.0` type. `Runtime` and `NetStreamProvider` bounds on the relay connector drive many downstream errors. |
| Nostr bounded acquisition and relay readiness | `mdk_adapter.rs:1449,1462` cannot import `AcquisitionEnd` or `AcquisitionLimits` or call `Client::acquire_events`. Lines 409, 424, 472, and 478 refer to missing `RelayStatus::Pending` and `RelayStatus::Terminated` variants. |
| MDK session setup and policy | `mdk_adapter.rs:946,950` needs an inbox sealer for `SessionConfig::with_storage` and entropy and a clock for `NostrMlsPeeler::new`. `with_welcome_signer_arc` is absent. The routing implementation lacks `inbox_target` at line 642, and uses an outdated inbox error type at line 668. `TransportEndpointFailure` needs `pre_send` and `size_class` at line 542. |
| MDK messaging and lifecycle | Production `SendIntent::AppMessage` constructors lack `only_to_members`, for example `command_runtime.rs:412`. `mdk_adapter.rs:916,918` needs a ciphersuite argument for each `key_package_lifecycle` access. The publication outcome match at line 2361 omits `GroupRecovery` and `InboxSealed`. |
| Durable publication observation | `PublishedApplicationMessage` constructors lack `publication_observation` at `command_evidence.rs:51` and `stream_runtime.rs:1736`. Test fixtures also use the former shape, including `command_evidence.rs:94`, `command_store.rs:4207`, and `mdk_adapter_tests.rs:1672`. The candidate exposes `OutboundFanout::first_acceptance_observation()` for accepted fanout. |

The proposed dependency bump therefore remains source-incompatible.
Aligning the direct Tor runtime is a candidate for a separately reviewed
isolation check. The concrete Nostr and MDK errors already identify
additional source work around acquisition, routing, lifecycle, and
durable publication evidence. Any port also needs a separately reviewed
plan for the candidate MDK registry version 246 and Marmish's current
storage preflight ceiling of 166, as described in the first report.

The Linux AMD64 checks establish compilation results only. Runtime,
storage, replay, Oddlang, release, and advisory qualification require
separate evidence.

The upstream master ref matched the audited MDK commit again after the
matrix. The disposable checkout passed `git diff --check` and contained
only the three expected tracked changes. The worktree, isolated Cargo
home, build output, and private raw logs were removed after recording
this report. No candidate source or lock was published.
