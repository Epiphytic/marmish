# Native installer and uninstall integration

Run this opt-in test on a supported Linux or macOS machine from a checkout
containing the harness. A native CI runner qualifies when it meets the host
requirements. The test uses the real bootstrap, CLI, and native key provider.
Its relay URLs point at the reserved `.invalid` domain. It exercises setup,
installation, and uninstall locally.

## Run against a candidate

Use a candidate bootstrap generated with pins for the matching local release
assets. The asset directory should contain the candidate manifest and payloads
for the host target. Set `source` to the independently known 40-character source
commit used to build the candidate. The test compares it with the installed
manifest. Supply only packages you trust, since the test runs their binaries.

```sh
bootstrap=/path/to/candidate/install.sh
assets=/path/to/candidate/assets
source=YOUR_CANDIDATE_SOURCE_COMMIT
python3 -B tools/marmish_native_uninstall_check.py \
  --bootstrap "$bootstrap" --assets-dir "$assets" --source-commit "$source"
```

Linux provider coverage requires Python 3.9 or newer, `dbus-daemon`,
`dbus-send`, and `gnome-keyring-daemon`. It starts a private session bus and
keyring, with synthetic HOME and XDG paths. macOS provider coverage requires
Python 3.9 or newer discoverable through `xcrun --find python3` and an
administrator account whose sudo authorization works without a controlling
terminal. Check that authorization with this command:

```sh
python3 -c 'import subprocess; subprocess.run(["/usr/bin/sudo", "-n", "/usr/bin/true"], start_new_session=True, check=True)'
```

The supervisor creates a fresh disabled local test account and stages the
harness and verified package there. Keychain setup, locking, and deletion run
as that account. It uses a disposable login Keychain and leaves the invoking
account's default Keychain and search list alone. The temporary account
supervisor takes an exclusive advisory lock on `/Users`. Avoid separately
administering local users while it runs. The test checks the caller's Keychain
selections before and after both phases, and checks the local account names and
UIDs before account creation and after cleanup.

To run file custody alone, use the same command with `--file-only`. This mode
needs no host Keychain, Secret Service, or macOS administrator access. For a
Linux musl candidate whose bootstrap pins the static manifest, add
`--static`. Run it with the default Secret Service checks when the Linux
provider prerequisites are available, or pair it with `--file-only`. Both
file-only invocations still use the production bootstrap and installed
launchers.

Optional `--previous-cli /path/to/marmish` exercises the pending-purge fence
against a trusted predecessor. On Linux,
`--secret-service-vault-test /path/to/vault-test-binary` adds private provider
restart coverage. Build that test binary with
`cargo test --locked -p marmish-vault --lib --no-run`.

## Read the result

The harness prints a JSON report with `kind: native_uninstall`. A complete
provider run has `ok: true`, `file_checked: true`, `cleanup_complete: true`,
and `provider: secret-service` or `provider: macos-keychain`. File-only runs
report `provider: none`. `static_requested` records an explicit request for
the static variant. A failed check exits nonzero and records `failure`.
If cleanup also fails, check the separate `cleanup_failure` field.

The file-custody tests exercise both default-No prompts, redirected standard
descriptors, terminal EOF and interrupt, default and explicit paths,
preexisting unrelated launchers, active-profile refusal, named-profile removal,
and resumable purge. Provider coverage exercises two real profiles, reload,
failure to purge with a locked provider, and interactive purge after unlock.
It checks that exactly the selected profile's two references disappear and
that the sibling can still reload its original identity.

## Cleanup and recovery

Ordinary exit, TERM, and INT trigger cleanup of owned subprocesses, test
directories, and any disposable account. Cleanup failure is a failed test.
SIGKILL and host loss can prevent the harness from running its cleanup.

On Linux, identify private roots belonging to the interrupted run by ownership
and start time. Inspect the full command and arguments for any survivor:

```sh
find /tmp -maxdepth 1 -user "$(id -un)" -type d \( -name 'mp-*' -o -name '.mu-*' \) -ls
ps -axww -o pid=,pgid=,args=
```

For this fixture, D-Bus uses `--config-file /tmp/mp-…/active-bus/bus.conf`
or its `absent-bus` sibling. The keyring uses
`--control-directory /tmp/mp-…/control`. Stop only the processes whose
arguments name the identified fixture root. Remove only the identified roots
after those processes exit.

On macOS, first confirm the interrupted test has stopped. Inspect the single
account the interrupted run created. Its name has the form `marmishu`
followed by 10 lowercase hexadecimal digits.

```sh
name=marmishu0123456789
/usr/bin/dscl . -read "/Users/$name" RealName UniqueID PrimaryGroupID NFSHomeDirectory UserShell
/usr/bin/sudo -n /usr/bin/dscl . -read "/Users/$name" Password AuthenticationAuthority
/usr/bin/dscl . -list /Users UniqueID
/bin/ls -ld "/Users/$name"
```

Match the name against the abandoned run and check that `RealName` is exactly
`Marmish-uninstall-fixture-$name`. A complete record has one unique UID in
55000–55099, group `-2`, home `/Users/$name`, shell `/usr/bin/false`,
password `*`, and authentication authority `;DisabledUser;`. Account
creation may have stopped before all attributes were recorded. Pass only the
single positively identified account to the harness:

```sh
python3 -B tools/marmish_native_uninstall_check.py --recover-account "$name"
```

The recovery command acquires the same `/Users` lock and validates ownership
before deleting anything. For incomplete records, it limits cleanup to
operations that can be attributed safely to the fixture. If the ownership
verification fails, keep the account in place for an administrator to inspect.

## Candidate validation

The package checks below used source
`002d003cd1bb117f7f3ac757835e857b9d07a9c5`. Run the fixture's unit checks
without a package using:

```sh
python3 -B -m unittest discover -s tools -p test_marmish_native_uninstall_check.py
```

| Target | Result |
| --- | --- |
| Linux x86-64 GNU, file custody | Passed through the production bootstrap and installed launchers. Exit 0 and `cleanup_complete: true`. |
| Linux x86-64 GNU, GNOME Secret Service | Passed with a private D-Bus and keyring. Exit 0 and `cleanup_complete: true`. |
| Linux x86-64 GNU, predecessor and provider restart | The published v0.3.2 CLI refused the pending purge. The isolated provider restarted on its original socket, the vault test completed, and the packaged run reported `cleanup_complete: true`. |
| Linux x86-64 GNU, bad pin | Corrupting the bootstrap pin in the provider phase returned `provider_install` and exit 1. Both private roots and all three owned processes and groups were gone. |
| Linux x86-64 GNU, TERM and INT | A separate process sent each signal after the private D-Bus and GNOME Keyring started. Both runs returned `interrupted` and exit 1 with `cleanup_complete: true`. Both private roots and all three owned processes and groups were gone on each run. |
| Linux x86-64 musl | The pinned static package passed both file-only and private GNOME Secret Service runs. Both exited 0 with `cleanup_complete: true`. |
| Linux ARM64 GNU and musl | Native package run pending. |
| macOS ARM64 | Fixture ownership, cleanup, and lock checks passed with mocked platform calls. Native package and Keychain validation require an eligible Mac. |
