# First-party native installed qualification on self-hosted runners

Agy approved revision 2 in review `2a83d346-c9b7-462b-9fe4-0f6e21db0684`.

## Scope and existing evidence

Add a manual native qualification route for the five `marmish-8ka.5.6`
cohorts on exact published source. Reuse native product and test-tool packaging,
the written installer, the immutable context protocol, and the five existing
cohort drivers and rollups. Keep the production release workflows and the
Oddlang workflow outside this change.

`.github/workflows/v02-release.yml` starts automatically on a master push
changing `crates/marmish-native/Cargo.toml` and checks the version transition.
`v02-publish.yml` examines a successful candidate, gates approval on eight
live transfer cohorts and the live command benchmark, verifies the candidate,
and creates the GitHub release. Those jobs use GitHub-hosted runners today.
The live benchmark path remains available on a qualifying release and supplies
one cold and three warm same-host Linux AMD64 invocations with exact bytes and
cleanup. See `docs/validation/v0.3.1-release.md` and runs 45713733794 and
45723799364. On a new Linux candidate, a smaller local WSS smoke can run
`"$root/bin/marmish" --relay wss://relay.eu.whitenoise.chat/ --tor off command-check`
after installation. That smoke covers recovery, exact bytes, exit status and
cleanup through a real relay. It supplements the five required cohort reports.

## Runner authorization before enabling the new route

