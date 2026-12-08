# Private existing-session terminal owner qualification

The candidate is based on `50c79b128e98f69df6425003dd149fb6e0ebc9a7` and implements the private
Linux existing-session path from [the approved design](../phases/terminal-owner-integration.md),
blob `ced44c63d4a9ea868653cf21d2a3268dbb57b702`. The owner, registry, fixture,
and adapters compile only into Linux tests. The ordinary `marmishd` executable
supplies the checked native attachment worker. Symbol inspection before
stripping found no existing-session owner, fixture server, or terminal grant
test accessor in either normal binary.

A nonroot Linux AMD64 host ran Rust 1.97.1 and tmux 3.4. Each native case used a
new disposable profile, generated identities, and test-owned tmux servers.
No public relay was used. Five focused cases passed in a concurrent run
and in three serial repeats on historical staged tree
`356d3a994fa28af9526dad17ee77b3cc510f8987`. They exercised SQLCipher registry scope and
wrong-key/schema refusals, existing/default selection, zero-spawn Missing and
Busy, real PTY resize and output, both contender positions, partially applied
input followed by retirement, stale claims after restart, late cancellation
after a real worker handshake, delayed cleanup retaining the profile lease,
quarantine on marker and socket changes, persisted-grant removal and regrant,
and recovery of a witnessed pane alongside unproved preparations.

The seven backend and 21 command configuration unit tests passed. The
identity filter passed all 22 tests serially. Its concurrent run passed 21
and returned `ETXTBSY` from the existing native helper fixture. Both ordinary
local tmux integration tests passed. The two opt-in tests, `local_tmux_attachment`
and `terminal_native_backend_tmux`, also passed when selected individually by
exact name. A bulk `--ignored` invocation additionally ran the two subprocess
fixture entry points directly, which failed because their fixture inputs were
absent. Scoped rustfmt, locked Clippy across all native targets with warnings
denied under both default and `installed-checks` features, and the ordinary
binary build passed. Workspace-wide rustfmt also reported existing formatting
differences in three files outside this candidate. No owner fixture tmux
servers remained after the test runs.

## Ready and installation fence

The I/O actor holds the Stop turn and then the source fence while checking
authority, worker liveness and deadline, registering worker custody and sending
Ready over the single-use buffered reply. If delivery fails, it removes the
worker from the active map and keeps it in the retirement path until the child
reaps and tmux confirms departure. The original staged tree sent Ready before
registration and could race source retirement or Stop after its liveness check.

Three native cases pause the I/O actor after the real worker handshake and
client inventory witness, directly before the installation turn. Source
retirement and Stop each returned stale without a Ready claim. Closing the
reply while the source was still live sent the worker through retained cleanup.
Retirement and lost replies kept a contender Busy until verified departure. Stop
retained the profile lease while reaping was paused. A fresh source or owner
reattached the same slot after each cleanup. The corrected tree passed all
eight focused cases concurrently in 21.23 seconds.

## Native timing

Each repeat ran 30 short commands and measured from local input submission
until the expected pane echo arrived through the worker's PTY. Attach includes
native validation and startup. Warm reattach starts after the previous worker
has reaped and tmux confirms its departure. First command echo begins after
initial attach. This is native local timing, with no relay hop or display render
in the measurement.

| Repeat | First attach (ms) | First command echo (ms) | Verified detach (ms) | Warm reattach (ms) | Echo p50 (ms) | Echo p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 71.04 | 2.25 | 100.58 | 69.63 | 2.08 | 2.13 |
| 2 | 76.94 | 2.18 | 100.65 | 76.48 | 2.10 | 2.13 |
| 3 | 76.95 | 2.23 | 100.77 | 77.42 | 2.09 | 2.10 |
| Corrected tree, concurrent | 78.01 | 2.28 | 100.57 | 73.97 | 2.11 | 2.13 |

## Open qualification and review

The recovery test reopens durable transition snapshots. A forced takeover of
child cleanup, exhaustive interrupted provisioning, attachment-budget
saturation, and every foreign-client and native failure stage still require
qualification. Initial display render was not benchmarked. The owner observes
topology changes in native inventory passes; the marker-change fixture
exercised active retirement without establishing a worst-case detection bound
under multiple contending slots. Full ordinary-command end-to-end behavior
also remains to be qualified against the corrected tree. See the
[independent code review](../reviews/terminal-owner-integration.md) for the
approved scope and remaining recovery work.
