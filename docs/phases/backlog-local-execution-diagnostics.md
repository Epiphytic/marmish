# Local execution and daemon startup diagnostics

Design draft against `origin/master` at `2e12f8e`. The two Beads tickets
are independent checkpoints. Each needs its own implementation, targeted
validation on Linux and macOS, and completed-code review after design
approval. The first independent design review requested clarification of
descriptor ownership, EOF handling, and launch error compatibility. Agy approved the revised design for both checkpoints in session
`8d9a7886-0f02-44d1-8bfb-fa06d6a4fe24`.

## Executable and working directory errors · marmish-wyl

[Engine admission](../../crates/marmish-engine/src/lib.rs) checks the
authorized owner, request syntax, and applicable restrictions before
rechecking the executable's canonical path. In
[`inspect_canonical_exec`](../../crates/marmish-engine/src/policy.rs),
malformed input and every filesystem failure currently become the same
outcome. Distinguish malformed input from the finite error classification
of a failed `canonicalize` call. Reuse the filesystem mapping in
[`resolve.rs`](../../crates/marmish-engine/src/resolve.rs) for that call.
A missing path or component maps to `ExecutableMissing`, a permissions
error to `FilesystemPermission`, a loop to `SymlinkLoop`, and other
filesystem errors to `FilesystemIo`. Malformed and noncanonical paths
still fail with `InvalidRequest`. A canonical path that differs from the
admitted path must still be refused.

Keep the authorization order, policy matching on canonical and invoked
paths, the original byte-valued arguments, and the request or wire schema.
The native client supplies argv and the daemon resolves it. Public engine
callers may construct `ResolvedExec`; basename equality between
`invoked_path` and `argv[0]` is not an invariant for every supported
relative path, search path, symlink, or explicit argv0. Keep this
diagnostic phase scoped to the current validation contract. If review
identifies a separate consistency invariant, specify its supported inputs
and callers separately.

Use the current
[`execution_refusal`](../../crates/marmish-native/src/command_engine.rs)
mapping and durable refusal flow. Existing invocations are observed and
their facts replayed before any new filesystem inspection. Preserve
`path_search_exhausted` for failed PATH lookup. A worker rechecking an
already admitted executable still reports `ExecutableChanged` when the
canonical path has been replaced. No path or raw OS error text goes on
the wire.

In [`launcher.rs`](../../crates/marmish-engine/src/launcher.rs), replace
the worker's boolean working-directory check with a typed result. A
missing or non-directory cwd produces `InvalidWorkingDirectory`. An
explicit cwd inspection failing with `EACCES` or `EPERM` produces
`FilesystemPermission`. Other cwd inspection failures retain the generic
startup category. Inspect whether the subsequent `local_account` call
repeats that check. If it does, share the typed inspection or pass the
checked cwd through the worker's account construction so it cannot
collapse a definite cwd diagnosis into `InvalidPolicy`. Keep identity,
environment and permission checks intact.

Preserve the existing spawn mapping. `EACCES` or `EPERM` denotes startup
filesystem permissions. `ENOENT` or `ENOTDIR` can reflect an executable,
interpreter, loader, or working directory and keeps the existing combined
client message. `ENOEXEC` and Darwin `EBADARCH` denote executable format.
`EAGAIN`, `ENOMEM`, `EMFILE`, `ENFILE`, and `ETXTBSY` denote resource
unavailability. Other errors retain the generic startup category. The
wire codes and CLI text in
[`command_cli.rs`](../../crates/marmish-native/src/command_cli.rs) stay
compatible.

### Validation

- Use a private directory and absolute canonical executable. Resolve the
  request, remove the executable, and invoke the next admission step with
  the same resolved request. Assert `ExecutableMissing`, the exact
  current wire code/detail, and the client rendering. Drive that
  sequence directly, without scheduling a race or adding sleeps.
- Replace the resolved executable with a symlink to a second executable
  before rechecking it. Assert refusal and no execution, and run the
  existing worker fixture that asserts `ExecutableChanged`. Check that
  a policy denial still takes precedence over the recheck and that
  malformed paths and PATH exhaustion keep their current diagnostics.
- Replay an existing command or refusal after changing the filesystem.
  Assert the stored result and no second launch. Run a successful
  allowed PATH command to verify normal resolution and argv handling.
- Cover a removed cwd, a regular file used as cwd, and denied traversal
  of a parent directory under an unprivileged test UID. Confirm the
  fixture's expected errno before invoking the worker. Restore
  permissions on cleanup. If a privileged runner cannot exercise
  denied traversal, run that case as an unprivileged user and record
  where it ran. Keep existing invalid-executable and missing-interpreter
  fixtures passing.
