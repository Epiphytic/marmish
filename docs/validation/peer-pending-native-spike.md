# Peer Pending native qualification preflight

The offline qualification stopped at the single-use KeyPackage gate. No
fixture reached execution. The published Marmish baseline was
`2805eed7f6f47cd5b6ab9ac9be360409f92ea96f` with upstream MDK
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2` and a clean tracked tree.
Reviewer session `9e8383d3-5e3e-44bf-a44d-9c93d9f36c59` approved the
bounded preflight and test-only fixture. Its C3 acceptance criterion requires
the original package to disappear from the durable bundle inventory on
a successful ordinary Peer join.

## Source evidence on the locked tree

- The intended Peer-purpose fixture is an ordinary two-account Current
  group with name `marmish/peer/1/<room-id>`, description
  `marmish-peer/1 peer transport`, the default group components, and
  `NOSTR_ROUTING_COMPONENT_ID` carrying the signed route coordinates.
  `marmot-session/src/session.rs:1184` and the existing Marmish group fixture
  establish that the create input accepts that name, description and
  application component data. The Peer-purpose group was not launched.
- `marmot-session/src/session.rs:594–599` calls the engine's
  `fresh_key_package`. `cgka-engine/src/engine.rs:4416–4418` delegates
  to `do_fresh_key_package`; `cgka-engine/src/key_package.rs:478–518`
  builds the package with `last_resort=true`, including when staged by
  `cgka-engine/src/maintenance.rs:194–206`. The contract at
  `cgka-engine/src/key_package.rs:526–541` explicitly says OpenMLS
  retains these private bundles on Welcome. The durable inventory at
  `cgka-engine/src/key_package.rs:85–129` enumerates usable owned bundles
  and excludes sibling-issued references. It does not consult the last-resort
  consumption marker.
- `cgka-engine/src/private_key_packages.rs:425–459` is a distinct sibling
  issuance path and calls the private single-use builder. At
  `cgka-engine/src/group_lifecycle.rs:1536–1557` normal Delivery accepts
  only a bundle with no sibling issuance record. The sibling path checks
  that the issuing record matches the sending sibling slot and package
  reference. It is not an ordinary Peer invite.
- `cgka-engine/src/group_lifecycle.rs:1940–1981` writes the processed
  Welcome, pending receipt and package lifecycle within the native join
  transaction. `traits/src/maintenance.rs:529–578` records consumption
  by matching the native reference against the current, pending or
  retained entry. This lifecycle marker and the private bundle inventory
  are separate. In the historical narrower proof, Marmish
  `a71e97299a2aa3c44bdf55f6f7029586dde0f9ec`
  `crates/marmish-native/src/peer_staged_proof_tests.rs:889–893`
  checked the pending consumption marker and exact reference. It did not
  assert that native join removed the last-resort bundle.
- The locked derivation of the welcomer is
  `cgka-engine/src/group_lifecycle.rs:1688–1700`: the engine reads the
  validated account of the leaf from the staged OpenMLS Welcome. The
  transport signer comparison at that location concerns dated resets.
  The fixture did not run the differing-seal negative.
- Storage feature inspection with
  `cargo tree --offline --locked -e features -p marmish-native -i storage-sqlite`
  returned only `storage-sqlite/default`; the session dependency has
  `test-support` separately. The SQLCipher FULL path is source-inferred
  from `storage-sqlite/src/base/connection.rs:1562` under the requested
  options. No storage process was launched to check DELETE, FULL, WAL
  refusal, descriptor closure, or reopen.

There are no run measurements for packet sizes, database size, timing or
peak memory. No code, manifest, Cargo.lock, key, database, network connection,
or installed behavior changed. The next design decision is whether to use
an upstream ordinary one-time KeyPackage API or deliberately isolate a
temporary last-resort KeyPackage and qualify the lifecycle marker plus its
owner-managed retirement. Either approach changes the approved gate and
requires its own review and exact-source test. Past qualification for a
different MDK resolution does not qualify this baseline.
