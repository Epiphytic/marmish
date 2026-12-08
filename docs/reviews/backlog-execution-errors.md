# Native execution diagnostics review

Beads checkpoint `marmish-wyl`. Agy approved the revised design in
`8d9a7886-0f02-44d1-8bfb-fa06d6a4fe24` and approved the implementation in
`5991c370-13da-4339-adee-83c79395cab1`. The code review covered authorization
ordering and replay, canonical executable inspection, working-directory
classification, the existing wire mappings, and client diagnostics. Agy ran
focused policy and worker tests. Its sandbox blocked one private engine
directory fixture. That test passed outside the reviewer sandbox.

Linux validation passed 148 engine tests (one helper ignored), 20 native
command-engine tests, 21 CLI tests, and an authenticated MDK streaming test.
The cwd permissions fixture passed under UID 1001. Live raw and compressed
Put and Get round trips used the real helper and covered binary data, metadata,
digests, and paths with spaces, quotes, dollar signs, semicolons, backslashes
and newlines. macOS was not exercised.
