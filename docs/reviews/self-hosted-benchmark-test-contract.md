# Self-hosted benchmark test contract

Beads issue `marmish-nj3` updates the release automation assertions for the
existing benchmark worker contract. Workflow files are unchanged.

Agy Gemini 4 Neon High did not complete the headless design or code review.
Claude Code Opus approved the design in session
`77eefc5b-1d13-4cda-95d5-3ca073131eed` and approved staged tree
`7adcbad29c7fa6329afdd1877fb4fdf9011c7a9b` in auto mode in session
`149498db-f0e6-4b30-8b8d-6675f3d1f0a7`. The reviewer reproduced all 14 mutations
and verified the exact benchmark input, caller guard and environment bindings,
the streaming input contract, and the publisher's runner selection.

The reviewer ran 25 release automation tests, the full local Python tools
suite (1,041 tests, 9 skips), 269 Node tests, and the staged ontology check.
All passed. The scope covers static workflow contracts. Native runner
assignment and the legacy macOS zombie group check require separate evidence.

The unchanged baseline failed two release automation tests. The sanitized
reports for GitHub Actions run 48401260144 show those same two failures across
Linux AMD64, Linux ARM64 and macOS ARM64, with a separate macOS failure in
`NativeLifetimeTests.test_native_zombie_group_proof`. All three installer
smoke jobs passed in that run.
