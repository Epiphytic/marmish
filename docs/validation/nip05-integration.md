# Identifier onboarding reapplication to current master

This increment reapplies reviewed commits `3aed3a37` and `e9cd49ff` to source
`f61b87783e9394d6a6b252870b1408806b6f9362`. Its independently approved scope is
`marmish-dwt.3`, Agy design session `8fa4f588-2402-4204-ae63-068ad3a287fb`.
The historical [source review](../reviews/nip05-onboarding.md) is provenance,
not approval of these integration changes. Integrated code review is required
before publication.

## Compatibility changes

The original monolithic CLI dispatch is adapted to the existing shared handlers.
Publication has an exact client-only assembly route. Ordinary setup retains
its existing role availability; identifier setup rejects daemon and SRV use
before profile access. Added regression tests cover wrong-command rejection,
role rejection without state access, canonical bare-npub and npub@relay parsing,
and existing mode selection. The Oddlang graph and hold are unchanged; no new
Oddlang onboarding qualification is claimed.

The transport conflict retains master's complete `RelaySink` and WebSocket
close/flush, cancellation and frame-limit behavior. The additions expose the
reviewed private HTTPS/TLS stream seams and a separately isolated Arti directory
stream. Relay startup is factored into the same bounded helper while retaining
master's connection timeout, limits, disabled reconnect and notification bound.
The ready-profile helper preserves the existing Keychain authorization entry
point's rejection order: a ready file-backed profile returns
`keychain_profile_required` before runtime-path validation. The onboarding entry
point still permits either backend. A bounded child-process regression with a
child-only long `TMPDIR` checks both exact categories and an unchanged manifest.
No socket resolution, installer, worker or command authorization changes occur.

The only manifest additions are the original reviewed pins: Hyper `1.11.1`
(client/http1), hyper-util `0.1.20` (tokio), http-body-util `0.1.5`, test-only
rcgen `0.14.8` (ring), and serde_json's `raw_value` feature. The exact lock adds
those packages and their transitive http-body, want, try-lock, x509-parser,
oid-registry, yasna and bit-vec packages; existing ASN.1/DER packages gain the
required time/num-bigint edges. Existing package versions and MDK/Nostr source
pins are unchanged. Locked offline checks succeed. The original automatic
self-hosted `interactive-core` workflow is deliberately omitted: CI and runner
policy changes are outside this increment.

## Local validation

Linux AMD64, Rust 1.97.1, isolated Cargo target, unoptimized debug/test builds:

- Locked library check passed.
- Restored `profile_` fixture filter: 22 passed, including owned loopback HTTPS,
  certificate/hostname rejection, response limits, signed metadata verification,
  local relay acquisition and signature-preserving publication round trip.
- Native CLI-related tests run serially: 58 passed. Exact assembly tests: seven
  passed, including three new compatibility tests.
- Setup tests with ignored controlling-terminal case explicitly enabled: 11
  passed. These include full-key typed approval, shortened-key refusal, EOF,
  config commit, replacement refusal and preservation of the existing config.
- Native transport tests: 18 passed, including existing close/frame/route checks.
- Identity tests: 23 passed, including the error-order regression and its
  separately bounded child process.
- Strict scoped Clippy (`--lib --tests -- -D warnings`) passed.
- All default native binaries built; installed-checks binaries passed locked
  offline compilation (not installed/live qualification).
- Separate `setsid -w` native CLI processes without a controlling terminal
  completed disposable file-backed setup, then refused identifier setup and
  profile publication without confirmation. Explicit public consent with an
  invalid email also refused before network use. All three checks required
  exit 1, empty stdout, the exact closed error category and byte-identical
  original config. Owned private state was removed afterward.

The initial broad parallel `cli::` filter also selected command_cli/stream_cli:
64 passed and the unchanged finite-stdin test timed out a valid binary read
(its bound is two seconds). Its exact isolated rerun passed, and the subsequent
58-test serial run passed. No stdin implementation or test limits were changed.
This is recorded as a parallel-run failure rather than a clean first-pass suite.

Scoped formatting of the changed Rust modules passed. Repository-wide formatting
also reports existing formatting in MDK tests and installed-matrix code; those
unrelated source lines were left unchanged. The staged ontology was regenerated
and its final staged-tree check passed.

The current benchmark fixture measured 100 successful loopback HTTPS samples,
zero failures: p50 1392µs, p95 1962µs, p99 2246µs. Two hundred signed metadata
verification samples had zero failures: p50 168µs, p95 174µs, p99 188µs. Timings
exclude DNS/WAN/Tor and are not public-service performance claims.

Ripwire's quality delta is not clean: it flags original reviewed parser/helper
clones, the expanded command enum and new-symbol complexity. Several attributions
collide on common symbol names (`publish`, `setup`, `now`) in unchanged files.
The report is available to the integrated reviewer; this increment does not
refactor unrelated code or weaken explicit parsing to satisfy a structural score.

No public metadata was published. No external directory or relay fixture was
used. macOS, ARM64, live Tor-directory lookup and installer qualification are
not covered by this local run. The historical test-only seams remain under
`cfg(test)` and do not change production routing or credential use.
