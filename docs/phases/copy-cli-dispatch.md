# Separate native copy front-end dispatch

Agy approved the design in review `36b7e893-a5cd-432f-acff-aef7d9bd4526`.

First increment for `marmish-8zu`, based on `12918f6`. Ripwire recent
hotspots ranks `cli.rs` fourth among production files with changed functions
before installed helpers, with file cognitive complexity 214 (the main
entry function is the most complex). Direct inspection also shows unrelated
copy transfer options and retained-copy receipt handling inside the common
stream dispatcher. Keep later runtime seams separate from this increment.

Move the `Put` and `Get` execution options and call into a private copy
front-end function, reusing existing `copy_cli::Options` and `execute`.
Make the direction explicit in the dispatcher and share its copy arm through
a common binding or helper. Move the receipt inspect/forget branch into the
same front-end, preserving the existing JSON, exit code, error order,
acknowledgment and success message. Keep common socket acquisition,
identity checks, target resolution, `stream_preparation` cancellation and
`ExecutionSignals` registration order in `cli.rs`. Preserve target resolution
before signal extraction and every configured timer and retention value.
Keep `Context` and config as existing inputs. No persistence, protocol,
worker, copy-local GC, auth, allowed commands or remote policy changes.

Validate with existing CLI assembly, copy and stream tests plus focused
regressions only where tests would otherwise miss parameter or signal
behavior. Run a bounded authenticated local transfer fixture, covering the
existing interruption cases if available, and check Cli output/ack validation
for receipts. Run format, scoped Clippy and a measured Ripwire delta against
`12918f6`. Report any parser/scanner blind spots and newly flagged complexity
instead of asserting repository-wide cleanliness. Integrated review must
verify that only the existing copy front-end behavior moves. Later increments
for GC and remote dispatch need their own approval.
