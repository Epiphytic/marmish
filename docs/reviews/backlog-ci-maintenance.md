# CI maintenance review

Scope covers Beads `marmish-z8g`, `marmish-5uf`, and `marmish-4wz` on
baseline `2e12f8e`. The `agy` design review approved the
[phase plan](../phases/backlog-ci-maintenance.md) in session
`5eab05d8-17c1-4ea7-8286-b9ba8d831246`. The integrated code review approved
in session `ab98a221-4347-48e4-b0a2-d4cc823f5b2a`. The CLI reported that
auto mode was unavailable for the account and used its default mode.
The reviewer inspected the worktree and ran the workflow policy suite.

The reviewer verified the scoped `archiver-utils` override, expected lockfile
changes, removal of the retired workflow, and regression coverage against
restoring the workflow or invoking its legacy tools from another workflow.
The active native workflows were unchanged. The ontology was regenerated
and checked after integration.

## Validation

- Node 24.23.0 with npm 10.9.4 installed 223 packages from the lockfile.
  All 265 coordinator tests passed. `npm audit --omit=dev` reported zero
  vulnerabilities at validation time.
- The dependency tree resolved `glob` 14.0.6, `minimatch` 11.0.11,
  and `fast-xml-parser` 5.12.1. The independent `minimatch` 5.1.9 chain
  remained in place. `cross-spawn` was absent.
- The production uploader sent an explicit `record [explicit].json` file
  through a local HTTPS artifact fixture. The ZIP contained exactly the
  supplied bytes and matched the reported size and SHA-256.
- The reviewer also verified that the artifact SDK and archive utilities
  load on Node 22.22.0 and that `archiver-utils` expands a file pattern.
- All 63 local Python workflow-policy, release, and publication tests passed.
