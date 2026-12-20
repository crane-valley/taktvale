#!/usr/bin/env bash
set -euo pipefail

base=$(git rev-parse --verify --end-of-options "${1:?Specify the base}^{commit}")
head=$(git rev-parse --verify --end-of-options "${2:?Specify the head}^{commit}")
if [[ $(git rev-parse --is-shallow-repository) != false ]]; then
  echo 'DCO checks require complete commit history.' >&2
  exit 1
fi

commits=$(git rev-list --no-merges "$base..$head")
failed=0
for commit in $commits; do
  author=$(git show -s --format='%an <%ae>' "$commit")
  trailers=$(git show -s --format='%(trailers:key=Signed-off-by,valueonly,unfold)' "$commit")
  if [[ ! $author =~ ^.+\ \<[^[:space:]\<\>]+@[^[:space:]\<\>]+\>$ ]] ||
     ! grep -Fxq -- "$author" <<< "$trailers"; then
    printf 'Missing matching DCO sign-off on %.12s. See CONTRIBUTING.md.\n' "$commit" >&2
    failed=1
  fi
done
exit "$failed"
