# Native copy overwrite cancellation and durability

Beads `marmish-8ka.6`. Design based on
`12918f6665c015dedbfadbbca2846a918bb77a6c` and applied on `1c6314b`.
Agy approved the design in session `ab12d2b9-aa26-4ecc-8fdc-18f7e42d65c1`. Treat the four local overwrite
cases below as the first independently reviewed increment. The installed
v0.3.1 baseline already covers 162 cases, including three interruption and
resume scenarios for each direction.

## Existing seams

- `copy_cancel_tests.rs::case` exercises the real copy client, the owned
  helper subprocess through framed local IPC, and the real local GET
  worker. Its shared launch currently uses `overwrite=false`. It already
  proves buffered and post-receipt cancellation and holds the receiver
  before or after the final rename. The simulated bridge's explicit
  cancellation drops the current attachment and signals the owned helper
  with SIGTERM. GET also sets the actual worker's cancellation flag and
  releases its barrier while keeping the operation polled.
- `copy_files.rs::CopyReceiver::commit_cancellable` places its existing
  `BeforeRename` hook before the overwrite-path final cancellation check
  and `renameat`. `AfterRename` runs after the replacement, before
  either directory sync or the final `Committed` checkpoint. Recovery
  with private data still present verifies it and can resume commit.
  Recovery after rename verifies the destination against the exact data
  identity and manifest before syncing either directory and persisting.
- `copy_commit_hook.rs`, the subprocess test entry in
  `copy_integration_tests.rs`, and the worker hook plumbing use test-only
  compilation. The bounded owned Unix socket handshake uses the selected
  point byte and release byte `0xa5`. Reuse it without adding a production
  flag, environment variable, syscall shim, test dependency, or new hook.
  Keep test controls absent from release binaries.

## First increment

Extend the existing commit-barrier test cases in `copy_cancel_tests.rs`
to additionally run with overwrite enabled. Keep existing no-clobber,
buffered, and post-receipt coverage. Set the same overwrite binding in
both Create and Resume. Use a preexisting regular file in a private
same-filesystem temp directory. Record its distinct bytes, device/inode,
mode, and nanosecond mtime before transfer. Verify the temporary checkpoint
manifest actually requests overwrite. Use distinct source content and
metadata so a partial or metadata-only outcome cannot pass. Set the source
and old destination mtimes at least two seconds apart.

| Direction and point | State after owning worker/helper cleanup, before Resume |
| --- | --- |
| PUT before rename | Explicit helper signal and joined exit. Exact old destination inode, bytes, mode and mtime. Full valid `CommitPrepared` checkpoint and private data. |
| GET before rename | Local cancellation flag set before releasing the hook, operation polled through the worker. Same old destination and full valid `CommitPrepared` checkpoint and private data. |
| PUT after rename | Explicit helper signal and joined exit. New destination matches the prepared file identity, full bytes and source metadata. Private `data` is absent. Checkpoint is still `CommitPrepared`. |
| GET after rename | Local cancellation flag set while the rename is held afterward. Releasing the hook lets the existing committed path sync and persist. New destination matches prepared identity and metadata, private `data` is absent, checkpoint is `Committed`. |

For GET after rename, assert the worker cancellation flag is set before
releasing the barrier. Use the existing deadlines and always join the child and worker before
asserting or inspecting the namespace. Verify full durable offset and
digest at both barriers, including regular-file type and the stored
data identity where relevant. Use the shared versioned checkpoint decoder.
Never open a receiver between the interrupted attempt and the real Resume
in the `CommitPrepared` cases, since opening alone can perform recovery.
Run Resume over a fresh actual helper and local attachment using the same
namespace. Require success with zero file data frames, committed checkpoint
and the expected destination identity, digest, mode and timestamp. A
post-rename Resume must retain the exact already-replaced inode.

Run the targeted commit barriers, the full local cancellation module,
and the installed-copy corruption/recovery component filters found in
the checked-out source. Run the exact targeted cases in release-profile
libtest as practical. Record OS, architecture, filesystem type,
mode/direction/point outcomes, raw data-frame counts and cleanup status.
Only qualify platforms actually exercised. A deterministic state
violation blocks this increment until fixed or isolated and reviewed.

## Remaining matrix

| Slice | Separate proofs |
| --- | --- |
| Synchronization and atomic replacement | Use later test-only fault points immediately before and after staging content/metadata sync, checkpoint temp file sync, checkpoint rename and containing-directory sync, final destination rename, both post-rename directory syncs and committed checkpoint persistence. Distinguish injected I/O error, child death and controlled cancel. Verify which checkpoint is recoverable, exact prefix/content and receipt, absence of an unsafe partial destination, and refusal of replaced identity or corrupt data. |
| Namespace races | Bound interleavings around parent identity, directory creation, Create versus Resume, and no-clobber versus overwrite with an exact preexisting file. Use only owned paths and instrument a named barrier. Check parent and destination identities and protocol outcomes. Track cancellation around individual filesystem calls separately from commit barrier coverage. |
| Upgrade artifacts | Independently test historical native formats 0, 3, 4 and 5 where exact provenance is available. Record whether each input is a synthetic migration fixture or an archived old-binary artifact. Run an actual installed released-format-6 owner to create its journal with known durable records, stop it, then run the verified new release to migrate and copy on the same disposable profile; verify rows, format, recovery and older-binary refusal after migration. Test corruption or rollback on disposable copies. Component fixtures alone cannot qualify an installed upgrade. |
| Platforms, storage and transport | Repeat deterministic local gates across supported architectures and record filesystem type. Power loss, remount and privileged device scenarios require separately owned environments. NFS/removable media, relay cancellation, encrypted-wire savings and payloads larger than 65 MiB require their own test plans and evidence. Keep release tests selective. |

A process exit after a syscall does not model host power loss or establish
persistence on another filesystem. The local bridge demonstrates helper
and local worker behavior. Installed tests over Marmot provide separate
daemon/relay evidence.
