# Terminal owner departure review

Claude Code with Opus approved staged tree
`b47f9eeecef9a9bb8d05951de24cf191adb40382` on December 9, 2026.
The auto-mode review session was `01f59598-7ef6-497a-adfe-a5f8c1573562`.
Agy with Gemini 4 Neon High could not complete the headless auto-mode
review because command execution was unavailable. Opus approved the exact
[design](../phases/terminal-owner-departure-probe.md) in plan session
`0c8b4412-dd9c-4a31-9844-171cb9b0ce00`.

The reviewer checked child custody and exact reaping, queue and command
deadlines, per-turn read limits, final owner witness checks, quarantine
with retained charge, admission and shutdown ordering, and test-only
gating. The reviewer found no blocking issues and made no source edits.

The reviewer independently ran all 16 private fixtures, two default tmux
tests, the opt-in native tmux test, and strict Clippy with and without
`installed-checks` on Linux. Scoped formatting, staged whitespace and
ontology checks passed. The ordinary daemon and worker carried zero
private departure symbols. The reviewer observed a 2 ms PTY round trip,
80 ms from gate release to detach, and 2,649 ms to the parked command's
observed expiry. See the [validation record](../validation/terminal-owner-departure-linux.md)
for the author run and its limits.

The reviewer flagged a narrow timing margin in the live-deadline test
when expiry and reap both run close to their deadlines. Other follow-up
observations cover the implicit pause release on channel disconnect,
documenting the stricter clock comparison, a defensive completed-state
guard, asserting charge in the live-deadline test, and a test-only gate
that can carry over if its boundary is missed. This increment retains
the exact reviewed source for the departure-only Linux fixture.
