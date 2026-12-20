#!/usr/bin/env bash
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd)
source "$project/toolchain.lock"
home="$HOME/taktvale-phase1"
rattle="$home/$RATTLE_REV/rattle"
exec 9>"$home/run.lock"
flock -n 9 || { echo 'Another setup or build is running.' >&2; exit 75; }
bash "$project/tools/phase1.sh" check
cmp "$rattle/build/stage5/rattle" "$rattle/build/rattle"
export CARGO_HOME="$home/cargo" RUSTUP_HOME="$home/rustup" BAZELISK_HOME="$home/bazelisk"
export PATH="$home/bin:$CARGO_HOME/bin:/usr/local/bin:/usr/bin:/bin"
exec python3 -B -u "$project/tests/movement/verify.py" "$rattle" "$BAZEL_JOBS"
