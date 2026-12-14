# Static Linux distribution and installer selection

Phase 2 of the [embedding and distribution plan](embedded-keyring-and-static-linux.md),
tracked by `marmish-jak`. This design depends on the reviewed embedded keyring
increment. A source change leaves the public installer pinned to its existing
release. A separately authorized version transition runs the normal qualification
and GitHub Release workflow, which cuts over the public installer after publication.

## Asset and bootstrap contract

| Platform | Existing asset target | Static asset target |
| --- | --- | --- |
| Linux x86-64 | `x86_64-unknown-linux-gnu` | `x86_64-unknown-linux-musl` |
| Linux ARM64 | `aarch64-unknown-linux-gnu` | `aarch64-unknown-linux-musl` |
| macOS ARM64 | `aarch64-apple-darwin` | n/a |

Each target has its own immutable manifest and four current payloads, for 25
release assets in total. Keep asset names, manifest grammar version, explicit
signing status and release metadata schema. Each static executable must report
its own musl target from Cargo's `TARGET`. For musl targets use `signing none
notarized=no` and the exact line `minimum libc=static`. Parse that literal only
for a known musl target. Keep the existing numeric minimum grammar for GNU and
macOS assets. The static record reports independence from a system libc, with
the ELF checks binding that claim. A UBI test confirms the RHEL 9 userspace and
records the actual host kernel separately. Evidence on a real
[RHEL 9 series kernel](https://access.redhat.com/kb/3078) or a VM on one is
needed to claim qualification for that kernel series.

Add mutually exclusive `--static` and `--dynamic` flags to
`scripts/install-native.sh`. With neither flag, preserve an active musl
installation and otherwise select GNU when the host meets its verified glibc
minimum. macOS keeps its usual selection and rejects both Linux variant flags
before downloads. Combine variant selection with existing `--quickstart` and
`--key-storage` flags. Use fixed GitHub Release routes or `--asset-dir`.

On the default GNU route, fetch and authenticate the pinned GNU manifest and
validate its target, version and minimum before fetching a payload. Parse
optional `getconf GNU_LIBC_VERSION` with bounded decimal components. An equal
or newer version selects GNU. A strictly older version selects the pinned
musl manifest and payloads without downloading GNU payloads. A missing or
invalid musl pin, missing payload, wrong manifest, bad digest or failed
probe fails before native installation. Explicit `--dynamic` with known old
glibc fails and points to `--static`. Unknown, malformed or unavailable
`getconf` continues the GNU path, suggesting `--static` if the runtime
probe fails. Keep existing failure classifications. General runtime errors,
including noexec, never trigger automatic fallback.

The shell uses `readlink "$prefix/current"` only for provisional routing and
a selector snapshot. A relative `versions/<valid-version>-<same-arch-musl-target>`
routes musl, using the same version grammar and bound as release validation.
All other selectors provisionally route GNU. Never execute or traverse an old
launcher to discover the variant or evaluate receipt data in shell.

For an implicit Linux install, pass the verified CLI a preserve policy.
Normal preservation accepts the same active target or a verified fresh or
legacy install. Only the confirmed below-minimum branch uses a compatibility
policy. It requires a musl incoming target and allows a fresh or legacy
install with an absent selector, or an upgrade from the architecture-matched
GNU target with the exact provisional selector snapshot. Pass the snapshot
as data and validate its lexical shape in native code. Under the existing
prefix lock, recover first. Then reread the receipt, verify launcher bindings,
and validate the exact current symlink and active manifest against the
receipt. An active receipt requires the corresponding selector. Check the
policy and snapshot before writing any new install transaction. A concurrent
change or recovery that invalidates the provisional route returns
`install_variant_changed` with instructions to retry. Existing recovery may
finish or roll back its previous transaction. A policy mismatch starts no new
transaction and leaves the recovered selector, launchers, generation and
slots in place. Reject malformed or inconsistent native state through
normal validation. Only explicit flags use the unrestricted existing variant
switch path. Provenance and filesystem checks still apply. Scope the policy
flags to installing incoming assets. Native `install --select VERSION`
still selects for the running launcher's compiled target.

The installed slots already key by `version-target`, including transaction
selectors and immutable version receipts. Expand only the allowed target set.
Keep same-version variant switches and version downgrades subject to existing
asset verification and transaction recovery. Install does not inspect profile
contents or stop a running daemon. If a new invocation must take ownership
using the switched variant, stop the current daemon through existing CLI
controls, switch then start again. Embedded profiles require a direct foreground
unlock after stop. Demonstrate install with a live owner leaves ownership and
the in-flight request alone, and that an explicit stop/restart exchanges binary
variants while preserving profile identity and stored data. Use a staged path
for switch checks with no shared installation or real profile mutation.
An older v0.3.2 installer cannot read an active musl receipt or recover a
transaction that references a musl slot. Switch back to GNU with a current
installer and let its transaction finish before using the older installer
on the same prefix. An inactive musl slot is retained and is outside the
older receipt and recovery target checks.

The renderer and independent release replay accept five pins in the full release
layout. Require the exact placeholders `@MARMISH_SHA_AMD64_MUSL@` and
`@MARMISH_SHA_ARM64_MUSL@` in the assignments to `sha_amd64_musl` and
`sha_arm64_musl`. Add an explicit renderer `--with-static` flag and have full
release and independent reproduction pass it. The existing three-target streaming candidate
can continue rendering without it. That fixture replaces both static pins with
empty strings and the shell refuses `--static` as unavailable. One empty pin or
an invalid nonempty pin is a malformed template. An unset pin cannot be omitted
from a full rendered release. Resolve base versus static bindings from the exact
immutable template in the ontology verifier. Require exactly one occurrence of
each selected placeholder, canonical assignments and exact byte reproduction.
Each published manifest pin is exactly 64 lowercase hexadecimal characters.
Published static-capable templates always require nonempty static pins. Continue
accepting the four substitutions of prior tagged releases so the current public
`scripts/install.sh` remains valid as the new template ships. Update the native
HTTPS verifier to derive the exact pin set from the selected tagged template.
Keep three existing HTTP matrix cells and add Linux static cells for five-pin
releases. Use the validated full target set for release asset inventory and
report rollup. Other tools that reconstruct template bytes must retain their old
fixtures and add the explicit static layout only if they consume it.

## Building and qualifying the assets

Use the repo's pinned Rust toolchain and `--locked --release --target` with
explicit `+crt-static` for only the new musl targets. The package phase includes
CLI, daemon, worker and the musl build's packager. The packager is CI-only and
probes that build's `release-info` tuple from final bytes. All three runtime
executables must pass architecture checks and `readelf -lW`/`readelf -dW`
inspection with no `PT_INTERP` or `DT_NEEDED`. Check the exit statuses of the
inspectors as well as the absence of those records. Run the executables as
non-root so genuine loader, worker spawn and account behavior is exercised.
Keep vendored SQLCipher/OpenSSL, `ring`, rustls/webpki and the embedded oo7
backend in the normal feature set. Continue to allow native Secret Service on
Linux when present, and qualify embedded and file custody when it is absent.

Preferred native C toolchain is [official Zig 0.15.2](https://ziglang.org/download/)
using scoped `zig cc -target <arch>-linux-musl` and `zig ar` wrappers for this
Cargo target. Use the matching compiler archive with fixed SHA-256 and download
size bounds from the [Zig release index](https://ziglang.org/download/index.json).

| Runner | Archive bytes | SHA-256 |
| --- | ---: | --- |
| Linux x86-64 | 53733924 | `02aa270f183da276e5b5920b1dac44a63f1a49e55050ebde3aecc9eb82f93239` |
| Linux ARM64 | 49471996 | `958ed7d1e00d0ea76590d27666efbf7a932281b3d7ba0c6b01b0ff26498f667f` |

Verify size and SHA-256 before extraction into a private job root. Scope
`CC_<target>` and `AR_<target>` to Zig for C compilation and archive creation.
The C wrapper supplies the only Zig target, strips the exact redundant
`--target=<rust-target>` injected by the build tooling, rejects conflicting
target arguments and adds `-fno-sanitize=all`. Use the system C driver as
`CARGO_TARGET_<TARGET>_LINKER` with `+crt-static` and
`-C link-self-contained=yes` for the native Rust final link, which uses
Rust's bundled musl CRT. Keep flags target-scoped for host build tools.
Record compiler versions and flags. Verify the full C closure, including
vendored OpenSSL, ring and SQLCipher, on both architectures. The local x86-64
link probe leaves two unresolved `renameat2` calls. Use `SYS_renameat2` in
`crates/marmish-engine/src/platform/linux.rs` and
`crates/marmish-native/src/native_install_fs.rs`, matching the existing
copy-files syscall pattern and preserving atomic `RENAME_NOREPLACE` and
errno handling. Use the `timespec.tv_sec` field directly in `copy_files.rs`
to preserve the 64-bit timestamp and avoid the deprecated musl
`libc::time_t` alias. Retain dependency licenses and include required musl
and compiler support notices. Record stripped asset size and build time.
Use an isolated target directory and one bounded Cargo build for all four
executables.

Use the [Red Hat UBI 9.8 image index](https://registry.access.redhat.com/v2/ubi9/ubi/manifests/sha256:87f66688da4e206d5a1877088626c542288a5ccd97898cf363b588d57817e6be).
Verify the amd64 child `sha256:e43cb585942232ae19e9f351f01fa543038f289a4479ab4e3166eff7fc3ad0d8`
and ARM64 child `sha256:9718100ff7217efa5ca60124454e008f03c5c49bf6b7bdde259f79e020b77c4d`.
Run natively on both architectures and assert glibc 2.34 with guest
`getconf`. An unprivileged local amd64 UBI root with bubblewrap already
reproduced glibc 2.34. Prove fixture startup, non-root uid, PTY and WSS on
both hosted runner architectures before counting qualification. A CI-only
host PTY driver can orchestrate the guest. Execute as an unprivileged account
with a real passwd entry, private home, read-only candidate inputs and an
isolated writable test directory. Run product children with `env -i` and
explicit runtime values for PATH, HOME, USER, LOGNAME, locale and scratch
paths as needed. Limit guest mounts to the verified root, needed proc/dev,
explicit read-only inputs and fixture scratch. Keep host home, credential
files, inherited CI variables, host sockets and the checkout outside the
guest. Use disposable runtime identities. The product path needs only its
existing shell utilities.

Run paired static and GNU instances with disposable keys, a qualified GNU
peer on the same runner or its qualified GNU userspace, and the existing
explicit release test relay. Verify WSS using DNS, normal trust roots and
`--tor off` for this test, local account and worker resolution, and real
command execution with exact input/output and an exit status using a static
server and using a static client. Run both `file` and `embedded` setup via the
actual bootstrap under a PTY. Verify the locked foreground handoff and the
file backend's unattended startup. Verify that UBI selects static by default
with both candidates available. Musl account resolution uses its native
passwd implementation. Document the need for a local passwd entry and qualify
that behavior without promising glibc NSS plugins. A DNS result, successful
relay publication, mock command or `release-info` probe alone does not pass
the runtime gate. Record bounded startup, command latency and fixed binary
stream transfer throughput against the GNU result on the same runner/relay.
Keep the existing three-platform full benchmarks and all installed release
cohorts. Do not add a general static matrix to routine pull request CI.

## Candidate jobs, publication and evidence

Keep the current protected `master` release eligibility and hosted matrix.
The existing native package job for each Linux architecture builds GNU first,
then runs required static build and upload steps on the same runner. Render
waits on the existing package and installed-tool jobs and combines all five
product artifacts. Each existing Linux installer job runs normal quickstart
first, then performs its required UBI fixture and uploads its separate static
qualification report. Keep existing macOS and provider slots, job names and
dependencies. Static steps are Linux-only and propagate failure through their
parent gates. Adjust those slots' bounded timeout only as justified by the
added work. This adds no concurrent runner slots. Use the release workflow's
existing first-party eligibility, verified immutable source, read-only
permissions, credential-free checkout and private scratch discipline.
Self-hosted admission is currently limited to `native-installed-qualification.yml`
and `streaming-candidate.yml`. Reuse the hosted release slots without changing
that policy, requesting new runner permissions or exposing publish credentials.
Both Linux slots must actually pass before a static release.

Use a new exact `MARMISH_CANDIDATE_LAYOUT: split-static-v2` marker in the
protected release workflow. Read the regular workflow blob from the exact
immutable candidate Git tree and validate the single layout marker in its
top-level workflow environment. Reject unknown or duplicate markers. Retain
the allowlisted legacy/no-marker and `split-v1` meanings.
Validate the existing exact package and installer matrix job names as the
required GNU/static producers, together with the rest of the closed job set.
The distinct required static artifacts and successful producer jobs must
belong to the same run and attempt. Use
`v02-candidate-<musl-target>-<run>-<attempt>` for each five-file
product artifact and `v02-static-qualification-<musl-target>-<run>-<attempt>`
for one bounded `static-qualification.json` report per target. Embed the
source/version/target, run/attempt, bootstrap digest, static and GNU manifest
digests, image digest, sanitized glibc and kernel details, ELF assertions,
verified behavior, bounded timings and cleanup result. Verify exact keys, true
checks, finite numeric ranges, the exact pin values and mutually consistent
tuples, and retain only sanitized records. Report identities, relay secrets,
captured command text, provider output and terminal bytes must stay private.

`release-schema.mjs` and `release-candidate.mjs` keep the canonical historical
three-target record and add a closed schema revision identifying the five-target
layout. Exact asset, job, artifact and report sets all come from the identified
layout. Keep size bounds per artifact and asset, and establish a measured
aggregate bound for the larger layout. Validate the new Linux minimum against
the exact expected target. Keep the diagnostic/caveated v0.3.0 scope restricted
to its historical sources. In `v02-publish.yml`, candidate inspection and
independent replay must bind both static reports and all asset hashes before
publisher access. Continue running existing familiar full installed gates and
benchmark with their original three roles. The writer only consumes verified
inventory and reproduced bootstrap as data, creates the immutable GitHub
Release and advances the installer. Preserve old release recovery, no-version
skip behavior and exact byte checks. No changes to Radicle credentials or
GitHub publishing permissions. Verify source publication separately.

## Acceptance tests and implementation split

- Runtime and installation engineer owns `native_manifest.rs`, `native_release.rs`,
  `native_install.rs`, its tests, CLI binding and `scripts/install-native.sh`.
  Prove GNU default at and above the verified minimum, automatic static one
  step below and in UBI, explicit static, unknown glibc and unrelated probe
  errors, missing and tampered pins, same-version variant switches, ordinary
  variant preservation, and valid same-variant rollback.
  Test an in-flight switch, concurrent variant toggles in both directions, an
  unrelated selector, missing/unsafe paths, rejected
  manifest or binary and interrupted native transaction. Check release-info,
  `install-status`, exact launcher targets, generation and profile data. Use
  both real platform binaries when testing their actual selectors. Preserve
  the pre-existing non-static platform and v0.3.2 installer expectations.
- Linux portability and build/qualification engineer owns the two
  `renameat2` call sites and the timestamp adjustment in `copy_files.rs`,
  the static build wrapper, isolated UBI/live fixture and
  `v02-release.yml` jobs. Record the toolchain proof,
  platform/runtime checks, exact report and disposal of private state. Check
  both architectures. The release gate requires actual passing evidence.
- Release-verification engineer owns `tools/v02-actions` layout, schema, source
  digest path list and verifier tests and the HTTPS/ontology pin consumers.
  Cover historical three-target validation, static render repro, missing or
  swapped variants, malformed pin layouts, failed/static skipped jobs, false
  report fields, attempt/source substitution and extra artifacts. Validate the
  phased workflow trust policy against preserved permissions, event paths and
  artifact provenance requirements. Match workflow job names and harness hash paths with
  the build engineer. Run `sh -n`, actionlint, Node and Python tests.
- Integration updates README and agent specification. Record the local and
  runner validations, unresolved compatibility limits, reviewed source and
  static versus GNU measurements. Stage and regenerate the ontology before
  final checks and review. Phase source completion requires review, exact-tuple
  validation, both mirror pushes and honest evidence. Public smoke tests of
  HTTPS `--static` and default install follow a qualified authorized release.
