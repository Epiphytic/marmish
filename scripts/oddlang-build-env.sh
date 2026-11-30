#!/usr/bin/env bash
# Build production Linux assets on the supported glibc baseline using only a
# rootless engine. Containers get the checkout read-only and their own workspace.
set -euo pipefail
: "${EPIPHYTIC_EXECUTION_ID:?expected an admitted Epiphytic job}"
test "$(id -u)" -ne 0
[[ $1 == tools || $1 == package ]]
if [[ $(uname -s) == Darwin ]]; then
  exec bash scripts/oddlang-ci.sh "$1"
fi
docker info --format '{{json .SecurityOptions}}' | grep -q '"name=rootless"'
suffix="oddlang-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}-${EXPECTED_TARGET}-$1"
image="marmish-$suffix"
test -z "$(docker ps -a --filter "name=^/$suffix$" --format '{{.Names}}')"
cleanup() {
  docker rm -f "$suffix" >/dev/null 2>&1 || true
  docker image rm "$image" >/dev/null 2>&1 || true
  local remaining
  remaining=$(docker ps -a --filter "name=^/$suffix$" --format '{{.Names}}') || exit 1
  [[ -z $remaining ]] || exit 1
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
docker build -t "$image" - <<'DOCKERFILE'
FROM ubuntu@sha256:2198e4c65076e9cb0b3d695219df667c0e3b0072da64ca3c2648aca17dcecaf5
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends build-essential git ca-certificates curl pkg-config clang cmake perl python3 jq file rsync libssl-dev libclang-dev protobuf-compiler libdbus-1-dev dbus-bin && rm -rf /var/lib/apt/lists/* && useradd --create-home --uid 12000 builder
USER builder
WORKDIR /home/builder
ENV PATH=/opt/rust/bin:/opt/node/bin:/usr/local/bin:/usr/bin:/bin
DOCKERFILE
toolchain=$(rustc --print sysroot)
node_root=$(dirname "$(dirname "$(command -v node)")")
docker create --name "$suffix" --cap-drop ALL --security-opt no-new-privileges \
  --mount "type=bind,source=$PWD,target=/checkout,readonly" \
  --mount "type=bind,source=$toolchain,target=/opt/rust,readonly" \
  --mount "type=bind,source=$node_root,target=/opt/node,readonly" \
  -e EPIPHYTIC_EXECUTION_ID -e EXPECTED_TARGET -e SIGNING -e MINIMUM -e EDITION \
  -e GITHUB_SHA -e MARMISH_BUILD_COMMIT -e CARGO_INCREMENTAL -e CARGO_BUILD_JOBS \
  -e CARGO_PROFILE_DEV_DEBUG -e RUNNER_TEMP=/home/builder/output \
  "$image" bash -euo pipefail -c '
    test "$(getconf GNU_LIBC_VERSION)" = "glibc 2.39"
    mkdir src "$RUNNER_TEMP"
    cd src
    tar -C /checkout --exclude=target --exclude=node_modules -cf - . | tar xf -
    bash scripts/oddlang-ci.sh "$1"
  ' bash "$1" >/dev/null
docker start --attach "$suffix"
test "$(docker inspect --format '{{.State.ExitCode}}' "$suffix")" = 0
if [[ $1 == tools ]]; then
  docker cp "$suffix:/home/builder/output/installed-tools" "$RUNNER_TEMP/"
else
  docker cp "$suffix:/home/builder/output/test-kit" "$RUNNER_TEMP/"
  docker cp "$suffix:/home/builder/output/distribution" "$RUNNER_TEMP/"
  if [[ $EXPECTED_TARGET == x86_64-unknown-linux-gnu ]]; then
    docker cp "$suffix:/home/builder/output/render-tool" "$RUNNER_TEMP/"
  fi
fi
