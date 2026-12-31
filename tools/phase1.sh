#!/usr/bin/env bash
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd)
source "$project/toolchain.lock"
home="$HOME/taktvale-phase1"
src="$home/$RATTLE_REV"
logs="$home/logs"
export CARGO_HOME="$home/cargo" RUSTUP_HOME="$home/rustup" BAZELISK_HOME="$home/bazelisk"
export PATH="$home/bin:$CARGO_HOME/bin:/usr/local/bin:/usr/bin:/bin"
export CARGO_BUILD_JOBS

download() {
  local url=$1 file=$2 hash=$3
  if [[ ! -f "$file" ]]; then
    curl --fail --location --silent --show-error --retry 2 "$url" -o "$file.part"
    echo "$hash  $file.part" | sha256sum -c -
    mv "$file.part" "$file"
  fi
  echo "$hash  $file" | sha256sum -c -
}

prepare() {
  local bare=${1:?Specify the Rattle bare repository path}
  [[ $(uname -sm) == 'Linux x86_64' ]] && grep -qw avx2 /proc/cpuinfo || {
    echo 'Expected x86-64 Linux with AVX2.' >&2
    return 1
  }
  for tool in gcc make git curl tar; do command -v "$tool"; done
  git --git-dir="$bare" cat-file -e "$RATTLE_REV^{commit}"
  if [[ ! -d "$src" ]]; then
    local temp
    temp=$(mktemp -d "$home/source.XXXXXXXX")
    git --git-dir="$bare" archive "$RATTLE_REV" | tar -xf - -C "$temp"
    mv -T "$temp" "$src"
  fi
  mkdir -p "$home/bin" "$home/downloads"
  cd "$home/downloads"
  download "https://github.com/bazelbuild/bazelisk/releases/download/$BAZELISK/bazelisk-linux-amd64" bazelisk-linux-amd64 "$BAZELISK_SHA"
  install -m 755 bazelisk-linux-amd64 "$home/bin/bazel"
  download "https://static.rust-lang.org/rustup/archive/$RUSTUP/x86_64-unknown-linux-gnu/rustup-init" rustup-init "$RUSTUP_SHA"
  if [[ ! -x "$CARGO_HOME/bin/rustup" ]]; then
    chmod +x rustup-init
    ./rustup-init -y --no-modify-path --default-toolchain none --profile minimal
  fi
  cd "$src/antt"
  rustup toolchain install --no-self-update "$NIGHTLY" --profile minimal --component clippy,rustfmt --target x86_64-unknown-linux-musl
}

check() {
  cd "$src/antt"
  local compiler
  compiler=$(rustc -Vv)
  echo "$compiler"
  grep -Fx "commit-hash: $RUST_REV" <<< "$compiler" > /dev/null
  rustup target list --installed | grep -Fx x86_64-unknown-linux-musl
  cargo -V
  gcc --version | sed -n '1p'
  cd "$src/rattle"
  echo "$CARGO_LOCK_SHA  ../antt/Cargo.lock" | sha256sum -c -
  echo "$BAZEL_LOCK_SHA  MODULE.bazel.lock" | sha256sum -c -
  bazel --version | grep -Fx "bazel $BAZEL"
}

smoke() {
  cd "$src/rattle"
  cmp build/stage4/rattle build/stage5/rattle
  cmp build/stage5/rattle build/rattle
  sha256sum build/rattle
  printf 'Taktvale Phase 1\n' > "$logs/input"
  # Keep the Bazel server from inheriting the build lock.
  bazel run --jobs="$BAZEL_JOBS" //tests/programs/cat < "$logs/input" > "$logs/output" 9>&-
  cmp "$logs/input" "$logs/output"
  cmp bazel-bin/tests/programs/cat/cat bazel-bin/tests/programs/cat/cat.verdict
  bazel test --jobs="$BAZEL_JOBS" //tests/runner/stack:stack_test 9>&-
}

if [[ ${1:-} == status ]]; then
  cat "$logs/status"
  tail -n 8 "$logs/latest.log"
  exit
fi
if [[ ${1:-} == shell ]]; then
  cd "$src/rattle"
  exec bash --noprofile --norc -i
fi
mkdir -p "$logs"
if [[ ${1:-} == check ]]; then check; exit; fi
if [[ ${1:-} == probes ]]; then exec bash "$project/tools/check.sh" probes; fi
exec 9>"$home/run.lock"
flock -n 9 || { echo 'Another setup or build is running.' >&2; exit 75; }
case ${1:-} in
  prepare) prepare "${2:-}"; check ;;
  bundle)
    mkdir -p "$home/downloads"
    check
    asset="$RATTLE_ASSET"
    download "$RATTLE_SOURCE/releases/download/cv-rattle-$RATTLE_RELEASE/$asset" "$home/downloads/$asset" "$RATTLE_BUNDLE_SHA"
    ;;
  build)
    log="$logs/$(date -u +%Y%m%dT%H%M%SZ).log"
    ln -sfn "$log" "$logs/latest.log"
    exec > >(tee "$log") 2>&1
    trap 'rc=$?; if ((rc)); then echo "Failed ($rc) at line $LINENO" > "$logs/status"; fi' EXIT
    echo 'Checking toolchain' > "$logs/status"
    check
    if [[ ! -x build/rattle ]]; then
      echo 'Bootstrapping Rattle' > "$logs/status"
      "$BOOTSTRAP"
    fi
    echo 'Checking samples' > "$logs/status"
    smoke
    echo 'Bootstrap and smoke checks passed' | tee "$logs/status"
    ;;
  *) echo 'Usage: bash tools/phase1.sh prepare <bare-repo> | check | bundle | build | probes | status | shell' >&2; exit 2 ;;
esac
