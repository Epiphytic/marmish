# CI maintenance and historical release retirement

Beads marmish-z8g, marmish-5uf and marmish-4wz. Baseline master is 2e12f8e.
This phase leaves native workflow definitions, release versions, product
behavior and the optional Python reference fixture intact.

Use Dependabot PRs 9 and 10 to identify the affected lockfile entries. The
artifact SDK depends on archiver 7 and archiver-utils 5, which still requires
glob 10. Check all installed copies and their parents. For the affected
archiver-utils edge, pin a directly scoped npm override to a currently
audit-clean glob version at or above 14.0.6 on Node 24. Verify that its
resolved minimatch is at least 11.0.8. This replaces the only affected
cross-spawn chain. Confirm its removal and update fast-xml-parser to at
least 5.12.1. Keep unaffected dependency chains on their existing ranges.
Keep the override only if Node 24 loads the archive dependency and a
real local ZIP upload fixture passes through the existing artifact writer,
including its production explicit-file path. Preserve all existing ZIP,
authentication, validation and API behavior. Review any other lockfile
changes and avoid unrelated upgrades. If the compatibility evidence is
insufficient, ship the narrow Dependabot updates and record the remaining
transitive constraint without waiving it.

Remove the obsolete manual Python release workflow from the Actions
discovery path. Git history preserves its definition. The optional reference
and offline tooling remain available. Verify nothing active calls that
workflow and that the approved native publisher and release gate are
identical to the baseline.

Run a clean npm ci under Node 24, the full coordinator suite, the local ZIP
fixture, offline legacy release/publish checks, automatic release policy
tests and the staged ontology check. Compare registry-reported advisory
ranges against the resulting lock. Verify GitHub alert status after the fix
reaches the default branch. No action dispatch or release is required.
