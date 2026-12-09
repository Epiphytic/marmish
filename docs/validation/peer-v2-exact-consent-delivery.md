# Peer V2 exact Consent and Delivery

This offline Linux fixture advances `marmish-dwt.3.4`. The Marmish base was
`c2a548725e4a903f00848ea7e7ba4a514c30636d`, with MDK
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2` and Cargo.lock SHA-256
`9c5f7dde5c0f7d340e22dbefaa8a1c6ddb94c119011ba3e49ac8044c9b4cb0b3`.
Claude Code Opus, session `5fa5d748-5456-4202-b819-2f90f7069ac3`,
approved the [R3 phase design](../phases/peer-pending-next-exact-handoff.md)
at SHA-256 `c0e703d6afdbf11a4b46859e39e66d87c96db4fd8206863c6bc8a3c65c22c349`.
The document retains its earlier heading label to preserve the reviewed hash.
The final code review approved exact staged tree
`c4ff4419d72f4afb2fe0bb009c6d1fc9958aae33` in Claude Code Opus session
`939a3181-d0f2-4fbb-851a-1b25c4ebddf9`.
[Review record](../reviews/peer-v2-exact-consent-delivery.md)

## Observations

- The invitee staged one native Current last-resort KeyPackage in SQLCipher
  under the expected 16-byte slot. Its native credential, reference, exact
  signed kind-30443 event, and ordered publication fanout agreed with the
  fixture. The verifier refused independent genuine attempts from the wrong
  Consent author and with another account's KeyPackage before group creation.
- The founder created one group for the exact Consent package, using the
  signed Offer's transport group ID and ordered route. MDK emitted one real
  Welcome. A memory-only peel authenticated its NIP-59 sealer and source
  package event. The fixture checked separate raw-frame, signed-GiftWrap
  and normalized Welcome digests, plus the native event ID and rumor ID.
  Exact replay preserved the checked tuple. Rewrapping changed the
  carrier ID and raw digest while preserving the authenticated transcript.
- Typed refusals covered a separate, valid Consent revision, false Offer and
  package coordinates, an alternate package slot, a signed extra route tag,
  the wrong route configuration, malformed and noncanonical bodies,
  malformed and noncanonical Consent artifacts, resource ceilings, and
  skew, parent and native package lifetime boundaries. Delivery refusals used
  the actual founder to sign every case except the deliberate signer mismatch.
  The wrong-recipient case used a valid GiftWrap containing a genuine Welcome.
  The wrong native sealer and wrong native source package were independently
  rewrapped and rejected at transport provenance.
- The original recipient database was compared 50 times. The encrypted file's
  device, inode, size and digest were stable, the stage stayed free of
  WAL/SHM/rollback-journal sidecars and no descriptor retained its files.
  Two keyed read-only byte copies held the same lifecycle record, no groups,
  messages, Welcomes, processed transport IDs or pending application events.
  The native baseline contained an unset consumption marker and one durably owned
  last-resort package. The recipient's sole native session closed before
  verification. Native ingress was never invoked.

## Size and runtime

On x86_64 Linux, the final exact fixture passed in 50.31 seconds for the
author and in 34.45 seconds for the independent reviewer. Both reported
50 unchanged-original checks and two keyed read-only copies. The fixture
yields at major stages and checks elapsed monotonic time against its
90-second in-process budget. The external 420-second command timeout
with a five-second kill grace handles a stalled synchronous stage. The
fixture remains ignored in ordinary test selection.

The final exact trace with `strace --seccomp-bpf -f -qq -e trace=network`
passed in 43.41 seconds. It recorded one Unix socketpair and zero IPv4
or IPv6 socket calls. An earlier full syscall trace took 117.30 seconds
and led to the elapsed check and cooperative checkpoints.

| Delivery component | Bytes |
| --- | ---: |
| Carrier frame | 19,649 |
| Carrier encrypted content | 19,204 |
| Decrypted seal JSON | 14,087 |
| Seal encrypted content | 13,744 |
| Decrypted rumor JSON | 8,928 |
| Canonical body | 8,607 |
| Decoded signed nested Welcome | 5,969 |
| Peeled native Welcome payload | 1,357 |

```sh
timeout --kill-after=5s 420s cargo test --locked --offline -p marmish-native --lib \
  peer_offer_wire::consent_delivery::fixture::peer_v2_exact_consent_delivery_native \
  -- --ignored --exact --nocapture --test-threads=1
cargo test --locked --offline -p marmish-native --lib peer_offer_wire:: -- --test-threads=1
cargo clippy --locked --offline -p marmish-native --all-targets --features installed-checks -- -D warnings
rustfmt --edition 2024 --config skip_children=true --check crates/marmish-native/src/peer_offer_wire.rs crates/marmish-native/src/peer_offer_wire/consent_delivery.rs crates/marmish-native/src/peer_offer_wire/consent_delivery/fixture.rs
uv run --offline --locked --project tools/code-ontology python tools/code-ontology/index.py check
git diff --cached --check
```

The final Offer cases passed 10 of 10 for the author and reviewer.
Strict native all-target Clippy with `installed-checks`, scoped formatting,
staged whitespace and the staged ontology check passed. The optional
Ripwire quality delta reported structural duplication and dead-code
heuristics in the isolated fixture. These include parallel validation and
independent producer code, and test functions exercised by the exact run.

A broad author native-library run on an earlier candidate finished with
642 passed, 31 failed and six ignored. The failing Stream, installer and
preflight cases reported missing files during subprocess fixture setup.
Four representative Stream cases passed individually in a separate
baseline run. The final focused Peer checks above passed. The broad suite
was not rerun on the final tree.

## Limit

The fixture qualifies wire and transport-provenance coordinates for the
reviewed custody successor. A separate corrupted-Welcome case remains
unqualified. Live peer operation, installed invitation handling,
relay-origin authorization, MLS membership acceptance, Pending ingress,
durable replay fencing and retirement require separate qualification.
