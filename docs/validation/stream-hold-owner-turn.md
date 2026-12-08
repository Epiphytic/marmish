# Stream hold owner turn validation

Beads issue `marmish-2ac`, tested on Linux x86-64 with Rust 1.97.1. The
implementation starts from `b4addcc74c9c3df955f4177daebd3cd6ffe0c697`.
Claude Code Sonnet approved the
[phase design](../phases/stream-hold-owner-turn.md) at SHA-256
`df74629c565a44046beec98b3a7dc8796b16d30844b48445d93212509f462a3d`.
The fixtures use disposable accounts, encrypted SQLCipher stores and the
upstream MDK runtime. Publication stays under the private offline adapter
gate. The test-only owner operation has no CLI or IPC entry point.

## Fault and recovery tests

- An exact, complete fanout takes the transport ACK path. The transport ID
  differs from the storage ID in this fixture. The synchronous MDK ACK
  deletes the exact fanout, preserves unrelated rows in the same and another
  group, preserves queued work and cancellation observation, and the
  committed watch projection survives reopen. The live stream record and
  runner-admission sentinel stay unchanged. The publication attempt count
  stays unchanged.
- A temporary SQL trigger aborts the evidence update before the native ACK.
  The injected SDK failure and no-deletion seams preserve committed evidence
  and leave both the fanout and hold pending. A second temporary SQL trigger
  aborts the journal ACK after native deletion has been observed. The live
  owner retries from its exact witness, with the native ACK seam set to fail
  if called. The fault fixture runs no ordinary submit or drain pass between
  failure and retry.
- A later turn refuses absent retention when evidence or revision disagrees
  with the current witness. Reappearing retention invalidates the previous
  witness, and reopening does not reconstruct a witness from committed
  evidence. A stale request for a different revision preserves the witness
  for the current, unchanged row.
- Clear retirement uses the journal transaction and preserves the original
  resolution across reopen and exact retries. Tests also cover unknown
  handles, already-ACKed holds, an expired deadline, invalid wall time,
  queued and cancelled work, recovery mode, real SDK unhydrated and
  quarantined groups, zero acceptance, incomplete fanout, pending MLS
  confirmation, native ID conflicts, duplicate application IDs across and
  within groups, history capacity and revision overflow.

The wall clock is sampled once before the final monotonic deadline check.
The journal ACK uses milliseconds from that sample. Operator retirement uses
whole Unix seconds from the same sample. The completion witness is held by
one live owner and capped at 1,024 records. An observed binding change,
renewed retention, a committed disposition or owner drop invalidates it.
At capacity the cache rechecks current journal bindings before admitting
another receipt. The cancellation check applies to Clear retirement. A
complete, accepted exact fanout has no surviving publisher for that fanout,
and ACK leaves the group-level cancellation marker intact.

Ordinary scheduling keeps its existing reconciliation rule. A regular
submit pass may record a journal ACK from matching evidence and the absence
of retention, including during the same owner's lifetime. The stricter
witness applies to the test operation, and the post-deletion fixture
exercises it without a scheduler pass. The fixture exercises recovery
within one process and confirms committed outcomes after reopen.

## Commands and results

Built the native library test binary with
`cargo test --locked -p marmish-native --lib --no-run`. Ran each selected
test using its exact name and a 60-second timeout. The selection included
the seven `stream_hold_turn_` cases, existing `stream_hold_` cases, and
the ordinary publication ownership and uncertainty regressions. All 26
passed. The seven new tests took 12.05–12.91 seconds each in the bounded
parallel run, including disposable account and database setup.

Strict Clippy passed for default features and with `installed-checks`.
All modified Rust files passed rustfmt. The workspace-wide rustfmt check
reported existing differences in `crates/marmish-mdk/src/tests.rs`,
`crates/marmish-native/src/installed_matrix.rs` and
`crates/marmish-native/src/installed_matrix_publication_tests.rs`.
