# Offline Peer V2 Offer validation

The candidate applies to Marmish `23bc7c346dbc426901c5efa5501cad940ef3fdfb`
and its unchanged lockfile. Nostr is
`48801bf6f2f1cd55bb1729e94159946c8832a786` and MDK is
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2`. The
[phase design](../phases/peer-offer-wire-foundation.md) records the historical
source blobs and the design approval.

The independent in-memory fixture writes kind 7435, 13 and 24865 events using
the locked Nostr APIs and a literal canonical body schema. The public
inputs are the signed creation time 1,800,000,000, expiry 1,800,086,400,
carrier and seal clock offsets of −7,000 and +7,000 seconds, relay
expiration tag 21,600, relay `wss://peer.example/`, and Offer, room and
transport group identifiers filled with bytes `15`, `17` and `23`
respectively (hexadecimal). Disposable identities, signatures and encrypted
frames are created in memory for each test. The runtime fixture is never
written to the repository, developer profile, or a relay.

The vectors exercise a complete sealed Offer with and without an inviter
pin, stable signed rumor revisions across two carriers, and authenticated
routing and timing. Refusal cases cover altered signatures, IDs and
ciphertext, wrong keys, kinds and tags, canonical JSON, V1, relay constraints,
clock skew, exact TTL and checked arithmetic. The caller cap is tested using
the exact valid fixture length and one byte below. Nested limits are tested
directly where the outer size gate would otherwise reject the padded fixture
first.

## Checks on Linux amd64 with Rust 1.97.1

- `cargo check --offline --locked -p marmish-native --lib` passed.
- `cargo test --offline --locked -p marmish-native --lib peer_offer_wire`
  passed ten tests, with 666 filtered out. The focused tests took 0.11 seconds.
- `cargo clippy --offline --locked -p marmish-native --lib --tests -- -D warnings`
  passed.
- Scoped Rust formatting, `git diff --check` and manifest/lockfile drift
  checks passed.
- The committed base passed the offline ontology check with 461 source files,
  16,036 symbols and 93,986 references. The candidate ontology is checked on
  the exact staged tree during integration.
- Ripwire reported zero gating regressions. It recorded new-symbol findings
  for test-only or Serde-reached declarations, the repeated two-layer fixture
  wrapping shape, and the verifier's parameter count and length.

The verifier exists only in the native library test build. This phase leaves
production ingress, physical relay origin, Consent and Delivery, native
membership, persisted replay state and live interoperability for later
validation.
