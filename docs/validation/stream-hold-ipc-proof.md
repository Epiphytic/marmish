# Stream hold reconciliation IPC validation

Beads `marmish-2ac`. Linux x86-64, Rust 1.97.1, based on
`6a3ad8857cc2456c8929c0bdd4e1f43249f68978`. Claude Code Opus approved
[the phase design](../phases/stream-hold-ipc-proof.md) at SHA-256
`819e2d73c4202788c6aa3ed9da7d635553b1b5e4a16da6a276748d14c6964555` in
session `fda89a5f-a4f2-44df-90c6-ed26170d6611`.

- The fixture used the existing authenticated profile Unix socket, mode
  `0600`, under a disposable profile lease. One thread owned MDK and its
  SQLCipher store. A separate listener runtime served the sockets and watch
  reads. Tests exercised same-UID access, profile isolation, closed schemas,
  explicit consent and redaction in both threads' diagnostic captures.
- A seeded 64-item owner queue returned `busy` before dispatch. With the
  owner paused at each of the three final mutation gates, read-only hold
  listing completed within one second. Expiry and reply-channel retirement
  left the journal, native retention and visible hold unchanged.
- Concurrent exact callers received one `resolved` and one `already_resolved`
  receipt for the same revision. The original request recovered the stored
  result after reply loss and graceful reopen. The fixture checked both
  event and logical-attempt replay fences.
- Ordinary ACK used exact retained native evidence. Neither loss of its
  reply nor a different positive requested revision masked the authoritative
  result while its ACK audit was retained. Seeding the bounded history
  through the journal exercised real eviction and an unknown historical
  cursor. Queued and unknown ownership refused before admission. SDK ACK,
  deletion-proof and journal ACK fault cases stayed uncertain after
  admission. A journal-only repair required the in-process completion
  witness. Reopen discarded that witness and left the pending hold visible.
  The ordinary ACK also preserved the unrelated retained fanout, queued
  intent, live stream admission state and group cancellation marker. The
  publisher attempt counter did not increase.
- The normal test listener rejected the fixture frame before enqueue.
  Integration probes started the actual non-test `marmishd` with disposable
  credentials. Each probe checked kernel peer credentials, received a valid
  status on the profile socket, got `invalid_request` for the same raw
  resolve frame and shut down cleanly. The default run took 12.79 seconds,
  and the `installed-checks` run took 7.20 seconds. A disposable loopback TCP
  endpoint held TLS activation open for the IPC probes. These probes exercised
  local authentication and parsing before activation.

## Test runs

The commands below use the locked offline dependency graph.

| Check | Result |
| --- | --- |
| `cargo test --offline --locked -p marmish-native --lib stream_hold_ -- --test-threads=2` | 33 passed in 168.40 s before the final fixture-only assertion and formatting refinements |
| `cargo test --offline --locked -p marmish-native --lib ipc:: -- --test-threads=2` | 21 passed in 61.76 s |
| `cargo test --offline --locked -p marmish-native --lib stream_hold_ipc_ -- --test-threads=2` | 9 passed in 70.79 s |
| `cargo test --offline --locked -p marmish-native --features installed-checks --lib stream_hold_ipc_ -- --test-threads=2` | 9 passed in 70.53 s |
| `cargo test --offline --locked -p marmish-native --test stream_hold_ipc_rejection` | 1 passed in 12.79 s |
| Same subprocess probe with `--features installed-checks` | 1 passed in 7.20 s |
| `cargo clippy --offline --locked -p marmish-native --all-targets -- -D warnings` | Passed |
| Same Clippy check with `--features installed-checks` | Passed |

Every edited Rust file passed rustfmt, and the staged diff and ontology
checks passed. Workspace-wide rustfmt reported the same pre-existing changes
in `crates/marmish-mdk/src/tests.rs`,
`crates/marmish-native/src/installed_matrix.rs` and
`crates/marmish-native/src/installed_matrix_publication_tests.rs` recorded
in the [owner-turn validation](stream-hold-owner-turn.md).

## Qualification limits

The mutation operation is compiled only into Linux unit tests. The Linux
fixture qualifies graceful reopen. Crash recovery, late native callbacks,
macOS and cross-platform installation remain outside this proof. The
UID boundary includes the existing foreign-UID predicate test and a real
same-UID socket exchange. No foreign-UID subprocess or public relay was used.
