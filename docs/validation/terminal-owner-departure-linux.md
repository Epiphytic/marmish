# Private terminal owner departure qualification

This run exercised the [departure-only phase](../phases/terminal-owner-departure-probe.md)
against its reviewed base, `717c692789b4f4340332cfb67eac64f3933724c2`.
Claude Code Opus approved the plan in session
`0c8b4412-dd9c-4a31-9844-171cb9b0ce00`.
The reviewed plan SHA-256 was
`79dd912bc584397b406b576a08fd3b15eab477afc2fdb979153749ca29da723b`.

The tests ran as an unprivileged account on Linux AMD64 with tmux 3.4
and the native daemon built from the checkout. The qualification used
disposable profiles and local processes.

## Results

| Check | Result |
| --- | --- |
| Private owner and probe integration fixtures, locked and offline | 16 passed |
| Ordinary terminal integration | 2 default tests passed, and the opt-in native tmux test passed |
| Native all-target Clippy with warnings denied | Passed with default features and with `installed-checks` |
| Private departure symbols in the ordinary daemon and worker | None found in either binary |
| Scoped rustfmt, staged whitespace, and code ontology check | Passed |

In the measured progress fixture, registration during a between-command
pause took less than 1 ms. The separately established PTY returned the
expected bytes in 2 ms. After the pause was released, the observation
verified one detach in 80 ms. The observation took 11 bounded native
steps. Start returned Busy for the departing slot, Missing for an unknown
slot, and Unavailable for an eligible unused slot. Provision returned
Unavailable and the persisted slot count stayed at three. The departing pane
retained its shell variable across reattachment.

The parked first child expired after 2,073 ms from the barrier signal. In
this fixture and in the deterministic FIFO fixture, a separate instance
flag held only failed native probe reap. Attachment cleanup continued.
The tests observed the exact child's custody with `waitid` and
`WNOWAIT`. The live fixture released the reap hold after persisted
quarantine became visible to admission. The FIFO fixture released it after
the second departure expired at deadline equality and a later tick confirmed
its settled state while its charge remained. Once released, the scheduler
reaped the child and `waitid` reported `ECHILD`. Neither fixture launched
a second native command over the failed child.

A separate between-command fixture returned Pending from the 100 ms Stop
observation. The profile lease remained held at that point. After release,
the keeper settled the departure, completed Stop, and released the lease.
A successor immediately acquired it and verified the same pane's shell
variable. The existing constructor failure and unwind fixtures passed.

The bounded-output fixture canonicalized the fixed local `/bin/sh` path and
required an absolute root-owned regular file with group and world writes
disabled. The child cleared its environment and used close-on-exec for every
descriptor above standard I/O. The fixture verified real EOF and successful
exit for 4,096 bytes, rejected 4,097 bytes and exit code 7, and held a
fixture-owned stdin writer to check the timeout and exact-reap path.
Separate real tmux tests quarantined a changed session marker and a replaced
slot directory.

These measurements describe one local run. Synchronous monitoring and
admission can still occupy Control before a departure is recorded. Repeated
departures can defer other monitors. Client-row convergence, durable
retirement, hard-death recovery, macOS, relays, and installed artifacts
remain outside this qualification.
