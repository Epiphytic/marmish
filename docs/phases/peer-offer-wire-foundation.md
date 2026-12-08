# Offline Peer V2 Offer wire foundation

Design for the first part of `marmish-dwt.3.4`. Base Marmish
`23bc7c346dbc426901c5efa5501cad940ef3fdfb`. Agy Claude Sonnet approved
the offline Offer design in session `2af072b2-b05f-42aa-977e-e7d639b2ce75`.
The code review is a separate gate. This increment compiles the verifier and its fixture
only in the native library's test build. It introduces no Cargo feature,
dependency change, production module, daemon entry point, persistence or
network connection. Keystore access, Consent, Delivery, joining and Peer
admission belong to separate increments.

## Source and dependency contract

Use the following source from historical Marmish
`a71e97299a2aa3c44bdf55f6f7029586dde0f9ec`. Paths are relative to
`crates/marmish-native/src/`.

| Source and exact blob | Symbols and role |
| --- | --- |
| `peer_control_wire.rs`, `885b33816646a04453fd2a6d1bdad8e7634ef079` | `OfferWire`, `Offer`, `Flight`, `Codec::{open_offer,qualify_offer,open_authenticated,open_outer}`, `check_body`, `flight`, `validate_relays`, `valid_retention_tag`. |
| `peer_control_wire_seal.rs`, `b5075e0eb024ee2ab5361d22f8fb59e38d76db08` | Closed signed and rumor shapes, `verify_signed`, `fixed_hex`, exact recipient tags and `open_signed_seal`. |
| `peer_control_version.rs`, `d2a2ba35c6df5838cf16679c66c35ad3c1f09762` | Numeric V2 selection. |
| `peer_control_wire_tests.rs`, `7e74c4829a208845a9ba08d3278e8bbbd9836969` | Offer cases starting at lines 309, 389, 457 and 1051. Extract independent in-memory fixture support only. |

The baseline Nostr pin is `48801bf6f2f1cd55bb1729e94159946c8832a786`;
the historical lock uses `e93cc06b5624f06c21ecd8111a124176eb0c7589`. Their
`nostr/` core sources are identical. The assessed mainline dependency candidate
MDK `e402c5f1a4909348e1ccd037183280e885354d0b` uses Nostr
`4904ffb85f60178375a1dda659a61793f36f03b8`. Its inspected event, tag,
key, timestamp and NIP-44 entry-point implementations match the baseline.
Its NIP-44 v2 implementation compares the MAC in constant time. Existing
`nip59` enables `nip44` on both pins. Test on the current locked baseline.
Run the same fixtures against the candidate when its upgrade is separately
approved. No dependency refresh is needed for this increment.

The historical routing shape depends on `NostrRoutingV1` from MDK.
Keep the 32-byte signed group identifier and bounded canonical strings
as application-owned coordinates. The source of the relay-shape constraints
is MDK routing blob `bd3c55c3011b9cea72363f0e52bf61b9159e384d` on both the
historical and current MDK pins, combined with the Offer codec's stricter
canonical string/no-query rule. The verifier itself uses existing Nostr,
Serde/JSON, URL, hex and zeroize. It does not use MDK, Nostr SDK, storage,
relay adapters or environment discovery. The native library test build
continues to build its normal locked dependencies.

## Authentication and bounded parsing

The test-only verifier accepts local disposable `Keys`, bounded carrier bytes,
a required locally configured relay list, an optional expected inviter key,
and explicit local wall time. The result has a private constructor and
contains typed carrier ID/timestamp for later cursor correlation, V2,
authenticated inviter/recipient and rumor revision, Offer/room IDs, signed
transport group ID, canonical ordered relays and signed timing/replay
coordinates. Keep raw plaintext and secret keys out of returned fields,
logging, fixture receipts and documentation.

1. Enforce caller cap from 1 through 65,536 bytes before parsing. Require
   a closed signed event with kind 7435 and valid Nostr ID and Schnorr
   signature. Carrier signer must differ from recipient. Require ordered
   tags `["p", local_hex]` and `["expiration", decimal]` only. The latter
   is canonical decimal and a positive multiple of 21,600 seconds.
