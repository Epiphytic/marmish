# Private terminal departure convergence on Linux

The [departure convergence plan](../phases/terminal-owner-convergence.md)
was reviewed against base `a49975346a97349bf126611e41094f8b87a56495`.
Claude Code Opus approved the plan in session
`9e36b540-c335-4a3c-91ac-598fbd066ab2`. The approved plan SHA-256 is
`61461da10f4726d310e72ae85d80578a9fe513b460e98275e26d9d1afb3d3e8c`.

The author qualification used unprivileged Linux AMD64, tmux 3.4, the
same-source native daemon and worker, and disposable private state.

All 23 private owner and native probe tests passed in 165 seconds. The
ordinary terminal integration suite passed both default tests, plus the
explicitly selected local tmux and checked native worker tests. With 30
samples, the ordinary native worker measured 43 µs median and 96 µs p95
key-to-marker latency. First render took 52.7 ms, detach took 60.5 ms,
and reattach took 53.2 ms. The private owner measured 2.09 ms median and
2.11 ms p95 echo latency across 30 samples. These are measurements from
one local run.

Strict locked all-target Clippy passed with default features and with
`installed-checks`. Both ordinary binaries lacked the private owner,
settlement and fixture-control symbols. Scoped formatting, staged
whitespace and the staged code ontology check passed.

The retry fixture supplied one previously verified client row only when the
real tmux command exited successfully with zero client bytes and the full
topology had been validated. The seventh-round success used a real empty
sample. The exhausted branch consumed seven injected lingering samples from
the original proof and retained the attachment charge. Each branch made
21 real read-only inventory subprocess calls. The success case reopened the
same pane and read a shell variable set before departure. The exhausted case
remained unavailable and persisted its quarantine.

The first-to-last completion span was 2,186 ms for verified empty on
round seven and 2,185 ms for exhaustion, with six retries in each case.
In the single-retry progress test, releasing the first barrier to verified
detach took 440 ms. Registration took less than 1 ms and the separate
PTY round trip took 2 ms both before release and after a retry had been
scheduled. Stop remained pending at a 100 ms observation during the first
round and at a 20 ms observation during retry. The profile lease remained
held in both cases. The live parked probe reported expiry 1,993 ms after
the barrier signal. The command deadline had started before that signal.

The strict classifier exercised malformed output, extra rows, wrong session,
PID and PTY, and absence of a prior proof. A launch that became stale after
successful native inventory reached departure without a retained proof.
A different persisted witness in the monitor was rejected before any
departure command launched. The existing worker rollback and replaced
topology tests stayed in the suite.

Controlled monotonic instants exercised retry due equality, queue rotation,
expiry behind a sleeping retry, one step per tick and custody of a failed
probe as another queued departure expired. The real parked-child test
observed command-deadline settlement through the one-shot event, confirmed
that the attachment charge remained and that the owner cleared the barrier,
then verified exact reap in a separate window. A fresh registry read after
Stop verified durable quarantine.

These measurements concern local owner and worker behavior. Launch and
startup recovery convergence, durable retirement and hard-death recovery
are deferred. This phase does not qualify macOS, Marmot relay operation or
installed artifacts.
