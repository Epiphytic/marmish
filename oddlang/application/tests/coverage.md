# Marmish declarative test coverage

**13 of 71 inventoried scenario and role combinations passed with zero new Marmish-authored Rust in the suite (18.3%).** The passing receipt covers Apple Silicon macOS. It records 17 expanded cases, including 12 upstream/candidate comparisons, two candidate-only argument rejections and three compiler controls. Both version aliases ran inside each changed-field control. The figures below use the upstream native workspace at `af54339d250290490d62d4475a77539b7e739071`, its native release qualification definitions, and the historical metadata verifier at `1e8b30928b7faa389b2c9063ae49b4b6748f2c4e`. [Current suite](suite.json) · [Pinned test contract](contract.json) · [Run evidence](../../../docs/validation/oddlang-declarative-metadata.json) · [Original receipt](../../../docs/validation/oddlang-release-info.json)

A scenario is a distinct, independently identifiable observable workload for a role. A pair test has one joint client/server obligation. PUT and GET are separate obligations. A finite warm invocation repeated three times counts once. Sequential steps and cleanup assertions in a single lifecycle count together. The denominator covers the scenarios listed below. Source-level unit tests, compiler lint checks, post-publication checks and diagnostic reruns have different targets and are described separately.

| Implementation needed to reproduce the full scenario | Distinct | Passed in linked receipt | Unexercised in linked receipt |
| --- | ---: | ---: | ---: |
| Built-in actions with portable literals, pinned files or independent executable observations | 11 | 11 | 0 |
| Reusable Cargo build provider plus portable actions | 2 | 2 | 0 |
| Upstream Marmish-specific qualification code, including native or CI-side fixture/oracle logic | 58 | 0 | 58 |
| **Total** | **71** | **13** | **58** |

The third row describes the currently available way to reproduce the **entire** upstream check. The existing installed checker can be imported and called as a tool. It implements product-specific assertions about grants, receipt identity, journals, installation and ownership of cleanup. A generic process runner can launch it, but a successful launch cannot witness those assertions. Generic readiness, deadlines, pipes and signal handling are reusable parts of those scenarios.

## Metadata and compiler obligations

| Roles | Scenario | Distinct | Expanded in receipt |
| --- | --- | ---: | ---: |
| Client and daemon frontends | Exact version and release-info in both complete and missing-worker layouts. Version has two equivalent selectors. | 8 | 12 |
| Client and daemon frontends | Unmatched argument diagnostic, both channels and exit status | 2 | 2 |
| Compiler | Appending one byte to a pinned import is rejected before assembly | 1 | 1 |
| Compiler and generated candidate | Select commit text or non-string schema instead of version, rebuild, then check both aliases | 2 | 2 |

## Live installed workloads

The eight transfer cohorts account for **44 distinct workloads and 162 platform cells**. Three directed-pair cohorts expand over nine client/server platform pairs. Edge and interruption cohorts use a same-platform pair on each of the three hosts. Each pair requires separate identities and workspaces. The harness establishes readiness before traffic, reconciles client and server state, and verifies cleanup. The upstream v0.3.1 receipt provides a reference workload inventory from an earlier native release. The linked Oddlang receipt provides metadata evidence only. [Native release measurements](../../../docs/validation/v0.3.1-release.md) · [Transfer workflow](../../../.github/workflows/streaming-installed.yml)

| Joint client/server scenario | Distinct | Platform cells | Source |
| --- | ---: | ---: | --- |
| Duplex binary stream with verified bytes and terminal state | 1 | 9 | [Streaming cases](../../../crates/marmish-native/src/installed_streaming_cases.rs) |
| Rsync push and pull | 2 | 18 | [Transfer cases](../../../crates/marmish-native/src/installed_transfer_cases.rs) |
| Native copy PUT and GET | 2 | 18 | [Transfer cases](../../../crates/marmish-native/src/installed_transfer_cases.rs) |
| Missing executable, policy denial, rsync bootstrap without seclusion, interrupt, signal with closed output, broken-pipe detach, killed-client detach, peer quota and pre-open interrupt | 9 | 27 | [Closed edge evidence](../../../crates/marmish-native/src/installed_edges.rs) |
| Rsync SIGINT, SIGTERM, SIGHUP, process-group SIGINT, timeout and independent failure | 6 | 18 | [Rsync cases](../../../crates/marmish-native/src/installed_edge_rsync.rs) |
| PUT and GET each exercise empty input, existing-file refusal, overwrite, symlink or directory source, symlink or directory destination, receipt seed, changed source, changed binding and corrupt checkpoint on resume | 22 | 66 | [Copy case keys](../../../crates/marmish-native/src/installed_edge_copy.rs) |
| Interrupted PUT and GET with durable prefix, cancellation, resume and final byte/cleanup proof | 2 | 6 | [Interrupt cases](../../../crates/marmish-native/src/installed_copy_interruption_cases.rs) |

