#!/usr/bin/env bash
# Run the upstream offline tooling gate on the checked-out revision.
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd -P)
revision=$(git -C "$repo" rev-parse HEAD)

# The macOS worker cleanup tests require waitid with WNOWAIT. Some Python
# builds on the same host lack these bindings even when the OS provides them.
interpreter=
for executable in python3 python3.14 python3.13 python3.12 python3.11; do
  if command -v "$executable" >/dev/null && "$executable" -c '
import os, sys, tarfile
sys.exit(not (sys.version_info >= (3, 11) and hasattr(tarfile, "data_filter")
              and hasattr(os, "waitid") and hasattr(os, "WNOWAIT")))
'; then
    interpreter=$("$executable" -c 'import sys; print(sys.executable)')
    break
  fi
done
if [[ -z "$interpreter" ]]; then
  echo "Tooling tests require Python 3.11+ with tarfile.data_filter, os.waitid and os.WNOWAIT." >&2
  exit 1
fi

# The compiler-fixture tests reject Cargo configuration in any ancestor of
# the source tree. Use a clean local checkout outside runner home directories.
tmp_base=$(cd /tmp && pwd -P)
scratch=$(mktemp -d "$tmp_base/marmish-python.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
git clone --quiet --local --no-hardlinks --no-checkout "$repo" "$scratch/source"
git -C "$scratch/source" checkout --quiet --detach "$revision"
mkdir -m 700 "$scratch/temp"
export TMPDIR="$scratch/temp"
export PATH="$(dirname "$interpreter"):$PATH"
cd "$scratch/source"
printf 'Tooling source %s on %s with %s\n' "$revision" "$(uname -sm)" "$("$interpreter" --version)"
PYTHONPATH=tools "$interpreter" -m unittest discover -s tools -p 'test_*.py'
