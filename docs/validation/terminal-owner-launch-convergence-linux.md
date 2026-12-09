# Bounded tmux launch convergence on Linux

This private Linux fixture advances Beads `marmish-dwt.1` from
`b8a1c9ae3c8ce4b6f9896df69253bd138956a930`. Claude Code Opus approved the
[phase design](../phases/terminal-owner-launch-convergence.md) at SHA-256
`2ed4eef1cbe4630a58fc638b2b2d8a3883823b97ae5bc0ca5eeeae13d5fa59fe`
in plan session `8c802e37-60ea-4b58-a9ae-aea63511b82c`.

The local owner keeps the checked attachment private while observing client
inventory. Only the exact, still-owned worker and PTY can be installed.
A verified empty observation can retry up to six times with at least 250 ms
between a completed sample and the next round. The original deadline covers
queueing, worker launch and probing. The tests cover source loss, Stop,
worker exit, invalid tmux output, a changed slot, command timeout and a
launch deadline that expires behind a departure. Existing I/O and source
registration continue during retry spacing.

The Linux AMD64 run used tmux 3.4. The exact owner suite passed 35 tests in
192.67 seconds. The focused launch run passed 11 tests in 153.18 seconds.
Seventh-round exact acceptance took 2,255 ms. Seventh-round empty
exhaustion took 2,269 ms. Strict all-target Clippy passed with ordinary
features and installed-checks. The source-matched ordinary binaries built
and had zero private owner symbols. Scoped formatting and staged
whitespace passed.

The existing local 30-sample PTY fixture measured echo p50 of 2.090 ms
and p95 of 2.108 ms. Individual observations measured first attachment at
194.745 ms, first prompt echo at 2.340 ms, detach at 191.334 ms, delayed
stop at 281.566 ms, and warm reattach at 196.376 ms.

## Reproducing the local suite

Use a dedicated Cargo target directory. Build the ordinary binaries without
installed-checks and set MARMISH_TEST_DAEMON to the absolute path to that
target's debug/marmishd. Set MARMISH_TEST_TMUX to the absolute path to the
trusted tmux executable.

```sh
cargo build --locked --offline -p marmish-native --bins
cargo test --locked --offline -p marmish-native --lib \
  terminal_backend::existing_owner --jobs 2 -- --include-ignored --test-threads=2 --nocapture
```

The measurements used a local Linux tmux socket. Relay latency, startup
inventory recovery, provision revalidation, installed ARM64 and macOS
behavior, and user-facing remote interactive operation require separate
qualification.

After review, the shared snapshot guard replaced two redundant checks
and a comment recorded scheduling precedence. The final source passed
all 35 tests again in 167.42 seconds and both Clippy configurations.
Its seventh-round exact and exhaustion cases took 2,269 and 2,286 ms.
The final 30-sample local PTY run measured echo p50 of 2.085 ms and
p95 of 2.103 ms. [Independent review](../reviews/terminal-owner-launch-convergence.md)
