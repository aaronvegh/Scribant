#!/usr/bin/env bash
# Takes the website's pictures of the apps again (decision 0193), from the apps themselves in
# the simulator, so that no page shows an old screen. Run it before a release, and commit
# what changed in website/pictures.
#
#   website/pictures.sh DATA [iphone|ipad]     both devices, unless one is named
#
# DATA is the data folder of a `scribant` CLI enrolled in the pictures' org as its Owner: the
# small fixture org, made-up people in a team called Foundation Inc. To make it, on this Mac:
#
#   DEV_SERVER_DIR=.dev/pictures DEV_SERVER_CONTAINER=scribant-pictures-postgres \
#     DEV_SERVER_PG_PORT=55437 DEV_SERVER_LISTEN=127.0.0.1:8448 DEV_SERVER_ORG="Foundation Inc." \
#     scripts/dev-server.sh fixtures small        # leave it running
#   scribant enrol --data-dir DATA --name "Ada’s MacBook Pro" --ca .dev/pictures/ca.pem \
#     --fingerprint <its fingerprint> --code <the Owner's code> localhost:8448    # both are in
#                                                         # .dev/pictures/invitation.txt
#   scribant admin group add --data-dir DATA Support Ada     # so that Ada sees the tickets
#
# The pictures are taken by apps/ios/walk.sh from the steps in website/pictures, on an iPhone
# and on an iPad on its side. Each is taken twice, by day as NAME.png and by night as
# NAME-night.png, and kept at twice the size the pages draw them at, in fewer colours
# (pngquant). Only one program may use DATA at a time.
set -euo pipefail
cd "$(dirname "$0")/.."

only=${2:-}
if [ $# -lt 1 ] || [ $# -gt 2 ] || [ ! -d "$1" ] || [[ ! $only =~ ^(iphone|ipad)?$ ]]; then
  echo "usage: $0 DATA [iphone|ipad]   (DATA is an enrolled CLI's data folder for the pictures' org)" >&2
  exit 2
fi
data=$1
command -v pngquant >/dev/null || { echo "pngquant is needed, to keep the pictures small: brew install pngquant" >&2; exit 1; }
[ -d apps/ios/build ] || apps/ios/build.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The clock in the pictures: Home greets the person by the hour, and the two must agree.
case $(date +%H) in
  0[0-9] | 1[01]) clock=09:41 ;;
  1[2-6]) clock=13:41 ;;
  *) clock=19:41 ;;
esac

# The iPad's pictures that the home page draws across its whole width.
wide=" ipad-home ipad-chat-thread ipad-mail-ticket ipad-docs-file ipad-issues "

# One device's pictures by day or by night: its simulator, its steps, how wide its pictures
# are kept, and what their names end with.
take() {
  local simulator=$1 steps=$2 width=$3 appearance=$4 ending=$5 id shots
  [ -z "$only" ] || [ "$only" = "$steps" ] || return 0
  id=$(xcrun simctl list devices available | sed -n "s/^    $simulator (\([0-9A-F-]\{36\}\)).*/\1/p" | head -n 1)
  [ -n "$id" ] || { echo "the simulator $simulator could not be found" >&2; exit 1; }
  xcrun simctl boot "$id" 2>/dev/null || true
  xcrun simctl bootstatus "$id" -b >/dev/null
  xcrun simctl ui "$id" appearance "$appearance"
  xcrun simctl status_bar "$id" clear
  xcrun simctl status_bar "$id" override --time "$clock" --batteryState charged --batteryLevel 100 --cellularBars 4 --wifiBars 3
  shots="$work/$steps$ending"
  mkdir "$shots"
  apps/ios/walk.sh "$simulator" "website/pictures/$steps.steps" "$shots" "$data"
  # Every picture the steps ask for must have been taken: a step that found nothing to tap
  # leaves a picture of the wrong screen, which a person must look at, but a missing one is
  # caught here.
  local name kept
  for name in $(sed -n 's/^shot //p' "website/pictures/$steps.steps"); do
    [ -f "$shots/$name.png" ] || { echo "the walk took no picture named $name" >&2; exit 1; }
    kept=$width
    case "$wide" in *" $name "*) kept=2320 ;; esac
    sips --resampleWidth "$kept" "$shots/$name.png" --out "website/pictures/$name$ending.png" >/dev/null
    # Fewer colours, which the eye does not miss in a picture of an app: a third of the bytes.
    pngquant --quality 70-95 --speed 1 --strip --force --ext .png "website/pictures/$name$ending.png"
    echo "website/pictures/$name$ending.png"
  done
}

take "Scribant iPhone 17 Pro" iphone 660 light ""
take "Scribant iPhone 17 Pro" iphone 660 dark -night
take "Scribant iPad Pro 13-inch (M5)" ipad 1600 light ""
take "Scribant iPad Pro 13-inch (M5)" ipad 1600 dark -night
