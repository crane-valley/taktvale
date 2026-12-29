#!/usr/bin/env bash
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd)
jobs=${CARGO_BUILD_JOBS:-}
source "$project/toolchain.lock"
home="$HOME/taktvale-phase1"
rattle="$home/$RATTLE_REV/rattle"
export CARGO_HOME="$home/cargo" RUSTUP_HOME="$home/rustup" BAZELISK_HOME="$home/bazelisk"
export RUSTUP_TOOLCHAIN="$NIGHTLY" CARGO_BUILD_JOBS="${jobs:-$CARGO_BUILD_JOBS}"
unset CARGO_BUILD_BUILD_DIR CARGO_BUILD_TARGET_DIR
export PATH="$home/bin:$CARGO_HOME/bin:/usr/local/bin:/usr/bin:/bin"
manifest="$project/tools/check/Cargo.toml"
mode=--locked
root=${TAKTVALE_ARTIFACT_ROOT:-$home}

# The launcher cannot be built inside a generation that it will seal or prune.
artifacts() {
  exec cargo run "$mode" --manifest-path "$manifest" --target-dir "$home/artifact-tool" \
    --bin artifacts -- "$@"
}

case ${1:-} in
  artifacts)
    shift
    artifacts "$@"
    ;;
  accept|test-worker|demo)
    set -- check "$1" "${2:?Specify the worker path}"
    ;;
  replay)
    set -- check replay "${2:?Specify the worker path}" "${3:?Specify the log path}" "${@:4}"
    ;;
  locks)
    shift
    case "$#:${1:-}" in
      0:) mode=--locked ;;
      1:--frozen) mode=--frozen ;;
      *) echo 'Usage: bash tools/check.sh locks [--frozen]' >&2; exit 2 ;;
    esac
    set -- check locks "$project" "$@"
    ;;
  quick|package|consumer) ;;
  playkit|build-report|localize|workflow) mode=--frozen ;;
  viewer)
    export TAKTVALE_VIEWER_RUNTIME="$home/viewer-runtime/usr"
    set -- viewer "${2:-$home/viewer-worker}" "${@:3}"
    ;;
  probes|contact|movement|room|combat|consensus|all)
    exec 9>"$home/run.lock"
    flock -n 9 || { echo 'Another setup or build is running.' >&2; exit 75; }
    bash "$project/tools/phase1.sh" check
    cmp "$rattle/build/stage5/rattle" "$rattle/build/rattle"
    set -- check "$1" "$project" "$rattle" "$BAZEL_JOBS"
    ;;
  *) echo 'Usage: bash tools/check.sh quick | artifacts ... | build-report ... | localize ... | consumer portable|warp|desktop | workflow portable|kits NEW_DIRECTORY [--edits FILE] | package [--clean UBUNTU_BASE] | package --release PROFILE PLAN [--previous REVISION INSTALL] | playkit CRATE [OPTIONS] | viewer [WORKER [ARGS...]] | locks [--frozen] | probes | contact | movement | room | combat | consensus | all | accept WORKER | demo WORKER | test-worker WORKER | replay WORKER LOG [TICK=HEX ...]' >&2; exit 2 ;;
esac
artifacts project "$root" "$project" "$@"
