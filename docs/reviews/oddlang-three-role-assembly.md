# Three-role assembly and artifact qualification review

Claude Code reviewed the generated frontend and worker projections, shared native operations, independent reference build and portable test suite at 30667b1 and 7b5865b. Static review found the ordering of initialization and dispatch consistent with the original and identified gaps in test isolation and coverage.

The revised suite uses a local status operation for the new-session error and gives stateful cases separate, disposable candidate and reference paths. New local failure cases exercise native operation boundaries. The scope manifest pins the command inventory and graphs, maps cases to declarations and lists the unexercised outcomes. The runner rejects two paths resolving to the same executable. The packager requires the independently checked-out reference workspace to recreate its own binary files.

An earlier workflow review identified the unbound test kit, shared provenance and unconditional macOS custody failure. The distribution receipt now binds the reference kit digest, the comparison uses an independent pinned Marmish source tree, and the workflow calls the upstream macOS custody harness on a pool provisioned for that purpose. The source and oracle compilation run in the same build job. A separately attested build is outside the scope of this receipt.

The local receipt records the source, compiler, archive and executable digests. Self-hosted CI qualification remains open until the workflow runs on the trusted default branch.

Claude Code rereviewed 19a190d with repository inspection enabled. It confirmed the isolation, graph scope and independent-executable fixes, and requested a receipt for the expanded 341-case suite. The updated macOS receipt pins that contract, the reviewed source and the extracted 0.3.1-odd.3 archive. The package passed all 341 cases against the pinned original.
