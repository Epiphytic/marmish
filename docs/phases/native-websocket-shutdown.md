# Keep native WebSocket shutdown safe after a local outbound refusal

Design for Beads `marmish-xvd`, reviewed with agy in session
`dfdd9975-c9fb-4a29-9df9-05b24afedd29`. The review approved the plan.
The analysis baseline was `76c317f`. Implementation starts at `7663f35`.
Scope is the native outbound sink in
`crates/marmish-native/src/transport.rs` plus its in-memory fixture.
The existing wire, relay selection, limits, SDK pin, authentication,
persistence, and CLI contracts apply.

## Current behavior and evidence

The historical installed v0.2.2 command check completed with exit 0
but recorded a background Tokio worker panic. This does not establish
which operation caused it. The same sink construction remains at the
current commit. Its asynchronous conversion performs synchronous work
and can reject a locally produced oversized message or a send during
local connector shutdown.

The current lockfile resolves futures-util 0.3.34 and rust-nostr SDK
0.45.4 at revision `48801bf6f2f1cd55bb1729e94159946c8832a786`.
In futures-util's `With::poll`, an error leaves the conversion future
stored in the adapter. The SDK uses `SinkExt::send` and attempts to
close the sink during cleanup. A later cleanup poll can encounter the
completed conversion. This source path is consistent with the historical
panic. Exact correspondence to that installed run remains unverified.

Current in-memory tests have three useful controls. The binary roundtrip
test rejects oversize locally but drops the sink upon that result. The
permit/shutdown test drops the writer before shutdown and exercises
reader cancellation only. The phase-cancellation test covers pre-socket
resource teardown. None asserts writer cleanup after a local outbound
error, so passing them does not contradict the source finding.

## Proposed change

Replace the outbound asynchronous converter with a private synchronous
`Sink<Message>` wrapper. Own the existing split sink, the shared
semaphore permit, the cancellation token, and the frame limit for the
lifetime of the writer. Use the existing SDK error mapping for native
failures. Delegate readiness, flush, and close to the native sink with
its existing backpressure and finite errors. Validate cancellation and
size before handing a newly submitted message to the underlying sink,
preserving `shutdown` and `frame_limit`. A message accepted before
cancellation can already be in the native buffer. Normal flush and close
retain their existing role in teardown. The converter does not buffer
a second message or hold a conversion future.

Keep receive-side cancellation, permit ownership in the reader, TLS,
authority checks, native frame bounds, and byte conversion intact. A
successful close does not make a slot available while either half is
still retained. The SDK's send and close timeouts remain authoritative.

## Bounded local validation

- Run the existing `transport::tests` suite on the exact baseline and
  report which existing behaviors it covers.
- Extend the in-memory duplex fixture. Verify that local outbound refusal
  returns its existing typed reason and bounded cleanup completes. Cover
  the frame-limit and connector-cancellation cases separately. Use a
  well-behaved in-memory WebSocket peer and verify it observes a close frame.
- Test normal binary roundtrip and the release of the shared slot only
  after both halves are dropped. Exercise both drop orders, along with
  cancellation ending the read stream. Confirm no data frame for the
  rejected message arrives before close.
- Repeat a small bounded batch of successful local roundtrip/close and
  shutdown cycles with no unobserved join errors, assert the original
  portless fixture owns all peers, and keep only source hash, test
  statuses, and sanitized diagnostics. Spot-check the native transport
  suite on Linux and macOS before closing the ticket. If ordinary
  baseline tests stay green, state that they do not isolate the old
  production failure.
