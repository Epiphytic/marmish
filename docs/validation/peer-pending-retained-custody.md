# Peer Pending retained custody controller qualification

This Linux offline increment of `marmish-dwt.3.4` uses Marmish base
`c9e602537c8b20a46e61ce9ab4362e7c951c9878` and unchanged upstream MDK
lock `8abc51befbf71a1ae3bdbb25eb0860c731e75db2`. Claude Code Opus 5.5
session `3471e575-c899-4367-9f3c-b63b80ca653a` independently approved
the [R2 design](../phases/peer-pending-retained-custody.md) at SHA-256
`a7b0afca15a2f0b2e682d082237dde588f75ffa9eacccf18435886d6b2c7b916`.
The [R6 native receipt](peer-pending-native-retained-package.md)
establishes the retained-and-consumed package behavior that motivated
the durable barrier. This new test uses a separate encrypted controller,
an empty fixture stage witness and a counted dummy handoff.

## Observations

- The controller reopened at `Provisioned`, `Held` and `JoinStarted`.
  The live keyed connection reported DELETE and FULL. A wrong key,
  different profile, account or namespace, missing or empty file and
  missing or partial encrypted schema were refused. Refused opens
  preserved file bytes for existing nonempty cases and created no
  replacement for a deleted file.
- A second owner was refused during the exclusive live permit borrow.
  After the first owner closed, the second saw `JoinStarted` and
  obtained zero new permits. The original permit made one dummy call.
  The one-row CAS refused stale state and changed bound coordinates
  without advancing the controller clock. The fixture checked four
  interruption dispositions, including `CommitUnknownRolledBack`
  and `CommitUnknownApplied` as separate injected results. Both
  uncertain paths poisoned the live owner. Reopening the rolled-back
  state allowed one later start. Reopening any committed start yielded
  zero new permits, including when the first owner never consumed the
  permit or consumed it before losing the response.
- Exact repeats before the deadline and after release were inert.
  Separate Offer, package, generation, Delivery and Welcome identity
  conflicts were refused, along with changed recipient, account, route
  or payload commitments and the wrong stage. The fixture checked the
  strict hold and cutoff boundaries, all provisioned, hold and Pending
  cap terms, backwards time, overflow and the 30-day import and
  31-day-plus-900-second retention limits.
- The journal enforced one active charge, four retained rows per inviter
  and 256 retained rows per profile. Disposal consumed a non-clone
  witness derived from the checked row and a fresh fixture namespace.
  Missing and mismatched witness cases, a forced rollback and repeated
  disposal preserved state and charges. A valid disposal released only
  its exact generation. Reopened released state preserved the replay
  fence. Reclamation at cutoff equality removed zero rows. The next
  turn removed 64 rows ordered by cutoff and generation, preserving
  active and unexpired rows. The trusted time gate refused the removed
  Offer after its uniqueness row was gone.
- The serial fixture retained no socket descriptors and opened only
  fixture controller state. The opted-in run resolved an owned temporary
  directory through a symlink and left that directory empty after cleanup.

## Checks

```sh
timeout --kill-after=5 420 cargo test --offline --locked -p marmish-native --lib peer_pending_retained_custody_probe::peer_pending_retained_custody -- --ignored --exact --nocapture --test-threads=1
cargo test --offline --locked -p marmish-native --lib peer_pending_retained_custody_probe::peer_pending_retained_custody -- --exact --test-threads=1
cargo check --offline --locked -p marmish-native --lib
rustfmt --edition 2024 --config skip_children=true --check crates/marmish-native/src/lib.rs crates/marmish-native/src/peer_pending_retained_custody_probe.rs
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
uv run --offline --locked --project tools/code-ontology python tools/code-ontology/index.py check
git diff --cached --check
```

The opt-in test passed in 48.41 seconds inside the fixture and 48.72
seconds under the watchdog, with 153,608 KiB peak RSS for the timed
Cargo command. The default filtered test reported one ignored test. The library check,
scoped formatting, workspace Clippy and staged ontology check passed.
The qualification was offline and used four Cargo jobs with a dedicated
target directory.

## Scope

The proof covers this test controller, its exact fixture coordinates
and its dummy handoff. It makes no claims about power-loss durability,
physical stage retirement, a physical relay origin, native journal
handoff, installed Pending, active authorization or remote membership.
Exact Consent and Delivery verification and production owner-origin
proofs require separate acceptance evidence.
