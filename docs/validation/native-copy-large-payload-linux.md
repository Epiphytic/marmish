# Linux AMD64 large-payload regression measurements

Two opt-in tests passed on Linux AMD64 using an existing frozen debug test
executable built from commit `7f28656753cea26999d3a00ac5b1d568f2c94442`.
The installed migration candidate was `23bc7c346dbc426901c5efa5501cad940ef3fdfb`,
and master at review was `585f63a91d4a3d1317ad2a5412f9386f08c2a6a9`. The
benchmark used no build from the migration-probe branch and ran no storage
migration.

The copy test ran four actual helper cases concurrently. Each transferred
69,206,033 file bytes and
verified SHA-256, file metadata, natural helper exit, and the final output
acknowledgement. The test took 1,075.86 seconds overall.

| Direction | Codec | Wall time (s) | File throughput (KiB/s) | Encoded payload as share of raw |
| --- | --- | ---: | ---: | ---: |
| Upload | Raw | 853.81 | 79.16 | 100.00% |
| Upload | Zlib | 852.30 | 79.30 | 52.20% |
| Download | Raw | 1071.32 | 63.08 | 100.00% |
| Download | Zlib | 1070.09 | 63.16 | 52.20% |

Throughput divides file bytes by each concurrent case's elapsed time. The
four runs shared the host for their overlapping lifetimes. Downloads took
1,070–1,071 seconds and uploads took 852–854 seconds under that load. These
per-case rates are contended measurements. The compression ratio uses locally
encoded stream payloads, including rsync control bytes. The test used local
IPC, a synthetic corpus, and a debug build, with no relay traffic.

The separate slow-consumer duplex test passed in 8.22 seconds. It sent
68,157,457 bytes to the subprocess and verified both stdout and stderr against
the source hash. It also filled both output windows, verified the configured
buffer limits, and checked exit status and final acknowledgements.

```sh
cargo test --locked -p marmish-native --lib copy_integration_tests::large::large_raw_zlib_actual_helper_four_way -- --ignored --exact --nocapture
cargo test --locked -p marmish-native --lib stream_runner::tests::large_duplex_integrity_with_slow_consumers_and_bounded_windows -- --ignored --exact --nocapture
```