- Run focused `marmish-engine` admission and worker tests and
  `marmish-native` command engine and CLI tests on Linux and macOS.
  Exercise finite, streaming, and copy paths if they reach a modified
  shared caller, using the existing transport fixtures. Separate
  directly verified code/detail values from any exercised CLI output.

## Background daemon startup · marmish-e25

### Inherited descriptors

Keep descriptor cleanup inside
[`StartupReporter::take_from_env`](../../crates/marmish-native/src/daemon_launch.rs),
in the result of a successful exec at the single-threaded daemon
entrypoint. It follows socket and peer validation and setting
`FD_CLOEXEC` on descriptor 3, and precedes Tokio or provider access.
Keep `Command::pre_exec` limited to the existing session and channel
setup. Closing the range there can close the private exec-error pipe
that Rust's `Command` uses to report a failed exec to the parent.

- Linux uses `close_range(4, UINT_MAX, 0)` in the daemon entrypoint.
  If the operation is unavailable or filtered (`ENOSYS`, `EINVAL`, or
  `EPERM` with these fixed arguments), enumerate numeric descriptors
  through `/proc/self/fd`. Collect the snapshot and drop the directory
  iterator before closing enumerated descriptors. Other range-close
  failures fail startup.
- macOS uses the existing libc binding for
  `proc_pidinfo(getpid(), PROC_PIDLISTFDS, ...)` and its
  `proc_fdinfo` record type in that same post-exec entrypoint. Require
  a valid whole-record byte count. Retry with a larger buffer if the
  returned count fills it. Bound buffer growth and attempts. A failed,
  malformed, or possibly truncated snapshot fails startup.
- Both enumerators close all observed descriptors above 3 with bounded
  allocation and work proportional to the number of observed descriptors.
  Accept `EBADF` for an already-closed descriptor, including the Linux
  enumeration directory. Check any ambiguous close result before
  claiming success. Preserve descriptors 0 through 3 and the validated
  channel's close-on-exec bit. Do not use the current or maximum resource
  limit as proof that all open descriptors have been examined.

### Startup EOF

In `await_startup`, use the existing error kinds from `read_before`.
Apply the short status wait only to `UnexpectedEof` before the first
frame byte. Poll the existing owned `Child` with `try_wait` immediately
and at short intervals, bounded by the earlier of the current startup
deadline and 100 ms after EOF. A child that becomes waitable supplies
its exit code or signal through the existing early-exit formatter.
Otherwise return the existing generic startup-unavailable error and
let `OwnedChild` perform its existing bounded termination and reap.
Read timeout and other read errors keep their existing path without an
added wait. Buffered explicit failure frames, malformed frames, ready
and acknowledgement, and cleanup ownership stay in their existing paths.

### Validation

- Extend the existing launcher subprocess fixture. In a subprocess
  isolated from the test harness, duplicate a disposable descriptor to a
  known available high number and lower the soft limit below it. Prove
  the descriptor is still open before invoking startup cleanup. Assert
  it is closed afterward, stdio and descriptor 3 still work, descriptor
  3 has `FD_CLOEXEC`, and the readiness exchange succeeds. Keep the
  inherited value within the original platform limits. Test the
  Linux enumeration path explicitly even when range-close is available,
  and exercise bounded macOS enumeration growth with a small initial
  capacity. Record a startup-cleanup measurement with a high soft
  limit and few open descriptors on each platform. Avoid a tight
  wall-clock assertion in CI.
- Require the existing spawn call to return the actual errno for an
  executable that fails to exec. This verifies the Rust exec-error pipe
  survives until exec.
- Extend the launcher fixture with EOF followed by a known nonzero
  exit. To force the ordering, close the startup channel and hold the
  owned child behind a separate test handshake, release it after the
  parent's first live status observation, then assert the exact early
  exit diagnostic. Exercise the wait policy with controlled time/status
  for the deadline edge and allow scheduler margin for process fixtures.
- Run EOF with the fixture child deliberately kept alive and a remaining
  startup budget shorter than the EOF cap. Assert the generic error and
  owned-child reap. Keep the buffered explicit failure, ready/ACK,
  malformed-frame, read-timeout, and unrelated-child fixtures passing.
- Run the focused `marmish-native` daemon-launch tests on Linux and
  macOS. Record OS/architecture, descriptor numbers and active limits,
  process results, and measurement conditions in validation evidence.
