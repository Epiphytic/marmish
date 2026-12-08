# Peer Pending retained KeyPackage qualification

Linux offline qualification for `marmish-dwt.3.4` from Marmish
`2805eed7f6f47cd5b6ab9ac9be360409f92ea96f`, with locked upstream MDK
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2`. Claude Code Sonnet first reviewed
R5 in session `dbf45ffa-5656-4066-aa3d-2ee40002cefd`. We resumed that same
session for the [exact R6 design](../phases/peer-pending-native-retained-package-r6.md).
The resumed reviewer verified SHA-256
`2cc387c25550748bdb97e5a1712b37786154d34bae1cc4580c5809c3b9d40828` and
returned `APPROVE`, closing the three R5 findings. The pinned R6 text
preserves its pre-review wording about awaiting review.

The [R4 preflight receipt](peer-pending-native-spike.md) preserves the
single-use gate that stopped execution of the prior design. The
[R4 baseline design](../phases/peer-pending-current-base.md) and preflight
receipt are unchanged input anchors. Their SHA-256 values are
`711cac6fc3dce132295b5d0a2f44e3c6a364197645cfc3d9450b69364f731a6b` and
`2f2659da3345de003e765cf132de13d06a6665729f176cd8ad1b19eac221cad5`.
Agy Claude Sonnet session `9e8383d3-5e3e-44bf-a44d-9c93d9f36c59` approved
the earlier bounded preflight and test-only plan. Its later production
sections remain proposals.

## Observations

- The signer produced a valid kind-30443 event for the exact `peer-probe-slot`
  and its lone zero-attempt fixture endpoint. Reopened prejoin stores held
  the exact original unconsumed artifact and sole last-resort bundle. The
  injected case clock was within the native lifetime and production event
  skew bound. The nonhex slot and unseeded staging store can omit the
  production device tag, so the observed artifact sizes are fixture-specific.
- Native join persisted the exact `Processed` transport message, a singleton
  `GroupJoined` receipt and the same sole last-resort bundle with its exact
  pending lifecycle entry marked consumed. Both the expected founder and a
  distinct NIP-59 sealer qualified against the authenticated MLS welcomer.
  A genuinely different MLS founder joined and consumed under native rules,
  then failed local qualification.
- The cold readback permitted the session's buffered delivery of the exact
  previously persisted `GroupJoined` receipt. The following drain was empty.
  Durable state matched before and after readback, and publication, outbound
  queue and convergence effects were empty. This distinguishes observable
  receipt replay from generation of a new distinct application effect.
- Mutated and wrong-recipient candidates were refused before native ingest.
  The strict fixture peeler rejected the changes independently. The real
  peeler for the isolated original recipient also refused the gift addressed
  elsewhere. Local membership, processed transport state and package
  lifecycle remained unmodified.
- A separately founded group used the same package bytes and authored event
  ID in its founding input. Its Welcome could be peeled for the same
  recipient, carried the same transport event-ID claim and had a distinct
  payload digest. The owned fence refused it, exact replay, cross-stage
  ingress and altered message identity. The fixture asserts the native call
  count. The application receipt continuity and consumed marker are local
  native observations. Independent extraction of an MLS package reference,
  reuse through native ingress and native duplicate disposition are outside
  this run.
- Cold admission checked a private byte copy with keyed schema access and
  DELETE journal mode. Wrong-key copies failed SQLCipher admission. The WAL
  case exercised the same DELETE admission check and refused the closed
  original without changing its bytes. SQLCipher
  FULL comes from the locked source applying the requested options. Serial
  test execution enabled descriptor checks on closed originals and copies,
  sidecar absence, and socket comparisons before and after each stage. The
  fixture resolves the temporary root before creating stage paths so those
  checks work when `TMPDIR` is a symlink.
- Owned retirement rechecked path, device, inode, length and digest, then
  unlinked and synced the private parent. A replaced inode was refused and
  left in place beside the retained original until independent fixture
  cleanup. The simulated lost result retained its controller witness in
  memory. The run does not measure power-loss durability, crash recovery,
  secure erasure or remote group exit.

## Commands and scope

The dedicated target directory and offline lock isolated the run from other
jobs. The fixture is ignored by default and requires explicit serial opt-in.
The test executable was obtained from the package-only Cargo no-run JSON
output and run serially under a 420-second watchdog with a 5-second
forced-kill grace. A default invocation reported one ignored test. The
opt-in run used a symlink to an owned temporary directory and verified
that the directory was empty before cleanup. The run used no relay, DNS,
ordinary profile, keychain or production ingress.

```sh
export CARGO_TARGET_DIR=/tmp/marmish-peer-r6-target CARGO_BUILD_JOBS=4
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo test --offline --locked -p marmish-native --lib --no-run --message-format=json-render-diagnostics
timeout --kill-after=5 420 "$fixture_binary" peer_pending_native_probe::peer_pending_native_retained_package --ignored --exact --nocapture --test-threads=1
cargo check --offline --locked -p marmish-native --lib
cargo tree --offline --locked -p marmish-native -e normal,features,dev -i storage-sqlite
rustfmt --edition 2024 --check --config skip_children=true crates/marmish-native/src/lib.rs crates/marmish-native/src/peer_pending_native_probe.rs
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
```

The test feature tree resolved `storage-sqlite/default` only. The normal
edge selection is needed to display the inverse dependency. The separate
session dev feature was `marmot-session/test-support`. The scoped formatter
passes. Workspace formatting still reports baseline differences in
`crates/marmish-mdk/src/tests.rs`, `crates/marmish-native/src/installed_matrix.rs`
and `crates/marmish-native/src/installed_matrix_publication_tests.rs`.

The implementation adds a private Linux test module. The observed custody
and retirement semantics support subsequent design work. Installed Pending,
durable controller ownership, production origin evidence, the full Peer
consent transcript, active authorization and remote membership removal
still require separate acceptance evidence.

## Measurements

The focused opt-in test passed in 125.64 seconds of external wall time, with
125,640 ms measured inside the fixture and 66,956 KiB peak RSS. Strict
workspace Clippy and the non-test library check passed. All artifact sets
were below 64 KiB and closed stage databases were below 16 MiB.

| Case | Disposition | MLS package | Signed event | MLS Welcome | Transport payload | Combined | Closed stage |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Expected MLS founder | Cold qualified | 450 | 1,221 | 1,328 | 5,969 | 8,968 | 2,146,304 |
| Unrelated transport sealer | Cold qualified | 450 | 1,221 | 1,328 | 5,969 | 8,968 | 2,146,304 |
| Wrong MLS founder | Joined, then failed local qualification | 450 | 1,221 | 1,328 | 5,969 | 8,968 | 2,146,304 |
| Mutated payload | Refused before native ingest | 450 | 1,221 | 1,328 | 5,969 | 8,968 | 2,129,920 |
| Wrong recipient | Refused before native ingest | 450 | 1,221 | 1,328 | 5,969 | 8,968 | 2,129,920 |

Sizes are in bytes. For pre-ingest refusals the MLS Welcome size refers to
the original valid artifact and the transport size to the refused payload.
