# Marmish Linux reference cleanup snapshot

Beads `marmish-ejp`. Design prepared on `bfd96756d475f83fffc6fe5fd81f7ae69d99f2f2`
and implemented from `612a05d`. Independent agy design review approved in session
`aece9c65-a27e-44ba-a208-c68ae3b61498`.

## Evidence and scope

The Beads comment records 2/32 failures of the exact
`test_engine_cleanup_callback_requires_both_positive_proofs` on archived
`788d05d` and 2/80 with bounded observation. The observed callback failures
were in the final `_native_cleanup` scan. Controlled churn of owned short-lived
`/bin/true` children encountered a live same-UID /proc environment read denial
for an identity outside the initial unreadable set. That explains a credible
transient refusal path. The earlier real compiler fixture ended once at
`cleanup_native` with seven null checks and passed all seven on unchanged
retry. Its precise original process state is unknown.

The change belongs in `tools/marmish_installed_state.py` and the adjacent
`tools/test_marmish_installed_state.py`. These support the optional Python
reference and installed-test fixture. Rust command lifecycle, daemon and
installer execution, macOS behavior, permissions and cleanup report formats
stay unchanged. `_snapshot_unreadable` remains the one-time baseline.
The design uses ordinary unprivileged /proc reads and leaves its ownership
requirements in force.

## Linux scan

- In `_linux_scan`, capture the exact same-UID process identity (PID, boot ID
  and start time via existing `process_identity`) before an environment read
  whose outcome may trigger retry. Preserve the existing immutable-identity
  and executable/argv authentication after finding a marker. Apply the
  initial unreadable allowance only when the candidate still has the same
  identity and that exact identity was in the original state snapshot. Never
  append candidates to that snapshot or infer membership from start time.
- After a fresh environment access denial, re-observe only that entry. At
  most two extra observations may occur per candidate, paced by 5 ms when
  available within a single 25 ms monotonic retry allowance for the entire
  scan. Do not extend the deadline after another denial or retry unrelated
  permission errors. Recheck ownership and exact identity across a successful
  retry read before using its bytes. Process the bytes through the existing
  marker and authentication branches. An ordinary readable unmarked
  environment is handled identically to the current successful-read path.
- A vanished PID or zombie of the exact identity is an exit observation.
  A live replacement, a changed UID, identity that cannot be verified,
  persistent unreadability, malformed or over-limit data, and any other
  unrelated read failure continue to refuse cleanup. Distinguish confirmed
  disappearance from a missing individual proc entry where the numeric PID
  still exists. A live replacement does not become a proof for its predecessor
  or a candidate for signalling. Ensure the existing broad disappeared-process
  handling cannot turn a retry's asserted identity mismatch into success.
- Keep process-count and read-size bounds, compiler leader identity plus
  process-group/session fences, authenticated marker membership, pidfd
  signalling, both existing empty scans and final frontend/runtime/uninstall
  proofs. A retry cannot mark a process owned, change signal targets or call
  cleanup complete outside the normal proof. Export sanitized outcome counts
  and closed classifications in validation evidence, with no process IDs,
  command lines, environment contents, paths or raw OS exceptions.

## Verification and exit criteria

Use deterministic mocked /proc observations for first denial then unchanged
readable unmarked, first denial then authenticated marker following the same
verification path, definite disappearance, same-identity zombie, stable
persistent denial, readable recovery with replacement or owner change, and
inability to verify the identity. Assert exact retry and aggregate timing caps
with an injected clock, preserve the exact preexisting-unreadable test, and
assert that ambiguous cases never signal, uninstall or remove state.
Keep compiler group/leader proof tests, including attempted group escape.
Strengthen the named callback test to prove the first callback actually ran,
the state is retained when either positive proof is absent, and only the valid
callback completes cleanup.

Run the installed-state module and repeated exact callback tests from an
isolated Linux fixture. Use owned and reaped short-lived children for a bounded
churn run if useful. Repeat the real compiler fetch/offline warmup and native
cleanup from the existing disposable installed-reference workflow, with fresh
owned state and a preverified local toolchain/cache where available. Check
source and ownership marker removal and every positive cleanup proof. A
synthetic compiler run provides deterministic fencing coverage. Record any
missing toolchain, cache or persistent live denial directly if it prevents
the real compiler check from completing. Report the exact commands, sample
counts and proof results. Compare with the recorded historical failures
without treating passing repetitions as proof that every host race is fixed.
