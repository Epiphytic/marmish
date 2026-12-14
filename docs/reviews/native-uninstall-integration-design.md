# Installed uninstall integration design review

Beads issue `marmish-icn`. Review scope was the
[installed integration design](../phases/native-uninstall-integration.md).

Agy with Gemini 4 Neon High ran first in plan mode and returned no verdict.
Claude Code with Opus reviewed three revisions in plan mode and approved the
final design on 2026-12-13.

The final design serializes disposable macOS UID allocation with a bounded
directory lock, verifies the account marker and UID before cleanup, and limits
recovery to one explicitly named account. It specifies isolated HOME, short
socket paths, exact installed-candidate provenance, and checks for provider and
profile preservation. It requires separate failure and cleanup results and
validation for broken pins, TERM, and INT.
