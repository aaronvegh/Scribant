#!/usr/bin/env bash
# Builds the public website as it is published and puts it in the folder scribant.app
# serves, beside the releases feed (decisions 0193, 0194). A release's last job runs it.
#
#   scripts/release/publish-site.sh            build the site, and put it in the folder
#   scripts/release/publish-site.sh --dry-run  build it, say what would be put, and put nothing
#
# Nothing is published while website/site.json says `"published": false`: the site is built,
# so that a release proves it can be, and left where it is. Aaron sets it to true when the
# site may be read by everyone.
#
# The account SITE_SSH_TARGET (user@host) logs in over SFTP to the folder the site serves;
# SITE_SSH_KEY_PATH is its private key, and SITE_SSH_KNOWN_HOSTS_PATH the host's key, as
# publish-feed.sh has them. SITE_SSH_PORT is the host's SSH port, when it is not 22.
#
# What is put is every file of website/dist, and `site-files.txt`, the list of them. A file
# of the list before that the new site no longer has is removed. Nothing else in the folder
# is touched: the releases feed and its signature are never in a list, and a site that had
# a file of their names would not be put.
set -euo pipefail
cd "$(dirname "$0")/../.."

dry=false
if [ "${1:-}" = "--dry-run" ] && [ $# -eq 1 ]; then
  dry=true
elif [ $# -ne 0 ]; then
  echo "usage: $0 [--dry-run]" >&2
  exit 2
fi

node website/build.mjs --publish
dist=website/dist

# Every file of the site, the pages last: a page is put after what it loads.
list=$(mktemp)
work=$(mktemp -d)
trap 'rm -rf "$list" "$work"' EXIT
(cd "$dist" && find . -type f ! -name '*.html' | sed 's|^\./||' | LC_ALL=C sort) > "$list"
(cd "$dist" && find . -type f -name '*.html' | sed 's|^\./||' | LC_ALL=C sort) >> "$list"

# A name the batch file could not carry, or one that is not the site's to write.
if grep -q -E "[^A-Za-z0-9._/~-]" "$list"; then
  echo "The site has a file whose name the publishing step cannot carry:" >&2
  grep -E "[^A-Za-z0-9._/~-]" "$list" >&2
  exit 1
fi
if grep -q -E '^(releases\.json(\.sig)?|site-files\.txt)(\.partial)?$' "$list"; then
  echo "The site has a file named as the releases feed or the list of files is: it is not put." >&2
  exit 1
fi

published=$(node -e 'console.log(JSON.parse(require("fs").readFileSync("website/site.json", "utf8")).published === true)')
count=$(wc -l < "$list" | tr -d ' ')
if [ "$published" != true ]; then
  echo "The site was built ($count files), and nothing was put: website/site.json says it is not published yet."
  exit 0
fi
if $dry; then
  echo "The site was built ($count files). A release would put them in the site's folder."
  exit 0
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

# The list of what was put before; missing before the first time.
sftp_batch <<EOF2
-get site-files.txt $work/before.txt
EOF2
touch "$work/before.txt"

batch=$work/batch
: > "$batch"
# Each folder, a parent before what is in it. What is put is made readable by everyone, or the
# web server could not serve it: the release's job runs with a umask that keeps its key, and so
# all it builds, to its owner (0.5.2 was put unreadable).
(cd "$dist" && find . -mindepth 1 -type d | sed 's|^\./||' | LC_ALL=C sort) | while read -r dir; do
  echo "-mkdir $dir" >> "$batch"
  echo "chmod 755 $dir" >> "$batch"
done
while read -r file; do
  echo "put $dist/$file $file" >> "$batch"
  echo "chmod 644 $file" >> "$batch"
done < "$list"
# What the site had and has no longer. Only names a list of ours could hold are removed.
LC_ALL=C sort "$list" > "$work/now.txt"
grep -E "^[A-Za-z0-9._/~-]+$" "$work/before.txt" | grep -v -E '(^|/)\.\.?(/|$)|^/|^(releases\.json(\.sig)?|site-files\.txt)$' \
  | LC_ALL=C sort -u | LC_ALL=C comm -23 - "$work/now.txt" > "$work/gone.txt" || true
while read -r file; do
  echo "-rm $file" >> "$batch"
done < "$work/gone.txt"
cp "$list" "$work/site-files.txt"
{
  echo "put $work/site-files.txt site-files.txt.partial"
  echo "rename site-files.txt.partial site-files.txt"
} >> "$batch"

sftp_batch < "$batch" > /dev/null
gone=$(wc -l < "$work/gone.txt" | tr -d ' ')
echo "Published the site: $count files put, $gone removed."

# Put is not served: the home page and the last file put are read back as anyone reads them.
site=${SITE_URL:-https://scribant.app}
last=$(tail -n 1 "$list")
for page in "index.html=$site/" "$last=$site/$last"; do
  file=${page%%=*}
  served=false
  for _ in 1 2 3 4 5; do
    if curl -fsSL --max-time 20 "${page#*=}" -o "$work/served" && cmp -s "$work/served" "$dist/$file"; then
      served=true
      break
    fi
    sleep 3
  done
  if ! $served; then
    echo "${page#*=} did not serve the $file that was put: the web server cannot read it, or serves another folder." >&2
    exit 1
  fi
done
echo "$site serves it."
