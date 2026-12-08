# Native WebSocket shutdown review

Agy approved the design for `marmish-xvd` in
`dfdd9975-c9fb-4a29-9df9-05b24afedd29` and approved the implementation
in `e8143185-b5c0-4843-9aa3-f70e7b3eb536`. The reviewer inspected
the outbound refusal checks, native backpressure and teardown, and ownership
of the connection permit by both split halves. All 18 prebuilt native
transport tests passed in the reviewer rerun. The tests exercise local
outbound refusal and clean closure. They do not identify the historical
installed panic. See [validation](../validation/native-websocket-shutdown.md).
