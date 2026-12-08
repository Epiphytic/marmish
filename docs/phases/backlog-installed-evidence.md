# Installed command qualification fixes

Design for `marmish-yc6` and `marmish-8ka.5.6`, based on `788d05d`.
Both checkpoints were independently approved by `agy` in session
`ebdb5964-4b10-4ae2-8fc6-4d416d60d75b`. Each increment can be
validated and committed independently.

## Finite matrix report publication

`crates/marmish-native/src/installed_matrix.rs` currently writes
`matrix-rollup.json` before rendering and writing `matrix-rollup.md`.
`installed_records::write_raw` can also return an error after creating the final
hard link. Either failure can leave a visible success JSON in an artifact from
a failed rollup. `.github/workflows/v02-installed.yml` uploads the
`matrix-rollup.*` files even when the rollup step fails.

Use the report publication sequence already proven in
`crates/marmish-native/src/installed_streaming.rs`. Bind the report to the
validated finite-matrix context and validate the complete set of role,
candidate, and cleanup records before preparing both reports in memory.
Require an empty, owned output directory before writing the report. Publish the
Markdown first and the JSON success record last using the existing immutable
record writer. Describe the Markdown as a summary whose interpretation depends
on the JSON and the absence of a failure marker.

On an error after trustworthy context validation, attempt to publish the
immutable `matrix-rollup.failure.json` with the finite matrix scope,
context digest, source revision, bounded failure category and failed status.
This marker takes precedence over success reports. Preserve the original
exit failure even if the marker write also fails. The workflow's failed
rollup step remains authoritative when storage prevents a marker from being
written. An invalid or untrusted context produces a failing exit with no
context-bound artifact. Preserve preexisting files and never overwrite a
published record. A rerun that needs fresh evidence uses a new output
directory.

Keep successful report filenames, success schema and cohort validation
compatible with existing tooling. Check all artifact readers and the release
gate before implementation. The existing upload pattern already includes
the marker. Any reader that independently makes a qualification decision
from artifacts must honor marker precedence and the workflow conclusion.

Accept this increment when the existing complete and malformed record tests
still pass, a complete fixture emits two reports with all nine directed
results, and injected errors cover:

- Markdown failure before publication, which cannot leave success JSON.
- Failure before publishing the second report, which produces a failed exit
  and a failure marker with no success JSON.
- Post-link JSON fsync failure, which produces a failed exit and an
  authoritative marker while preserving the immutable JSON bytes.
- Context and validation failures, preexisting output files and an existing
  marker, with the expected bounded outcome and unchanged preexisting bytes.

Reuse the installed records publication fault hook and the existing finite
rollup fixture. When the data needed for marker publication is unavailable,
test the failed exit explicitly. Test the upload pattern and keep production
workflows and record formats unchanged wherever the existing contract
already handles the marker.

## Installed profile socket resolution

The native daemon derives its local IPC endpoint from the profile ID in
`profiles/<name>/profile.json`, the effective UID and the child `TMPDIR`.
`installed_process::command` clears the child environment and sets this
temporary directory from its explicit `Environment`.
`installed_autoexit::socket` validates and derives the path with the existing
Unix socket length bound. The installed benchmark and streaming scenarios
already use this resolver. The finite matrix, policy, recovery and managed
version lifecycle still supply generated socket paths to
`installed_matrix::Daemon::start` and then poll those endpoints.

Use the existing resolver in the shared daemon startup path. Resolve or
validate the server and client endpoints after their profiles have been
prepared and before starting the pair. Reject pair collisions before either
process starts. Derive the socket using the same explicit child environment
on each start and restart. Pass the resolved endpoint stored by the daemon
handle to readiness, command submission, recovery, stop and cleanup checks.
Both `installed_matrix.rs` and `installed_recovery.rs` also construct a
separate client endpoint directly. Replace those direct expressions with the
endpoint from the associated daemon so post-activation traffic uses the same
socket.

Audit `installed_policy.rs` and `installed_version_lifecycle.rs` for all
start and restart paths, including policy probes and deliberately rejected
lifecycle operations. Keep probe ownership, expected refusal evidence and
version-selection checks intact. Remove temporary socket-directory creation
and cleanup only where the call-site audit confirms those directories solely
held decoy paths. If an operation requires a socket to be absent, check
absence at the resolved runtime path. The runtime owns its own profile socket
directory and lock. Preserve the existing engine and process cleanup proof.
Do not clean up a socket based on input from a CLI argument, or substitute
the parent's temporary directory for the child's environment.

Accept the local implementation with the existing real-profile socket
regression and coverage for the affected shared startup path. The child and
parent temporary directories must differ. Verify authenticated status at the
profile-derived path, rejection of a decoy path, fail-closed handling of an
invalid profile or oversized socket path, and the restart path. Keep the
already correct auto-exit, benchmark and streaming cases as regressions.

Accept installed qualification after bounded testing with candidate binaries
at the exact source revision, disposable profiles and explicit relays.
Record finite command, policy, auto-exit, recovery and managed lifecycle
results separately, including actual IPC readiness, final command or refusal
result and cleanup evidence. Coordinate shared runner capacity before live
cross-platform jobs. Local coverage can support code review before the
installed evidence is available. Mark unexecuted cohorts accordingly.

## Integration checks

Run targeted installed-checks tests, including the finite rollup publication
and shared socket tests, followed by affected installed runner and coordinator
tests. Regenerate the ontology and check the exact staged tree for each
increment. Keep the respective Beads tickets open until their acceptance
evidence is available and independently reviewed.
