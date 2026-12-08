# MDK master compatibility assessment

Beads `marmish-315.6`. The independently approved assessment used
Marmish base `23bc7c346dbc426901c5efa5501cad940ef3fdfb`, the MDK master
candidate `e402c5f1a4909348e1ccd037183280e885354d0b` and the Marmot
protocol snapshot `11309eee7f3c9cc8eaa9d742ea220dd345d39871`. Baseline
Marmish resolves MDK `0.15.0-dev` at
`8abc51befbf71a1ae3bdbb25eb0860c731e75db2`; candidate MDK identifies as
`0.23.0-dev`. The assessment host is Linux AMD64 with Cargo and rustc 1.97.1.

The [Arti 0.49 follow-up](marmish-mdk-mainline-arti49-report.md) resolved
the solver conflict below on Linux AMD64. The [aligned runtime check](marmish-mdk-mainline-tor-runtime-report.md)
then isolated the remaining Rust API errors. These assessments cover
dependency resolution and compilation. Runtime, storage, replay, and
release qualification require separate evidence.

## Static findings

**Encrypted profile upgrade.** Marmish’s read-only preflight in
`crates/marmish-native/src/native_preflight.rs` rejects any row from
`cgka_schema_migrations` outside 1–166. The candidate SQLCipher storage
registry contains migration 246, `0246_widen_backup_recovery_keys`. That
migration replaces tables to widen persisted recovery-key bounds and
recreates dependent views and triggers. The old Marmish preflight would
refuse an upgraded database with its candidate registry rows before opening
the command journal. The inspected upstream registry supplies forward
migrations. An installed upgrade and a verified snapshot/restore path need
their own validation. No real database was opened.

**Command and stream publication.** Candidate
`marmot_session::PublishedApplicationMessage` carries
`publication_observation: Option<cgka_traits::PublicationObservation>`.
`crates/traits/src/transport_adapter.rs` defines the observation as the
sender’s immutable local first-acceptance time, with unknown values retained
for legacy records. The serialized `OutboundFanout` keeps it and exposes
`first_acceptance_observation()`. MDK’s
`record_published_application_fanout` projects that same field on recovery.
`acknowledge_published_app_messages` identifies matching fanouts by group,
application event and the accepted message ID. Marmish directly reconstructs
publication in `command_evidence.rs` and in the crash-window path in
`stream_runtime.rs`. Its current version-1 persisted evidence has no
observation field and rejects unknown fields. A future compatibility phase
must decide on a backward-readable evidence representation and verify
old evidence, observed and legacy fanouts, and crash/reopen replay.
The observation is sender-local transport evidence and does not authenticate
a peer device or terminal writer.

**Conversation and device boundaries.** The adopted account identity v2
component `0x8009` lets members verify a Nostr account’s authorization of
an MLS leaf signature key, using the 104-byte authorization proof. It
establishes account-to-leaf attribution. The legacy `0xf2f1` carrier is
superseded. Adopted `0x800d` lets an account change its own group leaves
subject to the component rules. Marmish’s adapter requires exactly two
leaves across two accounts, a local active leaf, a trusted peer and a
single qualifying admin. It refuses the account-device component.
Draft `0x800e` and `0x800f` cover device rosters and sealed tags in the
account-device group design. Only the owning account’s devices hold the
tag key, which may include removed devices. External peers cannot use those
tags to authenticate particular remote devices. Draft pairing authenticates
the link by independent SAS emoji comparison. The group roster component
alone conveys no trust. Draft account sync and the draft ratchet-tree
reference (`0xf2e1`, used in `SiblingWelcomeV4`) add history and tree
delivery mechanisms. Imported history conveys no command authority.
Group ReInit `0x8010` is a draft with an implementation at the inspected
MDK revision. `0x800a` is withdrawn. The protocol's device and account-sync
ideas are non-normative.

**Application boundary.** `MarmotAppRuntime` provides link start,
human-match confirmation, link completion, device listing/removal,
per-chat activation and history import. Marmish consumes
`marmot-session::AccountDeviceRuntime`, CGKA traits, engine, SQLite and
transport components. It does not invoke those application-layer pairing
operations. The lower stack can inspect account-device activation,
member/own leaf tag claims, roster edits, slot rejection and expected
device-group Welcomes. Those are implementation primitives. The current
Marmish pending invitation policy still relies on locally assigned role,
authorized account, group purpose and the two-leaf checks. Neither stored
account-device state nor the current publish evidence authenticates a
remote device or writer generation.

