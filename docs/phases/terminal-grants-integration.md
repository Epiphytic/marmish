# Terminal grants on the current integration base

Beads marmish-dwt.1. Base 23bc7c3. Replays the relevant local-grant
changes from f22ccfb. The old terminal branch also has a tmux worker
and an installed Linux AMD64 controls subset. The subset was recorded
as 4fc718a for 7f7d7bc and applies to those binaries.

Carry forward only the config validation and native setup revocation
logic and corresponding tests. Keep this increment on the feature
branch until a runtime consumer is integrated. Do not port the old
README, agent spec, client inventory or WORKER_ENTRYPOINT changes.
Those contracts are absent on the current base. No listener, PTY,
tmux worker, relay traffic, room admission or shell is enabled here.

Keep config and SetupReport formats at 1 and leave new-profile templates
without a terminal object. When present it strictly contains clients.
Unconditionally enforce a raw cap of 256, valid normalized accounts,
unique canonical keys, Server or Both for nonempty grants and membership
in that snapshot's execution clients. Gate both the stored normalized
terminal set and its query under cfg(test) until there is a production
reader. A command-policy wildcard or finite command execution grant alone
cannot grant interactive access. Terminal grants do not turn on shell
command policy. Older binaries reject the terminal field even when
empty. Removing it before rollback is required.

Native setup preserves existing role behavior, relay defaults and
updates, Tor, trust and grants updates, TTY prompts, repeat setup,
no-grants enforcement and config_exists refusal. On explicit execution
revocation, prune precisely the normalized matching terminal keys in
the same atomic config change. Regrant does not restore a terminal key.
Role conversion to Client succeeds when the same update revokes all
remaining Terminal keys and otherwise fails closed.

Test absent/explicit empty, a valid grant at the cap, excessive count,
null objects/lists, missing clients, unknown fields, duplicate JSON
fields, invalid and duplicate canonical accounts, outside members and
Client role. Test unrestricted command policy with Terminal grants
absent and configured, with shell command permission remaining false.
Test revoke by npub for equivalent hex, partial two-key revocation,
regrant, update and unrelated write preservation, no-grants, refusal
without --update, role conversion with and without same-update
revocation, and actual native setup config write and readback on disk.
Run focused command_config and native_setup with strict all-targets
Clippy with and without installed-checks. Run scoped Rustfmt and repo
fmt check, distinguishing any unchanged formatting findings. Regenerate
and check the staged code ontology. Complete independent integrated
review before the increment is ready for runtime integration.

Later phases need separately approved trusted nonroot tmux ownership,
isolated per-attachment room and wire authority, worker fencing on
reload and revocation, observer/takeover, authenticated inactivity,
NIP-42 AUTH and private and stock relay readiness. Qualify Linux
AMD64/ARM64 and macOS ARM64 and preserve the command, copy and rsync
paths. The local config checks qualify only parsing and setup behavior.
