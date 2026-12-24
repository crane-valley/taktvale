#!/usr/bin/env bash
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd)
source "$project/toolchain.lock"
home="$HOME/taktvale-phase1"
rattle="$home/$RATTLE_REV/rattle"
export CARGO_HOME="$home/cargo" RUSTUP_HOME="$home/rustup" BAZELISK_HOME="$home/bazelisk"
export RUSTUP_TOOLCHAIN="$NIGHTLY" CARGO_TARGET_DIR="$home/check-target"
export PATH="$home/bin:$CARGO_HOME/bin:/usr/local/bin:/usr/bin:/bin"
manifest="$project/tools/check/Cargo.toml"
case ${1:-} in
  artifacts)
    shift
    exec cargo run --locked --manifest-path "$manifest" --bin artifacts -- "$@"
    ;;
  accept)
    exec cargo run --release --locked --manifest-path "$manifest" -- accept "${2:?Specify the worker path}"
    ;;
  test-worker)
    exec cargo run --release --locked --manifest-path "$manifest" -- test-worker "${2:?Specify the worker path}"
    ;;
  replay)
    exec cargo run --release --locked --manifest-path "$manifest" -- replay "${2:?Specify the worker path}" "${3:?Specify the log path}" "${@:4}"
    ;;
  demo)
    exec cargo run --release --locked --manifest-path "$manifest" -- demo "${2:?Specify the worker path}"
    ;;
  locks)
    shift
    case "$#:${1:-}" in
      0:) mode=--locked ;;
      1:--frozen) mode=--frozen ;;
      *) echo 'Usage: bash tools/check.sh locks [--frozen]' >&2; exit 2 ;;
    esac
    exec cargo run "$mode" --manifest-path "$manifest" -- locks "$project" "$@"
    ;;
  quick)
    cargo fmt --all --manifest-path "$manifest" --check
    cargo clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings
    exec cargo test --locked --manifest-path "$manifest"
    ;;
  probes|contact|movement|room|combat|all) ;;
  *) echo 'Usage: bash tools/check.sh quick | artifacts ... | locks [--frozen] | probes | contact | movement | room | combat | all | accept WORKER | demo WORKER | test-worker WORKER | replay WORKER LOG [TICK=HEX ...]' >&2; exit 2 ;;
esac
exec 9>"$home/run.lock"
flock -n 9 || { echo 'Another setup or build is running.' >&2; exit 75; }
bash "$project/tools/phase1.sh" check
cmp "$rattle/build/stage5/rattle" "$rattle/build/rattle"
exec cargo run --release --locked --manifest-path "$manifest" -- "$1" "$project" "$rattle" "$BAZEL_JOBS"