2. NIP-44 v2-decrypt to a closed signed kind-13 seal. Verify its ID and
   signature, empty tags, author distinct from carrier and recipient, and
   expected inviter equality if pinned. Absent a pin, successful verification
   identifies the author. A later owner decides admission.
3. NIP-44 v2-decrypt to a closed unsigned rumor with kind 24865, recomputed
   ID, author equal to seal author, and one exact local recipient tag.
   Reject non-lowercase or wrong-width hex. The body is compact canonical
   UTF-8 JSON in struct order `v,expires_at,offer_id,room_id,transport_group_id,relays`.
   Deserialize into closed fields then compare serialized bytes to input.
   V2 is explicit and numeric. Offer and room IDs are 16 bytes and
   transport group ID is 32 bytes.
4. Apply 63 KiB carrier ciphertext, 49 KiB decoded seal, 48 KiB seal
   ciphertext, 30 KiB decoded rumor and 28 KiB plaintext body ceilings.
   The signed/unsigned parser also allows at most eight tags, 128 strings per
   tag and 512 bytes per string before the narrower tag-shape checks apply.
   Wrap decoded NIP-44 byte buffers in zeroizing storage. The scope does
   not promise erasure of every parser allocation.
5. Use signed rumor time only. Require checked `expires_at = created_at + 86400s`,
   `created_at <= now + 300s` and `now < expires_at + 300s`; derive
   `replay_safe_until = expires_at + 900s`. Outer/Seal timestamps and
   expiration tag are cover and relay housekeeping. Any future stage
   admission separately enforces `now < expires_at`.
6. Validate that both signed and locally supplied relay lists are identical
   byte-for-byte in order, strictly sorted and unique, length 1 through 16.
   Each URL is at most 512 bytes, exactly its canonical parsed string,
   uses `ws` or `wss`, has a host, and has no credentials, query or
   fragment. The list comes from local configuration in a future owner.
   Fixture tests pass fixed local values. This comparison authenticates
   what the inviter signed. Physical relay origin requires a future
   owner-checked connection capability. The historical installed checkpoint
   (`peer_consent_checkpoint.rs`, blob
   `2ebcb1ee266cab5e357c3fb48fa22d3469b50798`, lines 146–174 and 582–611)
   separately bound one canonical WSS URL, owner token and carrier index.
   None of those can be minted from the result of wire parsing.

## Test evidence and exit criteria

Register one private test-only root with a focused module and tests. Generate
a historical-format golden event with known disposable signers using a
test-only writer independent of the verifier. Use a fixed clock and fixed
coverage fields and a reserved DNS host. Prefer embedding only this test
fixture's public inputs and ciphertext if a golden file makes the cross-pin
test reproducible. Verify all authenticated coordinates. Independently wrap
the same rumor twice with distinct ephemeral keys and prove the carrier
changes while the revision remains stable. No fixture calls a connector,
wallet, keychain, profile owner, or SDK subscription.

Cover valid signed V2 Offer with and without inviter pin. Accept a signed
creation time exactly 300 seconds ahead and refuse one second beyond it.
Accept 299 seconds after signed expiry and refuse 300 seconds. Refuse TTLs
one second shorter and longer than 86,400 seconds and any overflowing
deadline. Verify that a caller cap equal to the fixture length succeeds
and one byte below it fails. Refuse zero expiration, excessive frame and
body limits, malformed or duplicate keys, noncanonical body field order
and numeric type, wrong outer/seal/rumor kind, invalid
ID and signature, wrong recipient and inviter, seal/rumor signer mismatch,
tampered ciphertext, extra tags, mismatched route, duplicate/unsorted route,
oversized URL and prohibited URL syntax. Refuse V1 payloads. Confirm cover
timestamps cannot extend the signed lifetime. Assert fixed error categories
without logging wire payloads or participant coordinates. Network and
production registration remain absent from the staged diff.

Run `cargo test --offline --locked -p marmish-native --lib peer_offer_wire`
on the current repository baseline with separate build state if needed.
Run scoped formatting and Clippy, the repository ontology check, and
independent integrated code review after design approval. Record exact pins,
test counts and failure categories in sanitized evidence. This phase proves
offline Offer verification. Consent/Delivery binding to actual native artifacts,
durable custody, and installed ingress each retain separate approval and
acceptance criteria.
