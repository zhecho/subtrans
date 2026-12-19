#!/bin/sh
# Publishes master to the public GitHub repository (main), with every author and committer email
# replaced by the GitHub noreply address. The rewrite is the same every time, so each run adds the
# new commits on top of what GitHub has: a plain push, never a force push. Run after pushing to
# origin (GitLab), which keeps the original history.
set -eu

GITHUB_URL="git@github.com:zhecho/subtrans.git"
NOREPLY="8238102+zhecho@users.noreply.github.com"

repo=$(git rev-parse --show-toplevel)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

git clone --quiet --no-local --single-branch --branch master "$repo" "$tmp/subtrans"
cd "$tmp/subtrans"
git filter-repo --quiet --force --email-callback "return b'$NOREPLY'"
if git log --format='%ae%n%ce' | grep -qv "^$NOREPLY\$"; then
  echo "error: an email other than $NOREPLY is left in the history" >&2
  exit 1
fi
git push "$GITHUB_URL" master:main
echo "published $(git rev-parse --short HEAD) to $GITHUB_URL (main)"
