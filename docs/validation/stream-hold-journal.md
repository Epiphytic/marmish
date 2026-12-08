# Stream publication hold journal validation

Linux AMD64 passed all 139 native journal tests in 118.46 seconds.
The suite exercised fresh schemas and upgrades, malformed legacy
uncertainty rollback, exact record binding, late transport proof,
transport-acknowledgement history eviction and uncertain-row retention.
The older format-4 fixture exercises separate transitions to format 7
and format 8. Scoped Rustfmt, diff whitespace and Ripwire review passed.

The format-8 journal foundation is staged on the reconciliation feature
branch. A binary assembled from that branch upgrades existing journals
on open. Operator inspection, acknowledgement, launch fencing and live
relay qualification are pending later increments. Keep this foundation
with the feature until those increments are integrated and reviewed.
