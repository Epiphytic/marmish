# GitHub-only setup

Beads `marmish-b2g`. Base `3a9429b08929610dfd28b9d0489cc3b6f81d6fef`.

Use the public raw GitHub bootstrap for the README quickstart and update
commands. The bootstrap already downloads versioned assets from GitHub Releases.
Keep its pinned version, checksums, setup flags and binary installation behavior.
Keep the Radicle source link, source mirroring policy and historical validation
evidence. Update current setup and qualification guidance and the legacy
release-note generator's bootstrap link.

The implementation updates `README.md`, `docs/agent-spec.md`,
`docs/build-plan.md`, `docs/v0.2-plan.md`, `tools/marmish_publish.py`,
`tools/marmish_native_https_check.py`, `tools/test_marmish_native_https_check.py`,
`.github/workflows/v02-installer-https.yml`, and
`crates/marmish-native/src/installed_local.rs`. Use `--proto '=https' --tlsv1.2`
in generated release notes. The README Radicle source link, `AGENTS.md` mirroring
and synchronization rules, and historical validation documents stay in place.

Run the public HTTPS qualification workflow once per supported platform.
Each cell fetches the GitHub bootstrap once with the existing HTTPS, time and
size controls, verifies its exact candidate-bound digest before execution,
and preserves manifest, installation, setup, cleanup and provenance checks.
Drop `matrix.source`, `INSTALL_SOURCE` and `--source`. Name cell artifacts
`v02-https-<target>-<run>-<attempt>` and select them by platform-triple and run.
Update the step names for a single bootstrap and three installs. Remove the
stale `HTTPS Iris` qualification label from installed cohort reports.

Cell schema 2 requires exactly `schema`, `kind`, `context_sha256`,
`qualification_run`, `qualification_attempt`, `source_commit`,
`bootstrap_commit`, `source`, `target`, `ok`, `stage`, `failure`,
`bootstrap_verified`, `bootstrap_sha256`, `manifest_sha256`,
`install_verified`, `setup_verified`, `status_verified`, `repeat_verified`,
`provenance_verified`, `owned_processes_stopped`, `profile_lease_released`,
`runtime_removed`, `owned_state_removed`, and `elapsed_ms`. The `source` value
is always `github`. All other keys keep their meanings and validation rules.
Rollup success schema 2 keeps `kind`, `ok`, `context_sha256`, `cells`,
`qualification_run`, and `qualification_attempt`, with `cells` equal to 3.
Rollup failure keeps its sanitized `ok` and `failure` keys with schema 2.
Require three exact reports keyed by distinct targets matching the platform set,
binding each to the run, attempt, bootstrap and manifest. Refuse every missing,
extra, foreign or duplicate cell and any failed check. Candidate context stays
at schema 1. Keep all remaining release and platform gates.

The changed workflow qualifies candidates built after this change lands. Resolve
still requires the candidate commit and its bootstrap-only publication commit.
The prior six-cell run 45729584608 remains historical evidence for v0.3.1.

Validate the Python supervisor and workflow contracts, stage and check the
code ontology, and verify the raw GitHub bootstrap against the published
script. Run GitHub release asset installation with disposable directories
on the available Linux host if downloads are reachable. Cross-platform
qualification continues through the existing workflow and runner gates.
