# Interactive uninstall and profile removal

Beads tracks this work in `marmish-bvz`. Keep the changes in two increments.

## Platform defaults and confirmation

Resolve an omitted binary prefix to `$HOME/.local/share/marmish-native` and
an omitted launcher directory to `$HOME/.local/bin` on both platforms, the
same defaults as the native bootstrap. The application state root is a
separate path supplied by the existing CLI resolver. On macOS it is
`~/Library/Application Support/Marmish/v2`. On Linux it uses absolute
`XDG_DATA_HOME` when available. Show the binary paths in the prompt with
terminal control characters escaped. Keep existing validation around HOME,
custom path ownership, receipt binding and foreign launchers. A path inside a
profile, or the home directory itself, cannot serve as the install prefix.

Read confirmation from a controlling foreground terminal, accepting only
`y` or `yes` case-insensitively. Enter declines. EOF, unavailable terminal and
interruption cannot authorize deletion. Show the prompt before invoking any
installer operation, including status or recovery, which can write to disk.
If no native receipt exists, start no transaction and create no paths. This check remains subject to the installer path and
receipt checks. Keep the existing explicit two-path binary-only form for
scripts, and document `--yes` as the explicit binary-only bypass when using a
default, including when exactly one path was supplied. Preserve existing retained verified versions and recovery metadata
for rollback and protect unrelated launchers. The bare command removes
the selected launcher links and deactivates the installation.

## Separate profile deletion choice

After an interactive yes, ask a second default-No question before changing
anything. Show the exact selected local profile path. Delete only the
selected identity (`default` or `-i NAME`) under the existing resolved state
root. Explain in the prompt that this erases configuration, local history and
both keys. Preserve sibling named profiles and unrelated Keychain items.
The explicit automation bypass has no ability to purge state. Refusal,
no terminal, or interruption must not purge any state. Use the same private,
foreground terminal helper as native setup. No relay or network requests.

Only the second affirmative response may prepare a deletion. Validate the
existing root, named manifest and installer paths without creating profile
state. Acquire locks in the order install lock, existing profile owner lock,
then frontend, worker and IO locks in the engine's established order. Keep both held through purge and binary removal. Purge failures leave
the launchers available. Preserve the exact profile owner-lock inode. Refuse
active or unrecognized profiles. A missing profile is an idempotent no-op.

For an existing command engine, use a narrow native cleanup entrypoint with
the exact account and derived engine binding. It opens only existing private
engine state and takes the normal frontend, worker and IO locks. The current
engine's terminal-state proof also checks recorded worker PID/start/boot
identities twice, so lock acquisition or structural checks alone cannot
safely replace it. The records are SQLCipher-encrypted. Load the existing
credential offline only when the command engine requires this proof; this
can require an embedded passphrase. Read that passphrase with the existing
private terminal helper after both affirmatives and before writing the purge
record. The offline native credential load disables platform authorization
UI. EOF, interruption, unavailable terminal, bad passphrase, inaccessible
credential or uncertain engine fails without a purge record or deletions.
Profiles without an engine need no decryption or passphrase. Keep the
cleanup guard alive until the engine directory is removed. Never start
workers, signal processes or connect to relays.

After preflight and engine quiescence, atomically replace the existing
profile manifest with a dedicated purge record outside the accepted manifest
schema. Both new and retained older builds must refuse setup, authorization
or opening with that record in place. The record binds the exact original
manifest and profile directory identity and records durable preflight and
deletion progress. Its presence means quiescence was already proved before
any destruction, and the profile owner lock prevents any frontend from
starting before the guard is taken or after the record is written. Retain
the record across any recoverable failure and remove it last. On retry the
engine's authenticated quiescence proof carries through the record. Do not
load credentials or reopen its DB. While its directory remains, take any
remaining existing frontend/worker/IO locks without opening the database
and fail closed on busy. Keep the locks in reverse-release order through
removal. With a valid record a retry accepts a subset of the supported
entries. Without a manifest, an absent profile or one containing only its
existing owner lock is a no-op; any other contents are unrecognized. Never unlink
the owner-lock inode. The final reusable profile directory contains only
that inode; a later setup creates a fresh profile. On failure print a command
to retry the same profile purge through interactive uninstall.

Inventory supported private files and directories before destructive work
and reject unknown profile entries. Use no-follow anchored operations and
validate entry type, ownership and identity. Delete checked runtime artifacts
via the existing profile binding. For file and embedded storage remove the
private credential file(s) with the rest of the profile. Local erasure is
unlinking verified files; it is not storage-media overwrite.

For native credentials, add a bounded helper using the canonical installed
image and the two exact v2 namespace, purpose and account references from
the original manifest. macOS uses only the current default Keychain and
deletes exact unique item references. Linux uses exact Secret Service item
attributes and searches locked and unlocked results. Start by verifying both
exact items exist and are unique and accessible, before replacing the
manifest or deleting anything. Record a provider binding (stable Keychain
path on macOS, D-Bus machine identity and exact Secret Service collection
paths on Linux) at preflight and refuse a visibly switched provider on
retry. On Linux, keep the unique D-Bus owner pinned during each helper
call. A GNOME Keyring restart can report a zero collection creation time,
so compare timestamps when both are available. All operations are scoped
to the recorded provider and exact attributes; refuse unavailable, locked,
ambiguous or mismatched results. Check that each exact item is still present
before recording durable delete intent. Restore the pending state when a new
delete attempt returns a definite refusal before calling the provider's
delete method. A missing item may count as already deleted only on a genuine retry
after a successful presence check and issuance for that exact reference,
and only under the same provider binding. Recovering an absent Nostr item
also verifies the separate SQLCipher item as a witness for the original
collection. With both items removed, an uncertain final reply can only be
resolved using the durable provider binding. Initial missing is an error; no
profile or launcher deletion occurs. No secret bytes are read for native
deletion itself. Verify deletion and report incompleteness if the provider
refuses. The helper may not elevate or enable platform authorization UI.

If binary uninstall fails after a successful purge, report that the profile
is already gone and the binary operation can be retried. Commit no actual
customer credentials or private state. Test using disposable HOME, PTYs and
providers. Cover both No defaults, EOF, non-TTY, refusal without writes,
missing install, explicit paths, unrelated launchers, local profile reuse
after reinstall, selected-profile scope, active workers, unsafe paths and
partial credential deletion with retry, and an older release rejecting
a pending purge record. Qualify the oldest retained native build and confirm
it does not recreate a profile at the purge record. Run platform-specific provider tests
on Linux and macOS and report any unavailable native execution separately.
