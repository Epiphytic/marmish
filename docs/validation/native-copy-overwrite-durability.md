# Native copy overwrite cancellation validation

Beads `marmish-8ka.6`. This increment uses the real copy client, the
owned native helper subprocess, framed local IPC, and the local GET
worker on Linux x86_64 with ext4 under `/tmp`. Each case creates its own
temporary copy state, joins its worker and helper, and removes its
owned temporary directory.

| Direction | Cancellation point | Destination before Resume | Checkpoint before Resume | Resume data frames |
| --- | --- | --- | --- | --- |
| PUT | Before rename | Exact old file, including inode, bytes, mode and mtime | `CommitPrepared`, full staged file | 0 |
| GET | Before rename | Exact old file, including inode, bytes, mode and mtime | `CommitPrepared`, full staged file | 0 |
| PUT | After rename | Prepared inode, source bytes and metadata | `CommitPrepared`, private data path absent | 0 |
| GET | After rename | Prepared inode, source bytes and metadata | `Committed`, private data path absent | 0 |

The test checks the full durable digest and overwrite binding in all
four cases. Each Resume receives the committed receipt and retains the
same prepared inode with the source bytes, mode, and mtime. PUT signals
its owned helper explicitly. GET sets and checks the worker cancellation
flag before releasing the commit barrier.

## Local checks

The final test harness passed all three selections below after its
assertions were extracted into focused test helpers.

- `cargo test --locked --offline -p marmish-native --lib copy_integration_tests::cancel`
  passed all 5 tests in 75.96 seconds, including the four new overwrite
  cases, the four existing no-clobber barrier cases, and the existing
  buffered and post-receipt cancellation coverage.
- The debug test binary passed 39 checks in 31.71 seconds with
  `copy_files::tests` and five local integration cases covering empty
  files and an existing destination, partial durable prefix and changed
  source, GET cancellation before commit, interrupted PUT and lost
  receipt, and malformed finish after a durable receipt. These tests
  also exercise staged-state corruption and replacement identity.
- `cargo test --locked --offline --release -p marmish-native --lib copy_integration_tests::cancel::actual_helper_cancel_at_overwrite_commit_barriers_preserves_committed_outcomes`
  passed the four overwrite cases in 12.60 seconds in the optimized
  test harness.
- `ripwire . --quality-delta` reported zero blocking findings after the
  test harness cleanup. Its new test and snapshot findings are
  contradicted by the compiled test running successfully.

The scoped test controls are compiled into libtest. The local results
cover controlled cancellation and process exit on the test filesystem.
Power-loss durability, the installed daemon and relay path, other
platforms, and archival-format upgrades are separate validation work.
