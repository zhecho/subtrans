#!/bin/sh
# Publishes master to the public GitHub repository (main), with every author and committer email
# replaced by the GitHub noreply address, docs/superpowers/ (design specs and plans) left out of
# every commit, and the publishing sections cut from every version of the README; commits left empty
# are dropped. The rewrite is the same every time, so each run adds the new commits on top of what
# GitHub has: a plain push. Only a change to the rewrite itself needs a forced one. Arguments go to
# git push, for example --dry-run or --force-with-lease=main:<commit on GitHub>. Run after pushing
# to origin (GitLab), which keeps the original history.
set -eu

GITHUB_URL="git@github.com:zhecho/subtrans.git"
NOREPLY="8238102+zhecho@users.noreply.github.com"

repo=$(git rev-parse --show-toplevel)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

git clone --quiet --no-local --single-branch --branch master "$repo" "$tmp/subtrans"
cd "$tmp/subtrans"
git filter-repo --quiet --force --path docs/superpowers --invert-paths --email-callback "return b'$NOREPLY'" \
  --blob-callback '
if blob.data.startswith(b"# Subtrans\n"):
    blob.data = re.sub(rb"(?ms)^## (?:\d+\. )?Publish.*?(?=^## |\Z)", b"", blob.data)
    blob.data = blob.data.replace(b" (section 5)", b"")
'
if git log --format='%ae%n%ce' | grep -qv "^$NOREPLY\$"; then
  echo "error: an email other than $NOREPLY is left in the history" >&2
  exit 1
fi
if [ -n "$(git log --format=%H -- docs/superpowers)" ]; then
  echo "error: docs/superpowers is left in the history" >&2
  exit 1
fi
if [ -n "$(git log --format=%H -G'^#+ .*Publish|webstore/devconsole|Submit for review' -- README.md)" ]; then
  echo "error: publishing steps are left in the README's history" >&2
  exit 1
fi
git push "$@" "$GITHUB_URL" master:main
echo "pushed $(git rev-parse --short HEAD) to $GITHUB_URL (main)"
