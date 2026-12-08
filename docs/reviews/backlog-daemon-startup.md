# Native daemon startup review

Beads checkpoint `marmish-e25`. Agy approved the design in
`8d9a7886-0f02-44d1-8bfb-fa06d6a4fe24` and the implementation in
`2daf25ca-9e85-4d27-94be-902a80cda92b`. The review covered
post-exec file descriptor ownership, both Linux cleanup routes, Darwin
snapshot validation, and the deadline and exit-status behavior on
startup channel EOF.

The author and reviewer each passed 29 focused tests on Linux x86-64.
Clippy passed with warnings denied. With a soft descriptor limit of
1,048,576 and a sparse open set, cleanup took 23 µs in the author's
sample and 41 µs in the reviewer's. Both Linux cleanup routes closed
descriptor 4,095 after lowering the soft limit to 128. The exec-failure
fixture preserved ENOENT. Startup EOF fixtures verified a specific
exit status after EOF and bounded reaping of a child that remained
live. These timings are individual fixture samples. Darwin ABI and
bounds received source review and still require native macOS exercise.
