# Peer Consent and Delivery fixture review

Claude Code with Opus approved exact staged tree
`c4ff4419d72f4afb2fe0bb009c6d1fc9958aae33` on base
`c2a548725e4a903f00848ea7e7ba4a514c30636d` on December 9, 2026, in
auto-mode session `939a3181-d0f2-4fbb-851a-1b25c4ebddf9`. The reviewer
verified the index before and after the tests and made no edits.
Agy with Gemini 4 Neon High could not run the required headless tools.

The reviewer checked the [approved design](../phases/peer-pending-next-exact-handoff.md)
at SHA-256
`c0e703d6afdbf11a4b46859e39e66d87c96db4fd8206863c6bc8a3c65c22c349`
(plan session `5fa5d748-5456-4202-b819-2f90f7069ac3`). The final
patch binds the founder's group creation directly to the verified Consent
package and its signed source event. The Delivery refusals use valid
founder-signed envelopes and verify the intended rejection for each
altered field. The separate non-founder case uses a disposable signer.
The reviewer found no remaining blockers in the wire formats, signer and
source binding, native provenance, Linux-only gate, or recipient witnesses.

The reviewer's exact opt-in run passed in 34.45 seconds, with 50
unchanged-original checks and two keyed read-only copies. The existing
Offer suite passed ten tests and left the opt-in test ignored. The final
author runs passed in 50.31 seconds normally and 43.41 seconds with
network syscall tracing. Strict all-target Clippy with
`installed-checks`, scoped formatting, staged whitespace and the
ontology check passed. A broad author suite on an earlier candidate
had 31 subprocess fixture setup failures. The focused final results and
scope of the broad run are recorded separately.
[Validation record](../validation/peer-v2-exact-consent-delivery.md)

Malformed artifact cases cover Consent. Delivery covers a signed
wrong-recipient GiftWrap containing a genuine Welcome. Separate
corrupted-Welcome testing remains unqualified. The fixture exercises
offline wire and provenance checks. Installed ingress, live peer
operation and execution grants are outside this review.
