# Installed Linux AMD64 journal upgrade from format 6 to 7

Beads `marmish-8ka.6`. Design base `23bc7c346dbc426901c5efa5501cad940ef3fdfb`.
Qualify the current native program against application journals produced by the
actual published v0.2.3 Linux AMD64 binaries. Use one disposable server/client
pair, one exact installed upgrade, and an older-binary start on a separate copy
of migrated state.

## Inputs and provenance

- Use GitHub release `v0.2.3`, whose peeled tag is
  `0d849fe4dd92b447aa16591b168fff70abcd732c`. Fetch only its
  `x86_64-unknown-linux-gnu` CLI, daemon, worker, license file, and manifest
  using tokenless HTTPS. The immutable source for the historical bootstrap is
  `84af2ac:scripts/install.sh`. The release tag's copy of that script still
  selects v0.2.2. Require bootstrap SHA-256
  `164a59a2672b1f2a74afbcd6556d4eed87df80170cabc00bd5638ffad2c88a30`
  and AMD64 manifest SHA-256
  `ee1d471eb188f9de7463c4d023518c2908c06e1a65bd55d3ea53b627e84ff18a`.
  Use the script's local `--asset-dir` path and all its checks after download.
  Verify installed links, the manifest and all four installed file digests, and
  CLI/daemon `release-info` against the pinned source, target, and format tuple
  `[2,6,1,1,1]`.
- Build the candidate from the clean exact design-base tree with the locked
  default feature graph. Use the repository's native packaging flow, ELF and
  license checks, and `marmish-release-tool package` with the three production
  binaries. Record their SHA-256 digests and generated manifest pin. Install
  through the candidate's native `install --source-dir ... --manifest ...
  --manifest-sha256 ...` subcommand on the same owned prefix and launcher
  directory. The three-platform bootstrap renderer requires all targets, so
  the native installer entry point avoids synthetic foreign-target pins. The
  installed CLI/daemon provenance must be source `23bc7c3` and tuple
  `[2,7,1,1,1]`. Keep release assets and read-only probe tooling separate.
- Run as an unprivileged user. Use a short mode-0700 test root for HOME, XDG,
  TMPDIR, installation, policy paths, fixtures, and logs. Use the file backend
  for the disposable identities. Start every fixture and daemon with an allowlisted
  environment. The archive-download and build processes must also lack GitHub,
  registry, and service credentials. Disable core dumps and shell tracing.
  Neither step should read or change existing Marmish or keychain state.

## Owned relay preflight

Use one authorized disposable relay for both generations and freeze its relay
URL in both profiles. Prefer an owned WSS relay with a certificate accepted by
the native compiled WebPKI roots, private network or access restrictions, and
owned storage. Use `--tor off` for WSS. Both generations reject direct plaintext
WebSockets and use baked roots, so neither a local plain WebSocket endpoint nor
a self-signed certificate through the system certificate store qualifies.
Alternatively, use the existing Deaddrop fixture's owned disposable onion
service, `ws://…onion/relay` and `--tor always`, in both generations. The
onion fixture establishes the endpoint through its readiness record and owns
its process and data directory. A successful `foundation-check` or relay
readiness probe establishes endpoint readiness. The
[December 8 owned onion run](../validation/tor-owned-foundation.md)
completed encrypted exchanges, timed out during warm activation, and verified
fixture cleanup. A future onion run needs fresh readiness evidence.

