# Interactive uninstall validation

Beads issue `marmish-bvz`. Tests used disposable profiles and package
directories with no production credentials.

| Check | Evidence |
| --- | --- |
| Linux x86_64 native bootstrap and installed CLI | The pseudo-terminal test covers both default-No prompts, terminal interruption and EOF, redirected standard descriptors, the automation bypass, filenames with terminal controls, explicit paths, no installation receipt, and refusal to remove a foreign launcher. |
| Selected profile and interrupted purge | The installed test exercises a busy profile, unexpected files, symlinks, named profile erasure and recreation, an unchanged sibling, and recovery after a file-backed key was unlinked. The published v0.3.2 Linux CLI and the candidate each refuse to open the durable purge record. |
| Command engine | The recovery test refuses a substituted engine directory or a locked worker. It holds the worker lock while cleaning up an interrupted purge and creates neither a missing I/O lock nor a database. |
| Linux Secret Service | The disposable GNOME Keyring test replaces both the provider and the private D-Bus daemon after deleting the first key. It refuses a wrong collection, recovers the missing key in the original collection, deletes the second key, and verifies a sibling item survives. The installed CLI refuses to purge with a locked keyring, deletes only the selected profile's two items after unlocking and refuses two retries when a pending item was already missing. |
| macOS ARM64 | The macOS vault target passes cross-target Clippy. Interactive uninstall and Keychain erasure still need execution on a Mac. |

Run `tools/marmish_native_uninstall_check.py` with a digest-pinned bootstrap
pointed at local packages. The optional `--previous-cli` and Linux
`--secret-service-vault-test` arguments exercise the predecessor fence and
provider restart. Build the vault test executable with
`cargo test --locked -p marmish-vault --lib --no-run`. The provider test
requires `dbus-daemon` and `gnome-keyring-daemon` on the test host.

The Linux Rust regression run before the final keychain recovery change
passed 148 engine and 680 native unit tests, along with their integration
tests. The final recovery change was checked by the installed test, 25 native
installer unit tests, the vault unit tests and strict Clippy for all three
affected packages.
