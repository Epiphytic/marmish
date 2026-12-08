# Native WebSocket shutdown validation

Beads task `marmish-xvd`. The implementation was tested on Linux x86_64
from a worktree based on `7663f35909ccd20705f8ff9573e73158ce79856a`.
The [phase plan](../phases/native-websocket-shutdown.md) records the review and
the SDK contract.

| Check | Result |
| --- | --- |
| Existing local transport tests on `76c317fa71ba434770be89ec216900aec552aea9` | 16 passed. All 16 also passed in eight bounded repeats. |
| `cargo test --locked --offline -p marmish-native --lib transport::tests` with the patch | 18 passed. All 18 also passed in eight bounded repeats. |
| `cargo clippy --locked --offline -p marmish-native --lib --tests` | Passed. |

The new in-memory tests verify that an oversized message or a send attempted
after local connector cancellation receives its expected error. In both cases
the first message the peer sees is the WebSocket Close frame. The tests cover
both split-half drop orders and confirm that the connection slot becomes
available only after the second half is dropped. The cancellation case also
checks that the reader stops.

The historical background panic did not occur in the existing tests or their
repeats. Validation here used in-memory connections. A live Marmot command
and macOS validation remain pending.
