# Native stream control dispatch review

Beads `marmish-8zu`, base `7f28656753cea26999d3a00ac5b1d568f2c94442`.
Claude Sonnet 5.5 through Agy approved the revised design in session
`bc7af1cd-4a65-4d27-a621-cf3ff5b3fdb2`. Agy reported that auto mode was
unavailable for the account and ran in its default mode.

The first code review (`8971cc87-1572-4f8e-b925-9df3139b54ac`) passed
five dispatcher tests and one assembly test in its environment. It held
approval after the prebuilt command-line fixture timed out twice. A
test-only change added child cleanup and diagnostics to that fixture.

The second code review (`295cb725-1c71-4317-834a-80224d952708`) reviewed
the revised fixture, dispatcher, call sites, tests and validation. The
scoped patch SHA-256 was
`808b30781611e00cf31902705a424c52ddce132b25829a6dbae997fd0391af5a`.
It found no dispatch defect and held approval on the command-line fixture.
Its child exited with status 255, empty stdout and stderr
`marmish: invalid input: worker_installation` after zero of two expected
IPC replies. The installation check runs before stream dispatch.

On the host, the same test executable (SHA-256
`a8c831c365726e34ba020473f63687c4f1b01950bae704d61d357b53e6a1884a`)
passed 20 consecutive direct runs. A separate rerun that checked the
executable layout passed in 0.01 seconds. The process ran as non-root
UID 1001, and both `marmish` and its sibling `marmish-worker` were owned
by UID 1001 with mode 0755. See the [validation results](../validation/stream-control-cli-dispatch.md).

Agy returned HTTP 429 `RESOURCE_EXHAUSTED` when asked to assess the host
layout and rerun evidence. Claude Code Sonnet in auto mode reviewed exact
staged tree `fd1ff34c183847dd7dbe9e4cf44e56a22f2c311c` and **approved** it
in session `91dbdc78-1968-46c2-821c-a5aed0ab339d`. It checked routing,
identity setup ordering, diagnostic precedence, exit status, canonical
relay order, and local administration frames. It independently passed
85 focused library tests and five serial runs of the shipped-binary IPC
fixture. Locked package Clippy for the library and tests, scoped rustfmt,
and cached diff checks passed. The binary fixture depends on a correctly
owned sibling worker. The independent run used that normal binary layout.
Nonzero exit behavior was tested in the CLI assembly. The binary fixture
covers the `streams` success path. This review did not exercise live DNS
or relay transport.
