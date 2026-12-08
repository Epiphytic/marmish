# Native existing-session terminal owner review

Beads `marmish-dwt.1`. Agy independently approved the private proof design
in session `a1be23be-f3d4-4cb8-b409-d10356038f31`. Agy's later code review
attempts returned HTTP 429. Once Claude Code authentication was restored,
Claude Code Sonnet in auto mode **approved** exact staged tree
`86deaa00b9554ad6b4963a6665bf1e993006774d` in session
`4728c2c3-5c1a-446f-bc7a-b9890b1ebd84`.

The review verified consistent Stop/source lock ordering, custody
installation before Ready, cleanup after a lost reply, fencing around native
PTY effects, and private SQLCipher registry lifecycle. After building the
complete native binary layout, the reviewer passed all eight real-tmux owner
tests in 27.3 seconds and seven backend tests. Strict default all-target
Clippy, scoped formatting, and a normal-binary symbol audit passed. First
attachment took 69.4 ms, warm reattachment 69.7 ms, and local pane echo
measured 2.15 ms at p95 over 30 samples.

Approval covers the private Linux existing-session proof. Before production
activation, the owner needs bounded client inventory retries, bounded
post-spawn custody cleanup, idempotent retired-directory recovery, a
provisioning recheck, and registry closure before releasing the lease.
Forced owner death, saturated queues, non-Linux targets, takeover, observing,
session creation and CLI/IPC/relay integration remain unqualified.