The remaining **14** installed, foundation and provider workloads complete the survey of 58 project-specific scenarios.

| Roles | Distinct | Platform expansion | Scenario and evidence required |
| --- | ---: | --- | --- |
| Command client, server and worker | 1 | 9 directed pairs | Install, initialize separate client/server identities, exchange readiness, execute remote command and reconcile output, receipts and cleanup. [Matrix](../../../crates/marmish-native/src/installed_matrix.rs) |
| Daemon and command clients | 2 | 3 hosts each | Natural exit after the configured admission count, and independent wall-clock uptime expiry. Confirm owned termination and cleanup. [Autoexit and uptime](../../../crates/marmish-native/src/installed_autoexit.rs) |
| Client and running server | 2 | 3 cold samples and 9 warm samples | Cold and reused-room finite commands with distinct stdin and large independently checked stdout/stderr. [Benchmark](../../../crates/marmish-native/src/installed_benchmark.rs) |
| Daemon, running worker and client | 1 | 3 hosts | Observe execution before ordinary stop and after reopening, then prove marker continuity, quiescence and final cleanup. [Recovery](../../../crates/marmish-native/src/installed_recovery.rs) |
| Policy authority, server and client | 1 | 3 hosts | Zero-grant refusal, policy denials, identical retry, local conflict, persisted evidence and both daemon stops. [Policy](../../../crates/marmish-native/src/installed_policy.rs) |
| Installer, daemon and provider | 1 | 3 hosts | Install A, run A, upgrade B, recover B, roll back A, reject C, verify provider and cleanup. [Version lifecycle](../../../crates/marmish-native/src/installed_version_lifecycle.rs) |
| Native endpoint and relay | 2 | 3 hosts each | Direct WSS and Arti onion foundation checks require authenticated encrypted flow and runtime/state cleanup records. [Foundation workflow](../../../.github/workflows/v02-native.yml) |
| Installer and interactive client | 2 | 3 hosts each | Actual candidate bootstrap and PTY quickstart with explicit relays and blank input selecting the default relay pair. [Candidate workflow](../../../.github/workflows/v02-release.yml) |
| Installed client and native secret store | 2 | Linux x86-64 and ARM64, macOS ARM64 | Default-auto custody with a private Linux DBus/keyring session or macOS disposable Keychain. A test-owned root, secrets, sessions and teardown are required. [Candidate provider check](../../../tools/marmish_native_keychain_check.py) |

## Reproducing upstream gates

- Run default and installed-feature test binaries as separate source gates. The package job uses `cargo test --locked --no-fail-fast -p marmish-engine -p marmish-native -p marmish-vault`; the installed-tools job adds `cargo test --locked -p marmish-native --features installed-checks`. The foundation workflow also exercises `marmish-stream`. For full source coverage enumerate workspace packages and both feature configurations. Record ignored cases separately. The macOS opt-in selected-keychain test has its own disposable provider workflow. Historical pass counts are tied to the cited source and toolchain. [Candidate workflow](../../../.github/workflows/v02-release.yml) · [Opt-in Keychain test](../../../.github/workflows/v02-provider.yml) · [Native suite evidence](../../../docs/validation/v0.3.1-c2-validation.md)
- Exercise downloaded artifacts through the pinned bootstrap, installed-check executable and deterministic remote fixture. The matrix invokes `marmish-installed-check prepare`, exchanges immutable identity records, supervises owned processes, and rolls up all nine cells. Every worker needs its role-specific tools, manifest pins, candidate run and attempt, source SHA, rendered bootstrap, relay and bounded workspace. The non-transfer cohorts are `matrix`, `autoexit`, `uptime`, `benchmark`, `recovery` and `policy`. The streaming policy enumerates the eight transfer cohorts. Version lifecycle uses a separate workflow. [Installed workflow](../../../.github/workflows/v02-installed.yml) · [Streaming policy](../../../tools/v02-actions/streaming-policy.mjs) · [Version lifecycle workflow](../../../.github/workflows/v02-version-lifecycle.yml)
- The pinned upstream resolve jobs admit a reviewed master candidate and verify workflow provenance. A skipped PR-branch resolve job yields zero workload evidence. A candidate PR gate needs an independent, explicitly scoped path to verify and stage its own downloaded artifacts. Public GitHub/Iris HTTPS installation is a later distribution check that requires published assets and pinned bootstrap commits. The upstream public installer qualification covers two origins on three targets. [Candidate resolver](../../../tools/v02-actions/workflow.mjs) · [HTTPS gate](../../../.github/workflows/v02-installer-https.yml)

The denominator excludes the historical v0.1 Python reference runtime, public HTTPS promotion, the private implementation details inspected by unit tests, diagnostic retries and independent role-by-option CLI cases outside these qualification drivers. The assembly's wider CLI and lifecycle surface remains separately inventoried. [Application boundaries](../inventory.json)
