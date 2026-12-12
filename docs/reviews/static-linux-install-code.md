# Static Linux installer code review

Agy Gemini 4 Neon High could not inspect repository files with its available
tool permissions. The narrower print-mode retries timed out. Claude Code
Opus completed the independent review in auto mode.

The runtime and installer review approved the verified ABI choice, receipt
binding and variant switch, and help handling before local state access. The
workflow review blocked on an omitted transitive qualification harness in
the release source hashes. The revision includes the harness in the shared
Node source list and both producer workflows. In the follow-up Opus traced
the local imports, verified the checkout and same-attempt artifact checks,
and approved. The reviewer ran 36 workflow tests and 26 release automation
tests successfully.

The local UBI glibc 2.34 run and the live command and streaming evidence are
recorded in [installer validation](../validation/static-linux-install.md).
Native ARM64 and macOS release qualification remain CI gates.
