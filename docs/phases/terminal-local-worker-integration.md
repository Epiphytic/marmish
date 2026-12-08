# Local tmux attachment on the integration branch

Beads marmish-dwt.1. Port the local worker from b9c537c to the reviewed
grant commit 525a8d2. Port four terminal_backend files and the complete
terminal_local_tmux test file, including its preceding standalone proof
helpers. The worker files compile against existing std, libc, native Error,
native_layout::resolve, validate_executable_layout, and the already public
marmish_engine::validate_executable_ancestor. The fixture uses existing
tempfile, libc, Cargo's marmish/marmishd executable paths and the existing
engine path policy. The source comparison shows no changes to native_layout
or the marmishd binary entry point between the historical and current bases.
No Cargo or feature edits. Do not import the historical config, parser,
or workflow hunks. Add only the exact early main dispatch below and the
doc-hidden checked backend export. This slice has no network, room,
admission, terminal grant effect, tmux server creation or cross-user login.

The initial Agy design approval was
`ca4fb1c7-fdff-4b2b-9853-25f49809213d`. The follow-up approval
`2f666040-fc27-4e84-b5f2-aa48bb969448` added tmux's no-start flag and the
stale socket check. tmux 3.2 documents that `attach-session` may start a
server and that global `-N` forbids it. The client skips the lock, unlink,
and startup steps after a failed socket connect with that flag. See the
[tmux 3.2 manual](https://github.com/tmux/tmux/blob/3.2/tmux.1) and
[tmux 3.2 client source](https://github.com/tmux/tmux/blob/3.2/client.c).

## Entrypoint and trust

- Match argv[1] exactly as the OS string `_terminal-worker`, regardless of
  how many later arguments exist. The client exits 125 without stdout or
  stderr. The daemon enters worker_entry with argv[2..] before normal
  parsing after the existing process-limit bootstrap. The worker requires
  exactly three arguments: absolute canonical tmux path, absolute canonical
  socket path, and a UTF-8 session name. No trust in argv[0]. The worker
  checks current_exe through native_layout::resolve and requires a canonical
  marmishd basename. Alias grammar requires an initial ASCII letter, so
  the underscore token cannot be an alias. Copy and Keychain dispatch,
  process limits, normal help and public policy use their existing paths.
- Caller and worker each require nonzero equal real/effective UID and
  real/effective GID, checking saved IDs on Linux and rejecting issetugid()
  on macOS. Launch is already under that same unprivileged account. The
  historical path boundary accepts root or executing UID owners on every
  tmux component, a root nonwritable slash, at most 16 symlinks, and refuses
  group/world writes and set-ID bits on resolved entries. The target must
  be a regular executable. No other-user replaceable ancestors are allowed.
  The socket path is canonical, <=103 bytes, an owned Unix socket inside
  an exactly 0700 owned directory. Outer ancestors must satisfy the current
  engine validator. Path checks repeat in the worker before exec. This is a
  same-account pathname model. It cannot defend against changes by the
  already-trusted local UID or root between validation and use. Remote
  requests and user-supplied socket paths remain outside this worker slice.
- The 1–64-byte session alphabet is ASCII alphanumeric, underscore, hyphen.
  Its value is appended to `=` in a single fixed compare argument to prevent
  option insertion, partial or patterned target matching. Exact argv is
  `tmux -u -N -S SOCKET -f /dev/null attach-session -E -t =SESSION`. The
  global `-N` prevents starting a daemon when the checked socket is stale.
  Reject unsupported flags without retrying or starting a session. Clear
  environment, then set PATH=/usr/bin:/bin,
  HOME and USER from bounded getpwuid_r lookup, TERM=xterm-256color,
  and LC_ALL=C.UTF-8 on Linux or en_US.UTF-8 on macOS.

## PTY, status and ownership

- Linux opens the slave via TIOCGPTPEER. Darwin uses TIOCPTYGNAME with
  lstat, then O_NOFOLLOW and fstat identity checks for character device,
  uid, mode, dev, ino and rdev. Master is CLOEXEC and nonblocking, with
  checked nonzero winsize. Worker gets the slave on 0, write-only anonymous
  status pipe on 1, and /dev/null on 2. Recheck descriptors and ownership,
  reset signal mask and inherited dispositions, duplicate the status writer
  with CLOEXEC, and close all descriptors above 2 except the duplicate.
  Linux tries close_range then exact /proc/self/fd inventory. Darwin uses
  exact /dev/fd inventory. The enumeration descriptor closes independently.
  Refuse if required descriptors cannot be accounted for. Then map slave
  to 0–2, take setsid and TIOCSCTTY, and issue fixed ordered one-byte
  session-owned (1) then exec-ready (2) status. Failures are one-byte
  3 or 4 stages and immediate _exit(125). Pipe reader accepts at most
  the two success bytes followed by EOF. Extra bytes, wrong order,
  missing EOF or timeout refuse. Normal close-on-exec yields EOF after
  both markers. Darwin pipe creation has a brief pre-CLOEXEC window,
  which can delay EOF and cause bounded refusal. It carries no PTY data.
- Status timeout is three seconds. After ordered status and EOF, use
  a separate 50 ms startup survival window, with waitid WNOWAIT polling
  without reaping the leader. A waitable child within the window fails
  startup. Later exit is reported as ChildExited. Rendering is established
  by the fixture and is separate from status success.
- The owner keeps the original launched unreaped Child, not a PID from
  external data. Signal only that child before the session marker. Group
  signaling after it requires confirmed session and group identity for the
  child, then the owner reserves the leader PID until final reaping. Send
  SIGTERM, at least 50 ms grace before SIGKILL, and return Pending when
  caller's shutdown deadline elapses while still retaining cleanup
  ownership. Drop is nonblocking and uses the dedicated bounded reaper
  reserved before spawn. Attachment-local generation is an initially
  positive u64. Supersede only with a strictly larger generation. Each
  write and resize checks equality immediately before its syscall under
  the same mutable borrow, including retries after a partial write. This
  generation has no remote authority in this slice.

## Validation and publication

Run the historical five core backend library cases and two core binary
cases. Add focused fixture checks for missing and prefix-only targets
against the existing private server, unchanged server and session count,
invalid token arity, option-like session inputs, foreign-owner and unsafe
path policy, and private copy/Keychain routing where not already covered.
Use fake ID tuples or the uid argument to the path validator to exercise
foreign ownership without requiring a privileged runner. Verify process
limits entry point remains byte unchanged and run the existing process
limit tests. The Linux inherited-descriptor fixture, exact high descriptor
inventory case, and Darwin-compatible cases do not signal a foreign PID.

Repeat the ignored terminal_native_backend_tmux test three times on Linux
AMD64 with /usr/bin/tmux after trust validation. The existing fixture
creates its owner-only root, starts tmux in the foreground with
-f /dev/null and a private socket, gates on pane readiness, uses a private
test pane, bounded poll and reaps its process even on panic. Assert
missing and prefix-only attach failures change neither sessions nor the
server, exactly identify the same pane across detach/reattach, compare
the UTF-8 marker and exact input, observe resize, interruption, hangup
and reaped exit. For a disconnected socket in a separate owner-only
directory, verify unchanged inode identity and directory inventory,
connection refusal before and after, and a bounded launcher refusal.
At least 30 paced key-to-echo samples per repeat, with
existing four-second marker and shutdown limits. Record p50/p95,
first render, detach and reattach. Three clean repeats and no fixture
process or socket leaks pass the local gate. No broad performance
guarantee follows from the local bound.

Run scoped Rustfmt, strict native all-target Clippy, relevant entrypoint
checks and staged ontology update/check. Review the exact staged
integration with Agy and store sanitized validation and review records
under docs/validation and docs/reviews. Update docs/agent-spec.md with
implemented limits, and commit and verify the increment on GitHub and
Radicle. This review gates only the local worker increment. The ticket
marmish-dwt.1 remains open until its later authenticated usable attachment
matches approved scope. Same-source installed ARM64 Linux and macOS
qualification remains tracked by marmish-dwt.1.5. No hosted Actions or
other workflow changes in this increment.
