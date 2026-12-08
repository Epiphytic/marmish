# Linux installed reference cleanup validation

Beads `marmish-ejp`. This exercise used the optional Python installed-test
fixture on Linux x86_64 with Python 3.12.3, from the implementation based on
`612a05d624c0849a4b4cbf3bea4ff27ee481ba05`. See the
[phase design](../phases/reference-cleanup-snapshot.md).

`PYTHONPATH=tools python3 -B -m unittest test_marmish_installed_state` passed
all 60 tests. Deterministic observations cover recoverable access denial,
an authenticated marker after recovery, a vanished process, a zombie of
the same identity, replacements before and after the retry read,
UID changes before or after the retry read, unverified ownership,
missing or invalid environment data, persistent
denial and the per-entry and scan-wide retry limits. A persistent denial
leaves the private state and its pointer intact, with all seven cleanup
checks unset and no signal, callback or uninstall. The existing tests
exercise compiler leader identity, process group and session checks.

The earlier archived callback failed 2/32 times on `788d05d` and 2/80
with in-process observations. A live same-UID environment denial outside
the snapshot was observed during owned child churn. The modified callback
passed 79/80 runs against the host's process table. In the remaining run
cleanup stopped at `cleanup_native` before reaching the callback. A
separate series passed 32/32 while creating and reaping 300 owned
`/bin/true` children. With the final source, a further 160/160
instrumented repetitions passed. The instrumentation recorded only the
cleanup stage, exception class and source location, and saw no additional
native refusals to classify. The first remaining refusal's precise cause
is unknown. All runs used normal userspace permissions.

A fresh disposable fixture ran `bootstrap_owned`, `create_state`,
`prepare_dependencies(..., consume_source=True)`, `cleanup_state` and
`cleanup_bootstrap` in order using the pinned Rust 1.97.1 distribution.
Bootstrap took 48.566 s. Real locked dependency fetch and offline warm
build took 7.658 s. The warmed binary was present, and the bootstrap
source and ownership marker were absent. Final cleanup took 0.237 s on
the first attempt. A second real compiler run after separating scan observations
from marker authentication passed all seven again. It took 46.187 s to
bootstrap, 6.015 s to prepare and 0.231 s to clean up. The final explicit UID
rechecks were then verified with the complete 60-test module.

| Cleanup proof | Result |
| --- | --- |
| Frontends absent | Passed |
| MDK processes absent | Passed |
| Workers absent | Passed |
| Caffeinate absent | Passed |
| Engine cleanup ready | Passed |
| Uninstall complete | Passed |
| Private root removed | Passed |

The original compiler refusal lacked enough process evidence to identify
its cause. This validation covers one Linux host and the optional Python
fixture. It does not qualify hosted runners or the Rust runtime.
