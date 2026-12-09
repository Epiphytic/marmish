# Private Linux terminal owner cleanup

This is the initial cleanup and registry-ordering increment of the
[terminal owner recovery design](../phases/terminal-owner-recovery.md).
The source base is `b46adb2aff29f981b42c58673911dd31ace4e863`.
Qualification used unprivileged Linux AMD64 with tmux 3.4, disposable local
profiles and the same-source daemon and worker. The owner is compiled only
into Linux test builds.

The owner reserves charges for at most eight attachments and one native
probe. It retains child handles through deferred reap, keeps uncertain
departures charged and retains pending quarantine updates across database retries. The keeper closes SQLCipher before unlocking
the profile. During startup, the constructor can return a typed Pending when
its observation window expires and the keeper still holds the lease.
A completed initialization failure arrives only after cleanup and unlock.
A running owner continues to hold the database and lease after Ready.

## Coverage

- The deterministic reap test distinguishes a transient I/O failure, a
  pending child and loss of wait ownership. After loss it suppresses every
  subsequent wait or signal attempt. This injects the error at the typed
  boundary and does not make another thread reap a real process.
- A real worker cancelled after its handshake returns Stale. Its contender
  sees Busy while reap is paused, and can reattach after a verified departure.
- An injected full installation queue rejects a second real worker. The
  rejected slot stays Busy without another launch, and an already attached
  slot completes a PTY round trip while cleanup is parked. A contender for
  the profile remains locked out through a pending Stop. A fresh owner
  reattaches to the rejected slot after cleanup.
- A real native probe is reserved before its output is consumed. The failure
  and unwind fixtures force an output-path failure, verify that a second
  native probe cannot launch over the reservation, and prove that the
  constructor waits through probe reap and a pause at registry close. A
  contender stays locked out while close is parked and acquires on its first
  attempt immediately after the failure reply. The constructor timeout case
  separately observes Pending and the same retained lease.
- The close fixtures park at the boundary before the real SQLite close.
  They exercise the ordering against the real profile lease. The persistent
  SQLite-close and quarantine-write error branches have no on-disk failure
  injection in this increment.

Departure inventory still runs to completion on Control. Client-row
convergence, private registry format 2, durable retirement and hard-death
qualification remain subsequent increments. This run used no relays,
installed artifacts or production activation.

## Results

| Locked, offline qualification | Result |
| --- | --- |
| Native library `terminal_backend` | 9 passed |
| Native library `terminal_backend -- --ignored --test-threads=1` | 10 passed in 62.10 s |
| Native library `command_config` | 21 passed |
| Native library `identity::tests` | 22 passed |
| Native integration `terminal_local_tmux` | 2 passed |
| Native integration `terminal_local_tmux terminal_native_backend_tmux -- --ignored --exact` | 1 passed |
| Native Clippy `--all-targets -- -D warnings`, default and `installed-checks` | Both passed |
| Scoped rustfmt, staged whitespace and ontology checks | Passed |

The local owner round trip used 30 samples. First attach took 77.73 ms,
first prompt echo 2.34 ms, verified detach 70.45 ms, warm reattach
70.94 ms and Stop with intentionally delayed cleanup 181.19 ms.
Echo latency was 2.12 ms at p50 and 2.15 ms at p95. These observations
describe a single local run on a shared host. Recovery retry timing
requires the later inventory increment.

The ordinary native daemon and worker binaries expose no private owner,
pending-result or retirement-ledger symbols under `nm -C --defined-only`.
The dependency-map review identified the existing ordinary worker tmux
integration, which passed locally. Its quality-delta advisory still reports
increased recovery branching and test length, repeated mutex access patterns
and recent edits to the shared wait helpers. The reported dead recovery
entry executes through the constructor callback.
