# Peer V2 stage-bound Pending ingress

The private Linux fixture advances Beads `marmish-dwt.3.4` from the
[offline Consent and Delivery proof](peer-v2-exact-consent-delivery.md).
The base is `3a611d625b147a7cf868284414da67e2c63ff12e` with locked MDK
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2`. Claude Code Opus approved the
[phase design](../phases/peer-pending-stage-bound-ingress.md) at SHA-256
`83b4b550d2e9175a1468b2d7b5c631ec47b3fd79275c46d6d69f5593b31b6eaf`
in plan session `47365f96-7ed3-4f66-9439-10cfcad5c03e`.

## Observed outcomes

- The acknowledged controller commit permitted exactly one real locked-MDK
  ingest. The controlled AccountInbox input yielded one unconfirmed
  `GroupJoined`. A single cold keyed readback verified the exact joined group,
  founder, state and loaded records on the original stage. The local proof
  kept the controller charge.
- With acknowledgement withheld after the real controller SQLite commit, the
  fresh owner became unusable. Reopening under the same exclusive lease
  observed the charged `JoinStarted` row. This case made zero native ingress
  calls and retained the unjoined stage.
- Admission and use check the signed Offer, Consent and Delivery coordinates,
  stage witness, transport source and Welcome provenance. The fixture uses
  disposable accounts and keys, separate SQLCipher files for the controller
  and native stage, and injected AccountInbox metadata without an endpoint.

## Linux checks

The exact opt-in fixture finished in 75.34 seconds under
`strace --seccomp-bpf -f -qq -e trace=network`, with one Unix socketpair
and zero IPv4 or IPv6 calls. The default Offer suite passed ten tests
and ignored both opt-in tests. The separate retained-custody proof passed
in 104.90 seconds, including three reopen states, four start-fault outcomes
and zero native calls. Strict all-target Clippy with `installed-checks`
and scoped rustfmt passed. Whole-package rustfmt continues to report
pre-existing differences in the two installed matrix source files.

```sh
timeout --kill-after=5s 420s cargo test --locked --offline -p marmish-native --lib \
  peer_offer_wire::consent_delivery::fixture::stage_bound::peer_v2_stage_bound_pending_native \
  -- --ignored --exact --nocapture --test-threads=1
cargo test --locked --offline -p marmish-native --lib peer_offer_wire:: -- --test-threads=1
cargo clippy --locked --offline -p marmish-native --all-targets --features installed-checks -- -D warnings
```

The fault is a controlled loss of the reply after a real commit, followed by
close and reopen with the surviving harness. Installed Peer enrollment,
cross-database crash atomicity, confirmation, activation, expiry, and
retirement require separate qualification.

The preceding R3 exact proof passed in 60.50 seconds with 50 unchanged
original checks and two keyed read-only snapshots. The separate baseline
library rerun used the exact parent test binary, an isolated target and
four test threads. It exited zero after 796.88 seconds with 673 passed,
zero failed and six ignored. The previous subprocess fixture setup
failures did not reproduce. This broad result applies to the exact parent.

The independent Opus review of the initial candidate ran the new test in
a network namespace in 77.5 seconds and the R3 regression in 45 seconds.
The reviewer also passed strict Clippy and the ten Offer tests.

The final code incorporates the reviewer's two assertion changes. The
author passed the final exact fixture in 50.89 seconds and strict Clippy.
The reviewer passed the same fixture in 52.75 seconds with an isolated
network namespace and independently passed strict Clippy.
[Review record](../reviews/peer-v2-stage-bound-ingress.md)
