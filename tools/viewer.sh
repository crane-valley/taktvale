#!/usr/bin/env bash
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd)
source "$project/toolchain.lock"
home="$HOME/taktvale-phase1"
export CARGO_HOME="$home/cargo" RUSTUP_HOME="$home/rustup"
export RUSTUP_TOOLCHAIN="$NIGHTLY" CARGO_TARGET_DIR="$home/viewer-target"
export PATH="$home/bin:$CARGO_HOME/bin:/usr/local/bin:/usr/bin:/bin"
runtime="$home/viewer-runtime/usr"
if [[ -d "$runtime" ]]; then
    export LD_LIBRARY_PATH="$runtime/lib/x86_64-linux-gnu:$runtime/lib/x86_64-linux-gnu/pulseaudio${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export PATH="$runtime/bin:$PATH"
fi
exec cargo run --release --locked --manifest-path "$project/viewer/Cargo.toml" -- "${1:-$home/viewer-worker}" "${@:2}"
