#!/bin/sh
# Packs Subtrans Link, uploads it to the Chrome Web Store and submits it for review.
#   tools/publish-store.sh            pack, upload, submit
#   tools/publish-store.sh --status   only show the store's published and submitted versions
# Needs CWS_PUBLISHER_ID (developer dashboard, Publisher > Settings) and CWS_SERVICE_ACCOUNT (the
# email of the service account linked in the dashboard's Account section). No key file: gcloud
# impersonates the service account, so its user needs roles/iam.serviceAccountTokenCreator on it.
set -eu

ITEM="mpfkljfjciobecokeiaafiodfnlmmkkg"
SCOPE="https://www.googleapis.com/auth/chromewebstore"
: "${CWS_PUBLISHER_ID:?set it to the publisher ID from the developer dashboard}"
: "${CWS_SERVICE_ACCOUNT:?set it to the email of the linked service account}"
case "${1:-}" in
  ""|--status) ;;
  *) echo "usage: $0 [--status]" >&2; exit 2 ;;
esac

cd "$(git rev-parse --show-toplevel)"
API="https://chromewebstore.googleapis.com"
PATH_V2="v2/publishers/$CWS_PUBLISHER_ID/items/$ITEM"
TOKEN=$(gcloud auth print-access-token --impersonate-service-account="$CWS_SERVICE_ACCOUNT" --scopes="$SCOPE")

# The token goes through stdin, so it never shows in the process list.
api() { printf 'Authorization: Bearer %s\n' "$TOKEN" | curl -sS --fail-with-body -H @- "$@"; }
field() { node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s)[process.argv[1]]??""))' "$1"; }
status() { api "$API/$PATH_V2:fetchStatus"; }

if [ "${1:-}" = "--status" ]; then
  status
  exit
fi

version=$(node -p 'require("./helper/manifest.json").version')
zip="build/subtrans-link-$version.zip"
node tools/pack-helper/pack.mjs

echo "uploading $zip"
reply=$(api -X POST -T "$zip" "$API/upload/$PATH_V2:upload") || { echo "$reply" >&2; exit 1; }
state=$(printf '%s' "$reply" | field uploadState)
tries=0
while [ "$state" = "IN_PROGRESS" ] && [ "$tries" -lt 30 ]; do
  sleep 5
  tries=$((tries + 1))
  reply=$(status) || { echo "$reply" >&2; exit 1; }
  state=$(printf '%s' "$reply" | field lastAsyncUploadState)
done
if [ "$state" != "SUCCEEDED" ]; then
  echo "error: upload state is '$state', not submitted: $reply" >&2
  exit 1
fi

echo "submitting $version for review"
api -X POST "$API/$PATH_V2:publish"
echo
status
