# Installed uninstall integration

Beads: `marmish-icn`. Extend the installed-package uninstall check on PR #12.

The operator supplies the candidate bootstrap and its matching asset directory.
Use the real offline bootstrap and installed launchers for both file-backed and
native-provider cases. Retain optional published predecessor and Linux restart
coverage. Default Linux coverage uses private D-Bus and GNOME Secret Service
with isolated HOME, XDG and control socket. Require its prerequisites to pass
the default test. Keep a separately labelled file-only mode.

On macOS reuse the existing provider qualification supervisor and macOS Keychain
fixture. The provider phase runs inside a fresh disabled local account with a
real, disposable default keychain. Require noninteractive sudo and the existing
system Python discovery. Serialize disposable account allocation and cleanup
across sessions for this entry point, using the existing account mechanism and
an authenticated local OS lock if necessary. Avoid modifying the invoking
account's default or search list. Stage only known test entry points, dependencies
and verified package inputs. Reuse exact existing Keychain listing/locked
capability checks. Put all file fixtures below private test roots, use short
paths for local sockets, and establish owned process, provider and account
cleanup on pass, ordinary failure, TERM and INT. Report incomplete cleanup as a
failure. Document SIGKILL/host loss and platform prerequisites.

For provider qualification create two independent keychain identities with the
installed CLI; prove unlock/reload, no file fallback, locked purge refusal with
launchers and profile unchanged, successful interactive purge, and absence of
only the selected profile's two references. Verify the preserved profile can
reload after selecting the verified payload. File-backed tests retain refusal,
restart fencing, interactive default paths and cleanup coverage. Use only
offline invalid relay addresses; this is installer and uninstall qualification.
Check source/asset revisions in the documented operator invocation. Run the
packaged test with actual Linux providers, forced failure and interrupt paths,
and on an eligible native macOS runner if available. Report exact unrun
platforms. Keep existing release gates intact and document the opt-in command.

## Isolation and acceptance details

All supervised macOS provider checks that allocate UIDs share one exclusive,
bounded flock on the existing, opened-without-symlinks, root-owned `/Users`
directory. Open the directory read-only and verify its type, ownership and mode
before locking. This creates no lock artifact. Verify the UID has exactly one
Directory Services record before starting the child and before any UID-scoped
cleanup. Test and clean up under the same lock. Keep original qualification
report contracts and existing failure-state retention for other callers.

The uninstall path enables signal handling in the supervisor and inner child.
Scope cleanup even on a failed check to the fresh test account. Create it with
a unique ownership marker in the initial directory operation, verify the marker
and attribute values before deleting, and avoid UID-scoped operations for a
partially configured identity. Verify that the account, private home and owned
processes disappear. Refuse cleanup when ownership cannot be established and
report that distinctly. A second interrupt during cleanup records cancellation
and permits cleanup to finish. SIGKILL or host loss can require supervised
manual cleanup. A macOS provider check is never run directly in the caller's
login. The inner check validates the disposable-account identity and its staged
inputs, and uses its actual HOME with a short private runtime path. The
file-backed default path check uses a separate, synthetic HOME and fresh XDG
paths, with no inherited bus/socket settings.

On Linux trap TERM and INT, reap provider children even if one cleanup step
fails, and still close the private temporary directory. Preserve separate
finite primary and cleanup statuses. Document and test clean failure with
broken pins and signal interruption after the private bus starts. Isolated
commands launch in their own groups and get bounded waits. Use fixtures to
exercise account identity refusal and cleanup selection where macOS is
unavailable.

The operator supplies the expected manifest source commit. Check it against
installed status/version/target and immutable installed payload before using
the retained executable to list provider items. Require exactly four expected
references for two distinct profiles before and after locked refusal. Compare
profile and launcher snapshots during locked refusal and check the absent
file-custody fallback. Check that only the sibling's two named references
survive successful interactive purge, that the purged profile retains only
`owner.lock`, and that the sibling reloads with the same public key after
install select. The JSON report distinguishes full provider and `--file-only`
coverage. Allow an explicit `--static` bootstrap variant and test installed file
custody in that mode, reporting provider coverage independently.

### Exit gates

- Lock the root-owned directory with `O_RDONLY|O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC`.
  Require UID 0 and no group or other write bits. Retry only a would-block
  result, with a deadline, and fail distinctly on timeout or unsupported locks.
  The descriptor is noninheritable. Other local processes can hold this
  advisory lock, and administrators changing accounts independently of the
  lock must avoid doing so while the test runs. Assert that production IPC
  socket paths fit Darwin's 104-byte buffer before using the fixture.
- Add `tools/test_marmish_native_uninstall_check.py` tests for lock timeout,
  unsupported lock, invalid directory owner/mode, noninheritance, marker and
  UID mismatch, partial account cleanup, separate primary and cleanup failures,
  second interrupt while cleaning up, isolation from ambient HOME/XDG/D-Bus,
  file-only and explicit static modes. Exercise fixture-equivalent system
  boundaries in mocks when a native macOS host is unavailable.
- Run the packaged test with the default provider, with `--file-only`, and
  with `--static --file-only` if the static package is available:
  `python3 -B tools/marmish_native_uninstall_check.py --bootstrap "$bootstrap"
  --assets-dir "$assets" --source-commit "$source"`. Use the same default
  command on ARM64 macOS. Source is the exact 40-character commit in the
  candidate manifest. Existing release and macOS provider workflows are
  unchanged. Record each absent platform explicitly.
- Exercise broken package pins and deliberately send TERM and INT to the harness
  after its private Linux provider or macOS account starts. Capture owned
  processes and private roots before signalling, then verify the processes,
  roots, and owned account are absent. Verify the caller's Keychain selections
  and account inventory match their initial values. Fault injection is from a
  controlled subprocess or unit mock, without a production CLI fault switch.
- SIGKILL and host loss prevent in-process cleanup. Document exact marker and
  identity inspection commands and recovery of a named abandoned account under
  the same lock; no bulk account cleanup or arbitrary account selection. For
  regular errors or supported signals, a dirty host is a failing test.
- If the unprivileged macOS child writes a report, read it with the child's
  effective UID. Validate bounded structured fields and expose only finite
  labels and booleans. Cleanup paths and UID are taken from supervisor state.
