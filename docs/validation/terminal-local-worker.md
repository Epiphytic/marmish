# Local terminal worker qualification

Beads `marmish-dwt.1`. Linux AMD64, unprivileged user, Rust 1.97.1, tmux
3.4 from `/usr/bin/tmux`. The checked-out source starts at `525a8d2` and
imports the local worker and test fixture from `b9c537c`. Both native
frontend entry points are byte-identical to the base. The private worker
dispatch runs after their existing process-limit bootstrap.

Seven backend cases exercise process identity, socket permissions and
ownership, tmux executable path policy, ordered worker status and startup
refusal, generation checks after a partial write, inherited-descriptor
closure, and cleanup after a caller deadline. The parser accepts the exact
two success markers followed by EOF from an owned session-leader fixture.
The negative rows verify group custody before testing duplicate, missing,
out-of-order and trailing records. Another case retains the waitable leader
through the owned group's TERM grace, then reaps it. Tmux path tests verify
trusted absolute and parent-relative symlink resolution and reject unsafe
ancestors, wrong owner, invalid mode, wrong file type and excess links.
The two binary cases verify private token routing, arity refusal, failed
exec, attached PTY descriptors, and the actual worker's fixed tmux argv and
clean environment. Copy and Vault private routing and normal help continue
to use their existing entry points. The fixture uses no credential provider.
Three engine process-limit cases passed.

The real worker tests use a fresh private foreground tmux server per
repeat. They check missing, prefix-only and option-like session names,
unchanged session inventory and pane identity, exact UTF-8 rendering,
resize, interrupt delivery, detach and reattach to the same pane, natural
child exit, PTY hangup and reaping. Each repeat also tests the no-start
behavior against a stale socket. The test accepts a startup refusal or an
observed child exit, PTY hangup and reap after exec within the test deadline.
The stale socket remains disconnected, with identical inode metadata and
no new files in its owner-only directory. The standalone historical fixture
passed its deliberate unwind cleanup case. The fixture verifies the
server was reaped and the socket and its private directory were removed.
The process and directory inventories were clear after the run.

| Repeat | Samples | Key echo p50 | Key echo p95 | First render | Detach | Reattach |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 30 | 183 µs | 231 µs | 53.706 ms | 60.370 ms | 55.009 ms |
| 2 | 30 | 52 µs | 78 µs | 52.987 ms | 60.377 ms | 54.810 ms |
| 3 | 30 | 198 µs | 587 µs | 52.548 ms | 60.463 ms | 53.435 ms |

Each paced keystroke sample measures elapsed time from local PTY write to
the matching pane echo. First render and reattach include worker startup
validation. Detach includes the owned attachment's shutdown and reaping.
These measurements cover only local PTY and tmux. Network transport,
remote admission and installed Linux ARM64 and macOS are separate gates.

Both default and installed-checks all-target Clippy passed with warnings
denied. Scoped Rustfmt and the code diff whitespace check passed.

The path-policy and inherited-descriptor cases were rerun with output
capture disabled as UID 1001 under trusted home ancestors. Both executed
with no skip message.
