#!/usr/bin/env bash
# Adds a server release to the releases feed and publishes it (decisions 0189, 0191): the
# feed every server reads, at https://scribant.app/releases.json, with its signature beside
# it as releases.json.sig.
#
#   scripts/release/publish-feed.sh <version> <server image@digest> <converter image@digest>
#   scripts/release/publish-feed.sh --dry-run <out dir>
#   scripts/release/publish-feed.sh --check-site
#
# The feed that is there is fetched and its signature checked: a feed that is not ours is
# never built on. The release is added from its notes, docs/releases/<version>.md, the new
# feed is signed with the key that signs the images, as `cosign sign-blob` signs, and the
# signature is checked against deploy/cosign.pub before anything is put in place.
#
# The account SITE_SSH_TARGET (user@host) logs in over SFTP to the folder the site serves;
# SITE_SSH_KEY_PATH is its private key, and SITE_SSH_KNOWN_HOSTS_PATH the host's key.
# SITE_SSH_PORT is the host's SSH port, when it is not 22.
# COSIGN_PRIVATE_KEY and COSIGN_PASSWORD are the signing key, as the image workflow has them.
#
# --check-site proves the site's account before a release needs it: it puts a small file in
# the folder as a release puts the feed, reads it back from https://scribant.app/, and
# removes it. It signs nothing and leaves the feed alone.
#
# --dry-run makes and signs a feed of the tests' own release in <out dir>, and publishes
# nothing: a pull request proves the signing this way, and the server's image then reads it.
set -euo pipefail
cd "$(dirname "$0")/../.."

# The key a feed's signature is checked with: ours, unless a test names its own.
public_key=${FEED_PUBLIC_KEY:-deploy/cosign.pub}

# The signature a server reads is the one alone, in base64, not cosign's newer bundle. Later
# versions of cosign must be told so, with flags that earlier ones do not know: each call is
# tried with them, and again without when cosign says it does not know a flag.
cosign_old_form() {
  local command=$1 log status
  shift
  log=$(mktemp)
  for flags in "--new-bundle-format=false --use-signing-config=false" "--new-bundle-format=false" ""; do
    status=0
    # shellcheck disable=SC2086
    cosign "$command" $flags "$@" > /dev/null 2> "$log" || status=$?
    if [ "$status" -eq 0 ] || ! grep -q "unknown flag" "$log"; then
      break
    fi
  done
  [ "$status" -eq 0 ] || cat "$log" >&2
  rm -f "$log"
  return "$status"
}

sign() {
  local feed=$1
  : "${COSIGN_PRIVATE_KEY:?the key that signs the images}"
  cosign_old_form sign-blob --yes --tlog-upload=false --key env://COSIGN_PRIVATE_KEY \
    --output-signature "$feed.sig" "$feed"
  # cosign keeps what it writes to itself; a signature is for everyone to read.
  chmod 0644 "$feed" "$feed.sig"
  if ! ours "$feed"; then
    echo "The feed was signed, but not by the key in $public_key." >&2
    return 1
  fi
}

# Whether `feed`'s signature beside it is our key's.
ours() {
  local feed=$1
  cosign_old_form verify-blob --insecure-ignore-tlog=true --key "$public_key" \
    --signature "$feed.sig" "$feed" 2> /dev/null
}

if [ "${1:-}" = "--dry-run" ] && [ $# -eq 2 ]; then
  out=$2
  mkdir -p "$out"
  cp scripts/release/testdata/releases.json "$out/releases.json"
  sign "$out/releases.json"
  echo "A feed was made and signed in $out, and its signature is ours. Nothing was published."
  exit 0
fi

if [ "${1:-}" != "--check-site" ] && [ $# -ne 3 ]; then
  echo "usage: $0 <version> <server image@digest> <converter image@digest>" >&2
  echo "       $0 --dry-run <out dir>" >&2
  echo "       $0 --check-site" >&2
  exit 2
fi
: "${SITE_SSH_TARGET:?user@host of the site's account}"
: "${SITE_SSH_KEY_PATH:?its private key}"
: "${SITE_SSH_KNOWN_HOSTS_PATH:?the host's key}"

ssh_options=(-o BatchMode=yes -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes
  -o "UserKnownHostsFile=$SITE_SSH_KNOWN_HOSTS_PATH" -i "$SITE_SSH_KEY_PATH")
if [ -n "${SITE_SSH_PORT:-}" ]; then
  ssh_options+=(-P "$SITE_SSH_PORT")
fi
sftp_batch() {
  sftp "${ssh_options[@]}" -b - "$SITE_SSH_TARGET"
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ "${1:-}" = "--check-site" ]; then
  site=${SITE_URL:-https://scribant.app}
  name=site-check-$(date -u +%Y%m%dT%H%M%SZ).txt
  token="put here by the site check, $(date -u +%FT%TZ), $RANDOM$RANDOM"
  echo "$token" > "$work/$name"
  chmod 0644 "$work/$name"
  sftp_batch <<EOF2
put $work/$name $name.partial
rename $name.partial $name
EOF2
  echo "The account put $name in the site's folder."
  status=0
  served=$(curl --fail --silent --show-error --max-time 30 "$site/$name") || status=$?
  sftp_batch <<EOF2
rm $name
EOF2
  if [ "$status" -ne 0 ] || [ "$served" != "$token" ]; then
    echo "$site/$name did not serve the file that was put: the account's folder is not the one the site serves, or the site cannot read it." >&2
    exit 1
  fi
  echo "$site/$name served it, and it was removed. The site's account works."
  exit 0
fi

version=$1
server=$2
converter=$3
mkdir "$work/current" "$work/new"

# The feed as it is now; missing before the first release.
sftp_batch <<EOF2
-get releases.json $work/current/releases.json
-get releases.json.sig $work/current/releases.json.sig
EOF2
current=-
if [ -f "$work/current/releases.json" ]; then
  if ! ours "$work/current/releases.json"; then
    echo "The feed on the site is not signed by our key. Nothing was changed: look at it first." >&2
    exit 1
  fi
  current=$work/current/releases.json
fi

node scripts/release/feed.mjs add "$current" "$version" "$(date -u +%F)" "$server" "$converter" \
  "$work/new/releases.json"
sign "$work/new/releases.json"

# The feed and its signature cannot change in one step. The signature goes second, so a
# reader in between finds a feed whose signature is the old one's, refuses it, and reads
# again later; it never takes a feed that is not signed.
sftp_batch <<EOF2
put $work/new/releases.json releases.json.partial
put $work/new/releases.json.sig releases.json.sig.partial
rename releases.json.partial releases.json
rename releases.json.sig.partial releases.json.sig
EOF2
echo "Published Scribant $version to the releases feed."
