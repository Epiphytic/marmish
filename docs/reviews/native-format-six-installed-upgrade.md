# Installed format-six upgrade evidence review

Claude Code Sonnet independently approved the offline evidence on December 8,
2026 in auto mode, session `df04a62b-51ba-4f21-afed-b0e08cba7bd2`. The
review covered documentation tree `325bfe60f330497d6d3a90deef428fcd339c841e`
and the private source-only probe overlay with SHA-256
`e960bb95ce11ddb38fd88a37c533351c63b714b474243d9d11896bca6b3819b7`.
The reviewer checked the evidence manifest and overlay applicability and
inspected the source and execution records. The local implementation run
rebuilt the probe and reran the lifecycle and rejection matrix.

The second review verified that the probe requires exactly one client download
receiver row and a matching committed checkpoint before reporting success.
An offline regression passed for a missing receiver row. The lifecycle harness
verified the archived build, upgrade candidate and separate refusal install.
It checked the manifest and constituents, active version links, receipts and
both launchers' `release-info`. Both old-daemon refusals traced zero bind,
listen or worker execution calls. The reviewer also verified the separation of
the standalone large-payload benchmark and its concurrent-load caveat.

The approval covers Linux AMD64 offline evidence. Live archived command
history, positive receiver checkpoint verification, and post-upgrade exec and
copy through an authorized private relay remain release qualification gates.
See [offline results](../validation/format-six-installed-upgrade-linux.md) and
[large-payload measurements](../validation/native-copy-large-payload-linux.md).
