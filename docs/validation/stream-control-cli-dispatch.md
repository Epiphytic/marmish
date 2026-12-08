# Native stream control dispatch validation

Beads `marmish-8zu`, based on `7f28656753cea26999d3a00ac5b1d568f2c94442`.
Tests ran on Linux AMD64 with Rust 1.97.1.

| Check | Result |
| --- | --- |
| `cargo test --locked -p marmish-native --lib 'cli::'` | 67 passed |
| `cargo test --locked -p marmish-native --lib stream_session::` | 6 passed |
| `cargo test --locked -p marmish-native --lib 'command_target::'` | 6 passed |
| `cargo test --locked -p marmish-native --lib 'command_srv::'` | 6 passed |
| `cargo test --locked -p marmish-native --test stream_control` | 1 passed |
| `cargo clippy --locked -p marmish-native --lib --tests -- -D warnings` | Passed |
| Changed-file Rustfmt, staged whitespace and ontology freshness | Passed |

The shipped binary printed the exact bytes `[]\n` with exit 0. The native
and assembly paths each sent one readiness request before returning
`unknown_alias` for a malformed cancel ID and missing alias. The local
IPC fixtures checked absence of stream requests on invalid selectors,
administrative cancel and reconciliation, and canonical relay vectors on
outgoing Cancel frames. SRV owner and URL canonicalization was checked
through target parsing, synthetic DNS records and the isolated loopback
resolver fixture. Test traffic stayed on Unix and loopback sockets.

The leading match arms match the base byte for byte. The three moved arms
and fallback match after adapting the borrowed context. The package-wide
format check reported existing differences in `installed_matrix.rs` and
`installed_matrix_publication_tests.rs`. Both files match the base.

The first independent reviewer encountered two timeouts running the prebuilt
binary fixture. A direct local rerun of the same executable passed in 0.01
seconds. The fixture now kills and waits for the client on timeout and
reports the number of IPC replies, child status, stdout and stderr. Local
Cargo and direct reruns of the revised fixture each passed in 0.01 seconds.

The staged ontology check reported 465 files, 16,063 symbols and 94,155
references. Ripwire compared the staged source against the base and
returned 2 with three gating reports. The fixture calls `entry` and
`readiness`, which Ripwire marked dead, and the dispatcher has expected
short-horizon churn. Ripwire also reported two test bodies for non-gating
verbosity. Reusing the parser and framed response helpers removed the
initial duplicate-helper findings.
