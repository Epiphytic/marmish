# Embedded keyring and static Linux installation

Beads `marmish-sqp` and `marmish-jak`. Base `615f0065ddd56d2ff782d133e97ebaa3cfcd1922`.

The user requested the embedded keyring across Marmish builds and an installer
`--static` option. RHEL 9 reproduces the v0.3.2 failure because the released
Linux x86-64 CLI requires glibc 2.39. The existing `file` mode remains the
choice for unattended startup. These are two increments with separate review
and qualification. Merge the shared storage backend first without a version
bump. Add separately verified static assets next. A stable version bump and
publication use the existing gated release process.

## Phase 1. Embedded keyring on every build

Expose `--key-storage embedded` for interactive setup and the installer
quickstart. Compile the backend into supported Linux GNU, Linux musl and macOS
builds without a Cargo feature toggle. Retain current `auto`, `keychain` and
`file` behavior and honor the persisted choice on every reopen. Add an
explicit backend tag to the profile manifest. Reuse existing profile format
and compatibility gates for existing backends. The v0.3.2 tag's manifest
reader requires a backend enum with exactly `keychain` and `files`, and
maps a decode failure to `invalid_manifest` before opening a provider.
The new required enum value uses that existing compatibility gate. Verify
the released v0.3.2 CLI, daemon and installer preflight against an embedded
profile and compare profile data before and after. Verify the native install preflight,
profile discovery and config-only setup can check an embedded profile without
opening it or changing its owner. Migration between backends is outside this
increment.

Pin upstream `oo7` to 0.7.3 and use its encrypted file APIs with the Rust crypto backend in the
native credential path. Derive the 16-byte native-crypto key with Argon2id v19
using the profile ID as a 16-byte random salt, with 64 MiB, three passes and one
lane. Fix this contract for the first embedded backend format. Use the upstream
explicit-key API to avoid a persisted, attacker-selectable KDF work factor.
Validate each item result from `all_items()` and require the exact two-item
inventory. The upstream loader can accept a ring with one valid and one
corrupt record. Test wrong-passphrase and partial-corruption detection.
Verify the resolved dependency and license inventory
and the musl and macOS link closure. The embedded path uses the explicit
encrypted file API under the profile owner lease. It opens no system keyring,
portal or D-Bus connection. Store both independent 32-byte values as encrypted
binary records with exact purpose, manifest reference and profile transaction
attributes. Retain the existing npub validation and SQLCipher binding. Do not
persist the passphrase, credential bytes in profile JSON, or plaintext key
files for this backend.

Before any upstream path-based read of an existing vault, open with
`O_NOFOLLOW` and verify by descriptor that the file is regular, owned,
single-link, 0600 and no larger than 64 KiB. Reuse the existing profile
path and ownership checks. The lease serializes all Marmish vault access.
The oo7 path-based read reopens the checked path within the private profile
directory. Other processes running as the same user are trusted, consistent
with the profile lease and local IPC.
Create both credentials in one encrypted replace operation under the profile
lease, then reread and verify both items and sync the parent directory before
committing the npub to the manifest. In oo7 0.7.3, `create_items` encrypts
the batch before the single dump. The dump creates a new 0600 temporary
file, syncs it, checks the target mtime (or absence on first creation) and
renames it. Marmish supplies
the parent directory sync. Verify this contract with interruption tests.
A known upstream persistence failure blocks the phase until
the integration can preserve those invariants without reimplementing crypto.

Reuse the Initializing and Ready states. New setup may initialize storage only
with an explicit initial passphrase confirmation. A pristine profile has no
manifest or identity state. A retry can create a missing ring only if the
manifest is Initializing with an absent npub, and the profile has no
databases or sidecars, other credential stores, or runtime binding. Setup
has yet to expose any identity or open either database at this boundary.
After a ring exists, including with an Initializing manifest, a retry must
reopen the exact two matching records and reuse their credentials. Missing
storage outside the creation boundary, wrong passphrase, corrupt data, extra
or duplicate items and reference mismatches are errors with no write,
fallback or replacement. Wrong passphrases report `embedded_unlock_failed`.
Document starting with a fresh named profile if a passphrase is irrecoverable
before setup finishes. The original profile remains intact. Loss of the
passphrase after setup makes the identity and database contents inaccessible.
A reset or rekey command is outside this increment. Never
use a lossy enumeration mode or an unencrypted file mode. Confirm that a
filesystem error, concurrent setup attempt and interruption at each commit
boundary cannot advance the authoritative binding to incomplete storage.

