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
for name in marmish marmishd marmish-worker; do
  if [[ "$candidate/$name" -ef "$reference/$name" ]]; then
    echo "candidate and reference resolve to the same executable: $name" >&2
    exit 1
  fi
done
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
for source in frontend worker; do
  pin=$(jq -er --arg key "$source" '.graphs[$key].sha256' "$here/scope.json")
  [[ "$(hash "$here/../$source.json")" == "$pin" ]] || { echo "$source graph changed; review local artifact scope" >&2; exit 1; }
done
inventory="$here/../../inventory.json"
[[ "$(hash "$inventory")" == "$(jq -er .commandInventory.sha256 "$here/scope.json")" ]] || {
  echo "command inventory changed; review local artifact scope" >&2; exit 1;
}
jq -en --slurpfile scope "$here/scope.json" --slurpfile suite "$here/suite.json" \
  --slurpfile contract "$here/contract.json" --slurpfile inventory "$inventory" \
  --slurpfile frontend "$here/../frontend.json" --slurpfile worker "$here/../worker.json" \
  -f "$here/check-scope.jq" > /dev/null
jq -r '[.cases[].steps[].env.HOME? // empty | select(startswith("@CASE_ROOT@/local/"))
         | ltrimstr("@CASE_ROOT@/local/")] | unique[]' "$here/suite.json" > "$scratch/homes"
while IFS= read -r home_id; do
  [[ "$home_id" =~ ^[cd]/[a-z]{3,4}/[rc]$ ]] || { echo "invalid case home: $home_id" >&2; exit 1; }
  mkdir -p -m 700 "$scratch/local/$home_id/state" "$scratch/local/$home_id/data"
done < "$scratch/homes"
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
# Bind case-owned absolute paths for the filesystem, socket and installer fixtures.
jq --arg root "$scratch" 'walk(if type == "string" then split("@CASE_ROOT@") | join($root) else . end)' \
  "$here/suite.json" > "$scratch/suite.json"
"$compiler" test check "$scratch/suite.json" "$scratch/bindings.json" > "$scratch/check.json"
"$compiler" test run "$scratch/suite.json" "$scratch/bindings.json" --report "$report"
