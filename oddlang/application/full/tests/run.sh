#!/usr/bin/env bash
# Compare the exact staged product to an independently built original distribution.
set -euo pipefail
if [[ $# != 4 ]]; then
  echo 'usage: run.sh ODDLANG CANDIDATE_DIR REFERENCE_DIR NEW_REPORT' >&2
  exit 64
fi
compiler=$1
candidate=$(cd "$2" && pwd -P)
reference=$(cd "$3" && pwd -P)
report=$4
test "$candidate" != "$reference"
here=$(cd "$(dirname "$0")" && pwd -P)
scratch=$(mktemp -d)
scratch=$(cd "$scratch" && pwd -P)
trap 'rm -rf "$scratch"' EXIT
for name in marmish marmishd; do
  for role in candidate reference; do
    mkdir -p -m 700 "$scratch/$name/$role/prefix" "$scratch/$name/$role/bin"
  done
done
hash() { shasum -a 256 "$1" | cut -d' ' -f1; }
artifacts='{}'
for name in marmish marmishd marmish-worker; do
  for role in candidate reference; do
    if [[ $role == candidate ]]; then exe="$candidate/$name"; else exe="$reference/$name"; fi
    test -f "$exe" && test -x "$exe" || { echo "missing executable: $exe" >&2; exit 1; }
    artifacts=$(jq -cn --argjson a "$artifacts" --arg n "$role-$name" --arg r "$role" \
      --arg path "$exe" --arg sha "$(hash "$exe")" '$a + {($n):{path:$path,role:$r,sha256:$sha}}')
  done
done
jq -n --argjson artifacts "$artifacts" \
  '{format:"oddlang-test-bindings-v1",artifacts:$artifacts,timeoutMs:30000,captureLimit:1048576}' > "$scratch/bindings.json"
cp "$here/contract.json" "$scratch/contract.json"
# Only the disposable installations' absolute paths vary across deployments.
jq --arg root "$scratch" 'walk(if type == "string" then split("@CASE_ROOT@") | join($root) else . end)' \
  "$here/suite.json" > "$scratch/suite.json"
"$compiler" test check "$scratch/suite.json" "$scratch/bindings.json" > "$scratch/check.json"
"$compiler" test run "$scratch/suite.json" "$scratch/bindings.json" --report "$report"