Unlock only from `/dev/tty` during interactive setup that needs credentials
or a directly invoked `marmishd --foreground`. Require a controlling TTY
and distinguish direct startup from a detached child whose launcher injected
foreground mode. Read and confirm without echo, cap input at 1 KiB, restore
terminal settings on interruption and exclude secrets from arguments,
environment, diagnostics, startup-reporting pipes, IPC and state. Start any
existing native-provider deadline after terminal input. Zeroize the passphrase
after derivation and drop the zeroizing oo7 key and ring once the two
credentials are extracted. Disable core dumps for processes handling
embedded credentials before reading the passphrase and verify the platform
behavior. Only existing identity and database key material remains unlocked
while the daemon runs. A metadata-only setup
rerun must retain its existing behavior. Once the daemon owns an unlocked
profile, callers use existing authenticated IPC. Automatic background startup
and a direct detached startup for an embedded profile refuse with a sanitized
error and a hint to start in the foreground. The profile lock and backend
check precede a prompt. A missing TTY, cancellation and unlock failure have
bounded, distinguishable outcomes. A stop, crash or upgrade that stops the
owner requires a fresh direct foreground unlock. A native install can verify and switch release assets while the
embedded profile is offline, without reading its state or stopping a daemon.
After updating an existing installation, print a conditional foreground
unlock reminder for any embedded daemon the operator stopped. Document unattended file custody, the lack of
automatic restart for embedded profiles and commands to resume after stop.
Update README and the agent specification.

Test setup, independent named profiles, binary credential round-trip, wrong
passphrase with byte-for-byte state readback, interrupted setup recovery,
corrupt/missing/insecure paths, competing leases, terminal restoration,
ordinary command behavior against an unlocked owner, and no-prompt startup
paths. Exercise launcher and quickstart with a PTY and show keychain and file
profiles keep their existing behavior. Retain a measured stripped binary
comparison for Linux x86-64. Run existing native storage and installed
qualification on the configured self-hosted platforms. Add only focused
regressions to the routine CI subset. Record actual macOS and Linux results.

## Phase 2. Verified static Linux distribution

At phase start review the exact constrained runner and release contracts.
Qualify fully static Linux x86-64 and ARM64 Rust musl builds for the CLI,
daemon and worker, including C dependencies from the current lockfile.
Choose pinned build tools and reuse the existing Linux release runner
slots to bound additional load. Inspect the actual final ELF files for the absence of an interpreter
and shared-library dependencies. Execute them in their target environments.
Avoid imposing a libc dependency through packaging or launcher checks.

On Linux, compare detected glibc with the minimum in the verified GNU manifest
before downloading GNU executables. A known older glibc selects the matching
musl target and its separately pinned manifest. Provide `--static` for explicit
selection and an explicit switch back to GNU. Preserve an existing static
installation on ordinary upgrades. On macOS, `--static` fails before downloads.
Unsupported, unreadable or mismatched assets produce bounded diagnostics.
Test the compiler minimum boundary and avoid treating a general execution
failure as proof of an old glibc. Define the
static runtime minimum and manifest grammar from
verified kernel and architecture evidence. Extend both Rust and shell parsing,
renderer, candidate inventory and automated GitHub Release publication
together. Keep older bootstrap and released manifest contracts readable.
Reuse immutable asset verification, native installer and launcher generation.
Prove same-version GNU-to-musl and musl-to-GNU switches and ordinary upgrades
preserve profiles and validate the correct variant before changing launchers.
Cover rollback and daemon ownership during a variant switch. An embedded
daemon that had to stop requires a foreground unlock.

Before publication, run both static modes with their exact candidate bootstrap
and assets as non-root, including an actual RHEL 9 userspace with glibc 2.34
and representative Linux ARM64 coverage. Exercise both embedded passphrases
and unattended file custody and live commands against a regular Marmish peer.
Verify relay DNS, trust roots and account resolution on the target userspace.
Verify unsupported selections, missing and wrong-variant assets and rollback
on failure. Preserve the existing three-platform installed end-to-end gates
and benchmark, artifact identity checks and release automation. Record a
static build benchmark alongside the GNU results. After a
qualified release, smoke-test published HTTPS installation for ordinary and
static Linux variants.