The local HTTPS installer test in `tools/test_marmish_native_https_check.py`
mocks download, install, and product runtime. The external HTTPS installer
qualification verifies release download/install. Neither fixture supplies a
Nostr WSS endpoint. No owned endpoint has been confirmed for this run.
White Noise EU allows bounded normal interoperability tests. Its NIP-11
metadata advertises the relevant event kinds and NIP-40 support but omits
retention and posting policies. Its public relay model also exposes some
event metadata. Those properties leave the archive run's private, disposable
event storage requirement unverified. Stop at preflight if an authorized
owned WSS or existing owned onion endpoint is unavailable.
[White Noise terms](https://www.whitenoise.chat/terms),
[White Noise FAQ](https://www.whitenoise.chat/faq).

Keep relay data bounded and private. Give the execution run a 30-minute
monotonic deadline, with the last five minutes reserved for cleanup. Each
readiness or command/copy stage gets at most 300 seconds and must honor the
earlier global cleanup cutoff. This leaves up to 300 seconds for individual
onion operations. A separately authorized retry for a diagnosed infrastructure
failure starts in a fresh private root and retains the first outcome separately.
Supervise all children with that same cleanup cutoff.

## Execution and checks

1. Install v0.2.3 and initialize `server` and `client` in a single explicit
   state directory with generated independent identities and the chosen relay.
   Grant only the client npub on the server and trust only the server npub on
   the client. Restrict the executable policy to one canonical absolute path
   for a local witness executable. It accepts two fixed modes, appends one
   mode byte to a private file under its known server cwd before delivering
   output, and forwards the supplied argv literally to canonical printf or
   stdin bytes to canonical cat with fixed argv. Build and hash it ahead of
   the run and use the same artifact through upgrade. Pass neither the
   witness path nor a child executable path from the client. Use the same
   OS account on both sides. Launch the
   installed daemon in the foreground for each identity. Require readiness
   through its own socket with autostart disabled on client calls. Keep
   captured output private.
2. Run two finite invocations through the old installed pair. One uses a
   canonical `printf` with literal non-ASCII and shell-metacharacter argv.
   The other uses canonical `cat` with a fixed small binary stdin sample.
   Require precisely the two expected mode bytes in the server-only witness.
   Compare exact stdout, documented stderr behavior, and exit 0. Capture each
   terminal command handle privately, confirm the exact completed histories
   through the old CLI, and stop and reap both daemons and their owned workers.
   Verify there is no active socket or worker. Under the profile leases,
   inspect both closed application journals and require `user_version=6`,
   original account binding, and durable terminal command records for both
   invocations on the expected client and server sides. Record those rows'
   immutable command identifiers and selected immutable columns privately
   for equality checks. v0.2.3 predates `live_streams`; verify that assumption
   against its journal without injecting rows. The synthetic component case
   separately covers the `argv` to `launch.kind=exec` rewrite.
3. With no running owners, install the current candidate into the same prefix.
   Check the profiles and identity material are still present and are unchanged
   by installation. Extend only the disposable server policy to permit the
   candidate CLI's exact immutable installed path for the copy helper. Use
   the same state directory and names. Restart both upgraded installed daemons.
   Require both original npubs, both original entries in `commands`, and the
   terminal exit and byte counts from `command-status`. Both old commands
   delivered their complete output before upgrade. Require `output` to
   return zero additional bytes and exit successfully for each old handle.
   Require the private server witness file to remain byte-identical across
   these history, status and output reads. Run one new finite execution
   between the upgraded endpoints and require exactly one new witness byte to
   distinguish startup from operational success. Keep both product versions
   paired during network operations.
4. Send a bounded binary fixture (up to 64 KiB) through installed `put`, then
   recover it through installed `get`. Use separate private paths with spaces
   and shell metacharacters and preserve mode and nanosecond mtime. Run one
   of the two directions with `--compress`. Require exact bytes, SHA-256, mode,
   mtime, successful CLI exit, the expected negotiated codec, and verified
   commit diagnostics in both directions. Stop and reap both owners. Take the
   isolated copy in Step 5 before opening any post-upgrade read-only probe.
   Then require `user_version=7` on both sides of the positive installation,
   same account bindings, matching selected original history rows, and
   directional copy records appropriate to PUT/GET. Compare immutable facts
   identified at baseline; replay counts and observation cursors can advance.
5. Immediately after the clean Step 4 shutdown, and before its read-only
   journal checks, copy the consistent profiles including any persistent
   database sidecars and file credentials into an independently owned
   mode-0700 root. Reject links, nonregular files and unexpected owners.
   Use separate inodes and a separate short TMPDIR. Install v0.2.3 from the
   same verified assets into a separate owned prefix with its own launcher
   directory. Verify the prefix receipt's active ID is
   `0.2.3-x86_64-unknown-linux-gnu`. Use the absolute daemon launcher path
   from that separate prefix's launcher directory for the refusal, verifying
   its binary digest and running its `release-info` for version, source and
   target first. With isolated socket paths, run that launcher against the
   copied migrated server, then client. Require the exact finite
   `marmish: storage: incompatible_state` category, unsuccessful exit, empty
   stdout, and no socket or workers. Check the reachable refusal path actually
   reaches the journal version check with otherwise compatible MDK/profile/
   engine formats. Both versions use the same MDK revision and migration
   ceiling (166). The finite successful old commands establish the positive
   control on the original format-6 profiles. Inventory before and immediately
   after the refusal. Require exact bytes for all main databases, preexisting
   sidecars, config and identity files. Apply the existing
   `WalSnapshot`/`DatabaseInventory` predicate to newly created sidecars.
   Only previously absent, newly created sidecars of the checked databases
   may appear. Each must be an owned, regular, non-symlink, mode-0600, nlink-1
   zero-byte `<db>-wal` or 32,768-byte `<db>-shm`. The before-and-after
   inventory allows no other additions, removals or modifications. Record
   each permitted sidecar.
   Use a separate copy of the stopped profiles to verify the migrated MDK
   registry and encrypted database readability with the old preflight's
   read-only checks before attributing refusal to the journal. The positive
   installation keeps the upgrade selected throughout the refusal case.

## Existing tools and remaining harness work

- `installed_version_lifecycle.rs` supplies the install/provenance, bounded
  child supervision and command-handle patterns. Its A/B/C loader requires
  synthetic variants and a format-4 refusal image. Running that cohort
  unchanged does not exercise this archive. Its `DatabaseInventory` and
  `native_preflight::WalSnapshot` patterns cover bytes and sidecars.
- `tools/marmish_copy_runtime.py` and `installed_edge_copy.rs` supply positive
  copy command and exact output/metadata checks. They create their own
  profiles. Reuse their process/validation patterns without invoking them on
  newly initialized accounts in place of the migrated pair.
- The existing `release-info` reports compiled compatibility and cannot read
  an on-disk format. Add only a locally run, separately reviewed read-only
  acceptance probe if needed. Use the existing profile lease and ready
  file-backed identity loading, HKDF salt `marmish/v2/storage` and label
  `journal` (and `mdk` for the old refusal check), and the native SQLCipher
  preflight connection pattern
  (`SQLITE_OPEN_READ_ONLY`, `SQLITE_OPEN_NOFOLLOW`, `query_only=ON`).
  Guard the ready manifest, existing lock, expected uid and safe file modes
  before acquiring or opening anything. Pass key material in process through
  the zeroized buffers and SQLite's key API. Avoid `Journal::open`, schema
  writes, key arguments, key environment variables, plaintext database exports,
  and secret SQL. Run the probe as the owning user with both daemons stopped.
  Keep row identifiers and any raw contents private. Only formats, row counts,
  equality outcomes and finite diagnostics go into the evidence. An inability
  to inspect actual format 6 and 7 stops this proof.

Record exact input provenance, host architecture and filesystem, relay class,
format and row-check results, copy operation timing, refusal and nonmutation
checks, and test-owned cleanup. Remove owned processes and disposable state
only after confirming their exit. Keep private paths, handles, raw product
logs, identity values, keys, and relay addresses out of published evidence.
This increment covers one Linux AMD64 host and the stated store/transport
configuration. Older formats, platform matrix, interrupted copies, and crash
or power-loss tests retain their existing scope.
