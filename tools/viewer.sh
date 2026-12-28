#!/usr/bin/env bash
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd)
exec bash "$project/tools/check.sh" viewer "$@"
