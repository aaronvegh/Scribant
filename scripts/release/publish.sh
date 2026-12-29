#!/usr/bin/env bash
# Publishes a release to the updates host (decision 0050), over SFTP.
#
#   scripts/release/publish.sh <release dir>
#
# <release dir> holds the notarized Scribant-<version>.zip (what Sparkle installs) and
# Scribant-<version>.dmg (for a first install), and release.json, which describes them as
# scripts/release/appcast.mjs reads it. The account UPDATES_SSH_TARGET (user@host) logs in to
# the folder https://updates.anilineapplications.com/coldline/ serves; UPDATES_SSH_KEY_PATH is
# its private key, and UPDATES_SSH_KNOWN_HOSTS_PATH the host's key.
#
# The order keeps the appcast true at every moment: the files go up first, then the list and
# the signed appcast replace the old ones by rename, then the files no longer listed go.
# SPARKLE_KEY_PATH is the release key that signs the appcast; SPARKLE_BIN Sparkle's tools.
set -euo pipefail
cd "$(dirname "$0")/../.."

if [ $# -ne 1 ]; then
  echo "usage: $0 <release dir>" >&2
  exit 2
fi
dir=$1
base=https://updates.anilineapplications.com/coldline/
: "${UPDATES_SSH_TARGET:?user@host of the updates account}"
: "${UPDATES_SSH_KEY_PATH:?its private key}"
: "${UPDATES_SSH_KNOWN_HOSTS_PATH:?the host's key}"
: "${SPARKLE_KEY_PATH:?the release key}"
: "${SPARKLE_BIN:?Sparkle's bin folder}"

ssh_options=(-o BatchMode=yes -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes
  -o "UserKnownHostsFile=$UPDATES_SSH_KNOWN_HOSTS_PATH" -i "$UPDATES_SSH_KEY_PATH")
sftp_batch() {
  sftp "${ssh_options[@]}" -b - "$UPDATES_SSH_TARGET"
}

archive=$(plutil -extract archive.file raw "$dir/release.json")
dmg=$(plutil -extract dmg raw "$dir/release.json")
channel=$(plutil -extract channel raw "$dir/release.json")
case "$channel" in
  stable) latest=Scribant.dmg ;;
  beta) latest=Scribant-Beta.dmg ;;
  nightly) latest=Scribant-Nightly.dmg ;;
  *) echo "$channel is not a channel" >&2; exit 1 ;;
esac

# The list as it is now; missing before the first release.
out="$dir/publish"
mkdir -p "$out"
rm -f "$out/current.json"
sftp_batch <<EOF
-get releases.json $out/current.json
EOF
node scripts/release/appcast.mjs "$out/current.json" "$dir/release.json" "$base" "$out"
"$SPARKLE_BIN/sign_update" --ed-key-file "$SPARKLE_KEY_PATH" "$out/appcast.xml"
"$SPARKLE_BIN/sign_update" --verify --ed-key-file "$SPARKLE_KEY_PATH" "$out/appcast.xml"

{
  echo "put $dir/$archive $archive"
  echo "put $dir/$dmg $dmg"
  echo "put $dir/$dmg $latest.partial"
  echo "rename $latest.partial $latest"
  echo "put $out/releases.json releases.json.partial"
  echo "rename releases.json.partial releases.json"
  echo "put $out/appcast.xml appcast.xml.partial"
  echo "rename appcast.xml.partial appcast.xml"
  while IFS= read -r gone; do
    [ -n "$gone" ] && echo "-rm $gone"
  done < "$out/removed.txt"
} | sftp_batch

echo "Published $archive to $base ($channel)"