**Workspace scope.** Root Marmish resolver 2 and workspace edition 2021
remained unchanged; native and stream crates use edition 2024. MDK uses
resolver 3 and edition 2024. Both pin toolchain 1.97.1. The declared
Marmish 1.97.0 minimum was outside this assessment. Keep the two Oddlang
workspace roots on hold. A production upgrade has to account for their
standalone path dependencies, matching SQLite and hax root patches and
their own lockfiles.

## Resolution and compile result

The preflight remote ref and fetched `origin/master` both pointed to the
reviewed `e402c5f1a4909348e1ccd037183280e885354d0b`. The two temporary
manifest edits selected upstream MDK `branch = "master"` in all seven
places, aligned direct Nostr dependencies to `4904ffb85f60`, set
`rusqlite = "=0.41.1"`, and installed the approved root patches for
SQLite `0f1ab7393ae5` and hax `8f9cb576e58f`. Cargo fetched those refs
and the upstream OpenMLS dependency revision `d8f4c85cd43e`.

`cargo metadata --format-version 1 --filter-platform x86_64-unknown-linux-gnu`
exited 101 during dependency resolution. Cargo's diagnostic is excerpted
below with the temporary checkout path redacted.

```text
error: failed to select a version for `libsqlite3-sys`.
    ... required by package `rusqlite v0.36.0`
    ... which satisfies dependency `rusqlite = ">=0.36.0, <0.41.0"` of package `tor-dirmgr v0.47.0`
    ... which satisfies dependency `tor-dirmgr = "^0.47.0"` of package `arti-client v0.47.0`
    ... which satisfies dependency `arti-client = "=0.47.0"` of package `marmish-native v0.3.1 ([worktree]/crates/marmish-native)`
versions that meet the requirements `^0.34.0` are: 0.34.0

package `libsqlite3-sys` links to the native library `sqlite3`, but it conflicts with a previous package which links to `sqlite3` as well:
package `libsqlite3-sys v0.39.0`
    ... which satisfies dependency `libsqlite3-sys = "^0.39.0"` of package `rusqlite v0.41.1`
    ... which satisfies dependency `rusqlite = "=0.41.1"` of package `marmish-native v0.3.1 ([worktree]/crates/marmish-native)`
note: only one package in the dependency graph may specify the same links value to ensure that only one copy of a native library is linked in the final binary
```

The relevant `rusqlite` ranges have no overlap. Cargo names
`libsqlite3-sys 0.39.0` as a candidate in its diagnostic. The approved
patched version is 0.39.1 and has the same `sqlite3` link name. Neither
the Git patch nor a lockfile refresh can reconcile the incompatible
`rusqlite` bounds. The lock kept its baseline SHA-256
`9c5f7dde5c0f7d340e22dbefaa8a1c6ddb94c119011ba3e49ac8044c9b4cb0b3`.
There is no resolved candidate lock digest or Cargo package/feature audit.

| Check | Result |
| --- | --- |
| Locked metadata, duplicate-tree, and production feature audit | Blocked before resolution |
| `cargo check --locked --workspace` | Unrun, dependency resolution blocked |
| `cargo check --locked --workspace --all-targets` | Unrun, dependency resolution blocked |
| `cargo check --locked -p marmish-native --all-targets --features installed-checks` | Unrun, dependency resolution blocked |
| `cargo check --locked -p marmish-engine --all-targets --features fault-injection` | Unrun, dependency resolution blocked |

The approved input graph therefore stops before Rust API compatibility can
be measured. A follow-up assessment needs an approved Arti-side dependency
solution that accepts the shared rusqlite version and preserves the single
patched SQLCipher build. Choosing or modifying that dependency lies outside
this assessment. Static publication and database findings remain relevant
once resolution succeeds.

The initial private-home invocation went through a rustup proxy and began a
redundant toolchain download. It was stopped, and resolution ran directly
with the existing 1.97.1 Cargo and rustc. There were no Rust compile rows,
program runs, migrations, relay connections, or profile reads.

The detached worktree, private dependency cache, logs and target were removed.
The assessment created no commits, tags, pushes or Beads changes.
