# Terminal grant integration review

Agy approved the design in `44374640-6a78-4cc8-96de-966e01c641c0`
and the final config and setup code in
`d4255e1e-81fe-41c0-8585-85a1d9e51d84`. The reviewer checked the
closed config schema, independent shell policy, and normalized atomic
revocation, including the final extraction of the revocation helper.

Both the author and reviewer ran 21 config tests and 10 setup tests
on Linux AMD64. The five Terminal-specific cases include real setup
writes and readback on disk. Default and installed-checks strict
all-target native Clippy, scoped Rustfmt, and staged ontology checks
passed. Workspace Rustfmt reported differences in three unchanged files.
The checked-out code accepts and maintains the grant section. It does
not open a Terminal listener. The branch awaits a runtime consumer.
