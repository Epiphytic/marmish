# Stream runtime maintenance module

Beads marmish-8zu. Base 23bc7c3. Move reclaim_stream_state into an
impl MdkOwner in crates/marmish-native/src/stream_maintenance.rs.
Declare #[path = "stream_maintenance.rs"] mod stream_maintenance;
inside stream_runtime.rs. Expose the existing method as pub(super)
to the parent and retain current progress_streams call order. Import
only needed types and helpers, including the existing now and invalid.
Copy the function body verbatim with no new helpers or parameters.

Always take at most one available completion before maintenance, including
during shutdown. If not stopping and 30 seconds are due, run stream
maintenance, then check engine_present_readonly and claim at most one
copy candidate. Construct CopyGcRequest with copy_cwd and its own
existing checked time sample. Roll back only on try_copy_gc enqueue
rejection. Sample time at the existing call sites. Check expiration only
by the bounded live keys, then set last_maintenance. Any propagated
error before that point also prevents live retention on that call.

Always apply live retention outside the due check, with an empty expired
set on skipped maintenance. Expired finished runners are evicted before
the fallback can preserve live.preparing or finished-but-buffered
stdout or stderr. Preserve the exact predicate and snapshot calls.
The journal, authentication, configuration, schema and CLI stay the same.

Reconstruct and compare the full function body against the base byte for
byte. Existing runtime, worker and journal checks will be run with the
filters mdk_adapter::trust_tests, mdk_adapter::stream_runtime::tests,
journal::stream_store, journal::copy_store and command_engine::tests.
Check that libtest lists nonzero matching runtime cases that call
progress_streams(). They cover part of the path. Scheduling
and rollback edge cases, the 30-second clock gate and the live eviction
precedence are evidenced here by identical method bodies, not by a new
runtime fixture. Run targeted Rustfmt, strict native Clippy,
git diff --check, Ripwire delta and caller impact checks, and update
and check the staged ontology. Report branch baselines and unaffected
behavior without claiming fewer decisions. Later phases handle
prepare_streams and request projection separately.
