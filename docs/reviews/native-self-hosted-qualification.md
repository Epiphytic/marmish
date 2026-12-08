# Review of first-party native self-hosted qualification

The [phase design](../phases/native-self-hosted-qualification.md) passed Agy
review `2a83d346-c9b7-462b-9fe4-0f6e21db0684` after closing relay choices and
correcting the runner-group workflow restriction requirements. Agy approved
the integrated source in `3a7ebf6a-d8a7-48df-9fde-962f371ac35b`. Its review ran
Actionlint on all four affected workflows and passed 12 focused coordinator
tests. It verified workflow, repository, protected-branch, source, attempt
and artifact binding, the relay allowlist and workspace ownership checks.

The author passed all 269 coordinator tests, Actionlint 1.7.11 on the four
workflows, YAML parsing, workflow dependency graph and whitespace checks.
The source diff leaves the production release, publisher and Oddlang
workflow files unchanged. The default first-party opt-in is disabled.
The candidate path uses separate private build roots and tests cleanup of
partial files. The workflow has yet to be dispatched on the actual fleet,
so cancellation cleanup and native artifacts require that qualification.

On 2026-12-08 the GitHub API reported that `master` was unprotected. The
available credential could not list the organization's runner groups
(HTTP 403). Activation requires the organization to verify access for the
exact workflow refs, verify the protected branch and confirm Linux AMD64,
Linux ARM64 and macOS ARM64 capacity. The small authorization job remains
on GitHub's hosted runner. The opt-in native packaging and installed
qualification jobs select the self-hosted group. macOS lifecycle also
requires the disposable-account runner setting.

A companion commit aligns the Oddlang compatibility and candidate workspace
assertions with the reviewed workflow source. Agy independently approved it
in `feb0cd67-fcd7-42f6-a77b-c4d44d01ae02`, with 8 focused tests passing.
The integrated source and test suite passed all 269 coordinator tests.