The repo lists zero directly registered runners. The current GitHub credential
receives HTTP 403 for organization runner and group inventory. The GitHub
branch API reported `master` as unprotected, returned HTTP 404 for branch
protection, and returned no active rules for the branch. Treat organization
runner group policy and protection as administrator-confirmed prerequisites.
Require a protected default branch with workflow changes reviewed before merge,
no unreviewed push or force-push path and a documented bypass policy. Require
the `epiphytic-ci` organization group to admit the first-party repository and
the exact reviewed job workflow files on its protected ref, using selected
workflows or equivalent runner-side enforcement. GitHub documents branch-pinned
non-reusable workflows as eligible for that allowlist. If a selected workflow lives
inside a reusable workflow, allowlist that job-defining file on the exact ref
and keep the checked caller predicate inside it. Verify the names/refs from
the organization policy before dispatch. A dispatch input, label, or ref-name
check alone does not authorize work on these runners. Keep the mode disabled
until the owner confirms the control-plane policy. Use an environment approval
on executable jobs if needed to restrict authorized dispatchers under that
policy. [GitHub runner group access](https://docs.github.com/en/enterprise-cloud@latest/actions/how-tos/manage-runners/self-hosted-runners/manage-access#changing-which-workflows-can-access-an-organization-runner-group)

Use existing labels for three distinct slots: `Linux/X64/bel-ci`,
`Linux/ARM64/laptop-ci` and `macOS/ARM64/laptop-ci`, all also with
`self-hosted` and the exact group. Run 44592119081 succeeded with all three
labels on November 19, and the December 3 run 47202290236 obtained all three.
The latter stopped at source/package/test-tool prerequisites. These records
establish prior assignment, while current idle capacity and permission remain
unverified. The existing `self-hosted-preflight.yml` exercises the group with
one concurrent role and a short owned probe. Run it only after the owner
confirms capacity, and require assignment of the matrix's three slots together.

## Workflow and provenance

1. Add an explicit self-hosted mode to the existing nonpublishing candidate
   workflow `.github/workflows/streaming-candidate.yml`. Preserve its hosted
   behavior for existing callers. Guard the new mode with the canonical
   repository, `github.ref_protected` on the master ref, full
   lowercase commit SHA equal to `github.sha`, manual event and the
   organization prerequisites above. Use the repository's pinned first-party
   toolchain setup and keep the current ABI, signed macOS, license collection,
   product/tooling separation, checks, exact candidate artifacts and bootstrap
   rendering. Use a new private build and Cargo target directory for each run,
   including the render job. Limit package builds to one role at a time. Put the render job
   on the Linux AMD64 group slot after packaging. Keep release eligibility,
   mutable tags and write tokens outside this workflow.
2. Add an exact first-party `workflow_dispatch` wrapper
   `native-installed-qualification.yml` with `cohort` restricted to
   `matrix`, `policy`, `autoexit`, `recovery` or `version-lifecycle`,
   and an explicit fixed relay choice, candidate run ID, attempt and source SHA.
   Map the relay choices for this mode to the canonical White Noise EU and US
   WSS URLs in a checked workflow or coordinator policy before runners are
   selected. Do not forward task-supplied URL text to self-hosted cohorts. The
   existing hosted and Oddlang relay options retain their current contract.
   Call `v02-installed.yml` or `v02-version-lifecycle.yml` as appropriate.
   Add a default-false self-hosted qualification input to those reusable
   workflows. Enable it only for the exact canonical first-party wrapper ref,
   the manual protected master dispatch and matching source. Reject mixed self-hosted
   and Oddlang modes and use the ordinary cross-run trust path in
   `tools/v02-actions/workflow.mjs`. Keep release-gate inputs false. The
   existing candidate checker already accepts successful completed master
   `streaming-candidate.yml` runs whose head SHA equals source. Bind the
   positive integer run ID and whole-run attempt. Check the repository,
   workflow path, head branch, exact SHA and successful completed status,
   then verify the candidate, fixture executables,
   three tooling manifests, bootstrap and retained artifact hashes before
   any code from artifacts can execute. Retain the lifecycle variant builder
   for genuinely distinct A and C versions on the exact source and preserve
   its separate build/runtime/cleanup budgets.
3. Reuse the existing per-cohort record, hard-failure and report contracts.
   Maintain the exact work-root ownership and short canonical parent with
   private modes, sanitized child environments, closed keys and profile
   cleanup. Give the Actions token only to named artifact metadata,
   download/upload and scoped coordination paths. Keep persistent checkout
   credentials disabled. Confirm non-root execution and disposable macOS
   custody/account setup where the lifecycle probe requires it. Retain only
   the existing finite, sanitized records on failure, including the immutable
   matrix failure marker if generated. Preserve the existing runner-side
   termination and reaping. Test the build/runner cleanup for cancellation
   and failure before enabling executions on long-lived machines. Delete
   only positively identified owned work directories, with a private
   per-run path and the existing cleanup proof. A cancellation or missing
   cleanup receipt remains red in the public evidence.
4. Use one shared concurrency group for this candidate and the manual
   qualification wrapper, with `cancel-in-progress: false`. Operators
   dispatch one wave, wait for completion and artifact verification, then
   dispatch the next. GitHub concurrency can replace an already pending run,
   so dispatching the five waves together is unsupported. Keep matrix
   three-way concurrency since all participants rendezvous. Start each job's
   wall clock on assignment. Serialize lifecycle roles because each role
   builds its variants and then mints its own 1,800-second runtime context.
   For policy, auto-exit and recovery, the coordinator mints one shared
   3,300-second context before any role starts; three worst-case role budgets
   do not fit within that lifetime. Use one coordinated three-slot wave for
   those cohorts with admitted capacity on each architecture. Preserve the
   common expiry and report queued or exhausted slots as unexecuted or red.
   [GitHub Actions concurrency](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax)

## Tests and acceptance

Before activation, use actionlint and existing coordinator tests. Add
assertions for mode off, exact first-party wrapper/ref/event/scope on,
adversarial wrong ref, wrong caller, fork repository, stale source/attempt,
mixed Oddlang mode, unknown relay choice, valid completed nonpublishing candidate, wrong artifact
bytes, attempts to widen token permissions, and the one-wave load policy.
Check that release workflow paths, triggers, grants and qualifications stayed
intact. Require an independent design/code review and the committed ontology
update. Exact-commit local Linux packaging and install can use the real
installer with a private generated one-target digest pin as a separate
diagnostic. The strict renderer and driver require three target manifests
and tools. Direct relay policy rejects plaintext loopback WebSockets, and the
transport bundles public WebPKI roots, so self-signed TLS cannot satisfy the
direct installed acceptance path. Keep all runtime relay workloads explicit,
small and bounded.

After publication and runner authorization, example commands for the
implemented interface are:

```sh
sha=$(gh api repos/Epiphytic/marmish/branches/master --jq .commit.sha)
test "$sha" = "$reviewed_sha"
gh workflow run self-hosted-preflight.yml --repo Epiphytic/marmish --ref master
# Wait for preflight and confirm current three-slot capacity with the owner.

Agy approved revision 2 in review `2a83d346-c9b7-462b-9fe4-0f6e21db0684`.
gh workflow run streaming-candidate.yml --repo Epiphytic/marmish --ref master \
  -f "source_commit=$sha" -F native_self_hosted=true
# Record the exact completed candidate run ID and whole-run attempt.

Agy approved revision 2 in review `2a83d346-c9b7-462b-9fe4-0f6e21db0684`.
# Repeat manually for policy, autoexit, recovery and version-lifecycle

Agy approved revision 2 in review `2a83d346-c9b7-462b-9fe4-0f6e21db0684`.
# after verifying the preceding wave and the currently published source.

Agy approved revision 2 in review `2a83d346-c9b7-462b-9fe4-0f6e21db0684`.
gh workflow run native-installed-qualification.yml --repo Epiphytic/marmish \
  --ref master -f cohort=matrix -f "source_commit=$sha" \
  -f "candidate_run_id=$candidate_run_id" \
  -f "candidate_run_attempt=$attempt" -f "relay=$approved_wss_relay"
```

Require green role and rollup conclusions, matrix evidence for all nine
directed slots, policy including the zero-grant probe, auto-exit natural
termination, restart recovery and compatible/incompatible lifecycle results.
Preserve installed artifact provenance, actual authenticated IPC readiness,
exact command output/refusal and stop/cleanup evidence per platform. Stop on
uncertain capacity or ownership prerequisites and record the affected cohorts
as unexecuted.
