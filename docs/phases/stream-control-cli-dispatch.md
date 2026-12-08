# Separate native stream control dispatch

Claude Sonnet 5.5 approved the design in Agy review
`bc7af1cd-4a65-4d27-a621-cf3ff5b3fdb2` for Beads `marmish-8zu`. Base commit
`7f28656753cea26999d3a00ac5b1d568f2c94442`. The copy front-end and stream
maintenance extractions have landed. This increment moves the contiguous
stream list, cancel and reconcile branches at the end of `cli::dispatch_stream`.
Ripwire identifies both the CLI and runtime as recent maintenance hotspots.
The three branches use the existing stream IPC operations without owning the
signal state needed to dispatch execution and copy.

## Move the existing branches

The shipped client enters `cli::main(false)` through
[`bin/marmish.rs`](../../crates/marmish-native/src/bin/marmish.rs#L1).
[`cli::run`](../../crates/marmish-native/src/cli.rs#L367) rejects daemon
stream actions and selects stream dispatch before finite command dispatch.
[`run_stream_command`](../../crates/marmish-native/src/cli.rs#L464) validates
the profile, registers any execution signals, loads config and obtains the
ready profile socket before calling `dispatch_stream`. The assembly API
uses the same family predicates, validation, signal handling, config load and
socket readiness through
[`assembly::commands`](../../crates/marmish-native/src/cli/assembly/commands.rs#L106).
Its [`stream` operation](../../crates/marmish-native/src/cli/assembly/commands.rs#L173)
calls the same dispatcher and
[`execute_stream_cancel`](../../crates/marmish-native/src/cli/assembly/commands.rs#L246)
selects the shared `Cancel` variant only when a stream ID was supplied.
Preserve both paths, including finite cancellation routing.

Create a private `cli/stream_control.rs` with
`dispatch(args: &Args, config: &CommandConfig, context: &Context, command:
Option<&FrontendCommand>) -> Result<u8>`. Keep the leading `Stream`, `Rsh`,
`Put`, `Get` and `CopyReceipts` branches in `dispatch_stream`. Forward the
remaining match value and borrowed context in a single catch-all arm. Move the
three tail arms and the existing `stream_operation` fallback into the new
module. Reuse `resolve_target`, `target_filter` and `stream_cli` through
private module paths. The moved bodies should differ only where the borrowed
context or module paths require it. No new options or public API are needed.

Preserve the following dispatch contract.

| Route | Behavior to preserve |
| --- | --- |
| `streams` | Uses `target_filter` and prints the JSON entries from local IPC with exit 0. A positional destination or global `-u` resolves the account. An omitted destination and user yield no filter, except that explicit `--relay` or `--srv` produces `conflicting_destination`. |
| `cancel --stream ID [DESTINATION]` | A supplied destination or global user goes through `resolve_target` before reading or parsing the ID, using the resolved account and relay list. The unselected route calls `target_filter` before reading the ID and preserves configured relay order. The remote operation looks up the client entry before sending cancellation and uses the selected relay list without changing its contents. |
| `cancel --stream ID --local` | Uses the same selector validation and order. Forwards `local` unchanged. `stream_cli` sends `AdminCancel` and polls the local unfiltered list for confirmed server terminal state. |
| `stream-reconcile ID --acknowledge-possible-live` | Preserves ID validation, forwards the acknowledgement, and uses the existing local `AdminReconcile` request, success diagnostic and status. |
| Unrecognized internal dispatch | Preserves `Error::Invalid("stream_operation")`. Native daemon and finite-command routing continue to reject or handle their respective commands before entering this dispatcher. |

Keep the signal guard lifetime in the parent. Do not change the daemon,
socket readiness, authenticated target selection, IPC or peer wire format,
execution admission, journal, retry, cancellation confirmation, timeouts or
persistence. Typed launch preparation and owner-side request projection are
separate increments. Oddlang qualification stays on hold.

## Validation and exit criteria

Use the private Unix socket patterns in
[`command_socket_waits_for_existing_activation_without_autostart`](../../crates/marmish-native/src/cli.rs#L1500)
and existing `stream_cli` tests. Use finite request scripts, a short outer
deadline, a synthetic account, and a disposable profile. Reject unexpected
frames and inspect queued connections after a call returns. No public relay
or DNS traffic is needed for these tests.

- Run the same `cancel --stream malformed missing-alias` arguments through
  `cli::run` and the public assembly preparation and
  `execute_stream_cancel` handler. Assert the exact underlying
  `Error::Invalid("unknown_alias")` before assembly maps it to the CLI exit
  status. A test scoped within `cli::assembly` can inspect the internal
  outcome without adding a public accessor. Both paths must issue exactly
  one readiness `Status` and zero stream requests. Also run the existing
  assembly disjointness test for `cancel --latest` and check daemon rejection
  before opening a profile.
- Exercise the shared dispatcher with parsed arguments for the remaining
  branches. A positional destination and a global `-u` with an unknown alias
  and malformed ID must each return `unknown_alias`. Relay or SRV overrides
  without a destination must return `conflicting_destination` before malformed
  cancel ID validation. A malformed `--local` ID and a malformed reconcile ID
  with its acknowledgement flag must each return the existing ID error
  without sending `AdminCancel`, `AdminReconcile`, or any other stream request.
  Add a private direct fallback test with an unrelated parsed variant, expecting
  `stream_operation` and no socket connection. The original matching and
  error sequence is visible in
  [`cli::dispatch_stream`](../../crates/marmish-native/src/cli.rs#L587),
  [`target_filter`](../../crates/marmish-native/src/cli.rs#L808), and
  [`stream_cli::cancel_selected`](../../crates/marmish-native/src/stream_cli.rs#L661).
- Check that bare `streams` sends an unfiltered list request while an explicit
  npub and global `-u` each send the expected hex filter. Use the shipped
  binary and a local socket for at least the unfiltered success case to
  assert exit 0 and exact stdout `[]` followed by LF. Successful local
  cancellation must send the exact `AdminCancel` stream ID, then list without
  a filter and consume a terminal server entry. Reconcile must send the exact
  ID and acknowledgement and return success.
- For outgoing cancellation, have the fixture return a real retained client
  entry. Check the subsequent `StreamLocalRequest::Frame` carries the
  expected decoded `Cancel` binding and exact relay vector. Use a profile
  containing two relays written in reverse lexical order, then test
  configured selection and explicit `--relay` overrides against the same
  canonical vector. A successful exchange must have the same confirmation
  and exit behavior as the original. These assertions protect relay behavior:
  [`command_target::finalize`](../../crates/marmish-native/src/command_target.rs#L235)
  enforces equality with the configured canonical vector, and
  [`RelayPolicy::parse`](../../crates/marmish-native/src/transport.rs#L117)
  sorts and deduplicates URL inputs. For `--srv`, assert reverse-order
  inputs parse to canonical owner order and the existing local DNS fixture
  and record tests produce the canonical URL vector after DNS. Combine
  these with the exact frame-vector assertion at the shared downstream
  path. The public `--srv` path uses the OS resolver, so keep DNS ordering
  coverage at its existing fixture boundary. Input order is not part of the
  base contract.
- Run native CLI, stream CLI, command-target and command-SRV tests. Review
  the diff to verify the leading execution and copy arms are unchanged.
  Run format, scoped native Clippy and `ripwire . --quality-delta` with the
  final intended tree staged and the stated base as HEAD. Refresh and verify
  the code ontology against that staged tree, including new source and test
  files. Record checks, limits, and any worsened metrics with their scope.
- Obtain independent design approval before editing source. The completed
  review should compare the moved branches against the base and check the
  tested request sequences, byte output, error precedence and unchanged
  execution and copy preparation.
