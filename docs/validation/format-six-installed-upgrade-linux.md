# Linux AMD64 installed format-6 upgrade evidence

## Disposition

Offline profile migration and restoration passed. The installed command history,
post-upgrade copy, and stream compatibility checks still need a privately
operated relay that both unmodified installations can reach. This leaves
marmish-8ka.6 open.

## Provenance

- Archive from the published Linux AMD64 v0.2.3 release at
  `0d849fe4dd92b447aa16591b168fff70abcd732c`. The verified SHA-256 of its native
  manifest was `ee1d471eb188f9de7463c4d023518c2908c06e1a65bd55d3ea53b627e84ff18a`.
  The tagged bootstrap SHA-256 was
  `164a59a2672b1f2a74afbcd6556d4eed87df80170cabc00bd5638ffad2c88a30`.
  The historical installer preflight verified it and the five archived assets
  before creating profiles. The lifecycle rerun used those verified inputs.
- Candidate Linux AMD64 build from
  `23bc7c346dbc426901c5efa5501cad940ef3fdfb`, reporting version 0.3.1. Manifest
  SHA-256 `9fac6b43ee8ecb33b1cec5ae5a9793682f82231163457fc27826ab0565870e1a`.
  Native installer activated that manifest on the same isolated prefix used by
  the archived installer. An independently installed exact archived launcher
  and daemon were retained for the refusal and restoration checks.
- Claude Sonnet reviewed and approved the inspection design. The inspection
  code was built as a
  temporary `#[cfg(test)]` overlay with
  `cargo test --offline --locked -p marmish-native --lib --no-run` on
  Linux 7.0.0-43-generic x86_64. The six-file SHA-256 inventory digest was
  `7ab5b8005d8968b9b4c449bdc9c121515b35fae0efe511750e694581e3d1809d` and
  the test-binary SHA-256 was
  `f7071b4f85340bf1f239f97e8f49f34157e0f742c6fef0708feaaab93f610c74`.
  Claude Code reviewed the first implementation. The revised probe and
  harness await follow-up review.

The lifecycle harness verified the archive installation, the candidate
activation and a separate archived installation for refusal and restoration.
For each installation it checked the active receipt and selected version, the
pinned installed manifest, every installed artifact’s SHA-256, byte size and
mode, the two launcher symlinks, and the exact CLI and daemon
`release-info` reports. The archived and candidate format tuples were
`[2,6,1,1,1]` and `[2,7,1,1,1]`, respectively.

## Offline installed lifecycle

1. The archived CLI rejected a direct `ws://127.0.0.1` relay during setup
   with `marmish: invalid input: plaintext_relay` before any IPv4 or IPv6
   connect. Both release sources use fixed WebPKI roots for direct WSS.
   Self-signed local TLS therefore does not meet the installed test.
2. The archived native installer and released CLI created and initialized two
   disposable file-backend profiles, one client and one server. The server
   granted that client command access using its new
   npub. The old CLI `init` opened each profile, reported success, and stopped.
   The harness used nonblocking existing owner locks to take byte-equivalent,
   inode-independent stopped snapshots.
3. Candidate installation left the existing profile inventory unchanged.
   Installed candidate `init` reopened both profiles offline. The read-only
   probe verified format 6 before activation and format 7 after activation,
   the same encrypted credential and profile tuple, readable MDK and journal,
   MDK migration registry entries within the historical ceiling of 166, and
   SQLCipher 4.17.0 community. Server command-engine storage remained at
   format 1. An outbound-only client legitimately had no engine database.
   The journal contained zero command rows on both sides of the upgrade.
   Candidate live-stream and copy-attempt tables were present and empty.
4. The archived daemon refused separate copies of both migrated profiles with
   unsuccessful exit, empty stdout, and the exact finite
   `marmish: storage: incompatible_state` diagnostic. The trace recorded no
   `bind` or `listen` call or command worker execution. The socket paths
   were absent after exit. The old preflight checks the MDK
   registry before checking the journal's version, and the independent read
   confirmed the registry and journal could be read. Existing copied file
   bytes and protection metadata stayed equal. The separately copied client
   and server each gained only `journal.db-wal`, `journal.db-shm`,
   `mdk.db-wal`, and `mdk.db-shm`, with empty WALs and 32768-byte SHMs.
5. The archived CLI reopened independent restored copies of both retained
   snapshots using an isolated private runtime namespace. The separate
   runtime directory avoids the expected identity binding collision that
   occurs when reusing one runtime for an identity at two profile paths.
   A detached post-restore read again found format 6 and reached the
   expected missing-command-row gate. The harness verified the inventories
   of the archive seeds, retained snapshots, and migrated profiles stayed
   unchanged while it inspected separate copies.

The offline harness exited 0 as the owning non-root user. Product subprocess
trees were traced with network `connect` fault-injected to `ENETUNREACH`. No
IPv4 or IPv6 connect was attempted. Product output, temporary paths, traces,
identifiers, and credentials were excluded from this evidence.

## Probe qualification

The probe reused the native read-only SQLCipher connection path and loaded
only ready file-backend credentials under existing owner locks. The negative
suite exited 0. It verified finite refusal and exact inventory preservation for
19 isolated cases covering absent or wrong-type files and locks,
symlinked directories, symlinked and hardlinked databases, unsafe modes,
incompatible credential manifests, a held lock, unsafe WAL and rollback
sidecars, and empty or damaged databases. A pure ownership predicate check
used literal UID pairs to accept a matching non-root UID and reject foreign
and root UID pairs. An exact archived, valid
format-6 profile with no command history reached the expected command-row
gate. That check preserved all existing files and allowed only SQLite's empty
WAL and SHM sidecars on a disposable copy.

An isolated in-memory SQL test confirmed that the live comparison refuses a
missing client GET receiver row. The live success result can report
`receiver_verified: true` only after the probe checks the client’s row and
its committed checkpoint. The in-memory case proves only the missing-row
refusal.

No live relay was contacted. The previous owned Arti fixture failed to warm
its second embedded identity. The required live acceptance still needs
archived authenticated commands with real terminal rows, preserved history,
a new positive post-upgrade command, and a verified candidate copy with an
exact receiver checkpoint.
