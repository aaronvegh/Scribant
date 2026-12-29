#!/usr/bin/env bash
# The native Mac app updates itself (spec 9.5, decisions 0050, 0180): builds the app twice as
# it is published, an older build and a newer one, serves the newer from a signed appcast on
# this Mac, opens the older in the background, waits for it to say the newer is ready, quits
# it, and checks that Sparkle installed the newer in its place.
#
# The two builds are the published app in everything but what cannot be had here. They are
# sandboxed, with Sparkle's installer reached as the published app reaches it. They are signed
# by nobody, so without the hardened runtime, and have no keychain group. They have an
# identifier of their own and a release key made for the run, so nothing of the published
# app's is touched: not its accounts, its settings, nor its feed.
#
#   apps/mac/update-test.sh
#
# It opens an app for a few seconds, behind whatever is in front, and asks it to quit: macOS
# may ask once whether the terminal may control it. Everything is kept in apps/mac/.update-test/.
set -euo pipefail
cd "$(dirname "$0")"

root=$(cd ../.. && pwd)
work="$PWD/.update-test"
identifier=dev.scribant.update-test
older=(0.0.1 100)
newer=(0.0.2 101)

if pgrep -f "$work/run/" >/dev/null; then
  echo "an earlier run's app is still open: quit it first" >&2
  exit 1
fi
rm -rf "$work"
mkdir -p "$work/feed" "$work/run" "$work/next"

# Each run starts as a first install does. Sparkle keeps when it last checked, and checks again
# only hours later, so an earlier run's settings and downloads are cleared: the test identifier's
# alone, in its sandbox container.
container="$HOME/Library/Containers/$identifier/Data/Library"
defaults delete "$container/Preferences/$identifier" >/dev/null 2>&1 || true
rm -rf "$container/Caches/$identifier"

sparkle="$root/$(cd "$root" && scripts/sparkle.sh)"
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
base="http://127.0.0.1:$port/"

# A release key for this run alone, as Sparkle's tools keep one: the seed, in base64.
node -e '
  const { generateKeyPairSync } = require("node:crypto");
  const { writeFileSync } = require("node:fs");
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const raw = (key, type) => key.export({ format: "der", type }).subarray(-32).toString("base64");
  writeFileSync(process.argv[1] + "/release.key", raw(privateKey, "pkcs8") + "\n", { mode: 0o600 });
  writeFileSync(process.argv[1] + "/release.pub", raw(publicKey, "spki"));
' "$work"

# Sparkle's settings as the published app has them, but for the feed and the key, and with
# leave to reach this Mac over plain HTTP.
cp Release/Updates.plist "$work/Updates.plist"
/usr/libexec/PlistBuddy \
  -c "Set :SUFeedURL ${base}appcast.xml" \
  -c "Set :SUPublicEDKey $(cat "$work/release.pub")" \
  -c "Add :NSAppTransportSecurity dict" \
  -c "Add :NSAppTransportSecurity:NSAllowsLocalNetworking bool true" \
  "$work/Updates.plist"

# The published app's sandbox, without the keychain group, which only the team's profile gives.
cat > "$work/Entitlements.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>com.apple.security.app-sandbox</key>
	<true/>
	<key>com.apple.security.network.client</key>
	<true/>
	<key>com.apple.security.files.user-selected.read-write</key>
	<true/>
	<key>com.apple.security.temporary-exception.mach-lookup.global-name</key>
	<array>
		<string>$identifier-spks</string>
		<string>$identifier-spki</string>
	</array>
</dict>
</plist>
PLIST

# make VERSION BUILD FOLDER: the app as it is published, under the test's identifier.
make() {
  local built app framework
  built=$(UPDATES_PLIST="$work/Updates.plist" ./build.sh --release "$1" "$2" 2>"$work/build-$2.log") || {
    tail -20 "$work/build-$2.log" >&2
    exit 1
  }
  app="$3/$(basename "$built")"
  ditto "$built" "$app"
  /usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $identifier" -c "Delete :CFBundleURLTypes" "$app/Contents/Info.plist"
  framework="$app/Contents/Frameworks/Sparkle.framework"
  {
    codesign --force --sign - "$framework/Versions/B/XPCServices/Installer.xpc"
    codesign --force --sign - --preserve-metadata=entitlements "$framework/Versions/B/XPCServices/Downloader.xpc"
    codesign --force --sign - "$framework/Versions/B/Autoupdate"
    codesign --force --sign - "$framework/Versions/B/Updater.app"
    codesign --force --sign - "$framework"
    codesign --force --sign - --entitlements "$work/Entitlements.plist" "$app"
    codesign --verify --deep --strict "$app"
  } 2>>"$work/build-$2.log"
  echo "$app"
}

echo "Building the app twice: ${older[0]} and ${newer[0]}"
app=$(make "${older[0]}" "${older[1]}" "$work/run")
next=$(make "${newer[0]}" "${newer[1]}" "$work/next")

# The newer build's archive and the appcast, signed as the release workflow signs them.
zip="Scribant-${newer[0]}.zip"
ditto -c -k --sequesterRsrc --keepParent "$next" "$work/feed/$zip"
signature=$("$sparkle/bin/sign_update" --ed-key-file "$work/release.key" -p "$work/feed/$zip")
(cd "$root" && node scripts/release/verify-signature.mjs "$work/feed/$zip" "$signature" "$work/Updates.plist") >/dev/null
VERSION="${newer[0]}" BUILD="${newer[1]}" SIGNATURE="$signature" LENGTH=$(stat -f %z "$work/feed/$zip") node -e '
  const e = process.env;
  console.log(JSON.stringify({
    channel: "stable", version: e.VERSION, build: e.BUILD, date: new Date().toISOString(),
    minimumSystemVersion: "26.0",
    archive: { file: `Scribant-${e.VERSION}.zip`, length: Number(e.LENGTH), signature: e.SIGNATURE },
    dmg: `Scribant-${e.VERSION}.dmg`,
  }));
' > "$work/release.json"
mkdir "$work/appcast"
# The appcast is written for an HTTPS address, as every published one has; here it is this Mac's.
(cd "$root" && node scripts/release/appcast.mjs "$work/appcast/none.json" "$work/release.json" https://updates.invalid/ "$work/appcast") >/dev/null
sed "s#https://updates.invalid/#$base#g" "$work/appcast/appcast.xml" > "$work/feed/appcast.xml"
"$sparkle/bin/sign_update" --ed-key-file "$work/release.key" "$work/feed/appcast.xml" >/dev/null
"$sparkle/bin/sign_update" --verify --ed-key-file "$work/release.key" "$work/feed/appcast.xml"

server=""
finish() {
  if [ -n "$server" ]; then
    { kill "$server" && wait "$server"; } 2>/dev/null || true
  fi
  osascript -e "tell application id \"$identifier\" to quit" >/dev/null 2>&1 || true
}
trap finish EXIT
(cd "$work/feed" && exec python3 -m http.server "$port" --bind 127.0.0.1) >"$work/feed.log" 2>&1 &
server=$!
for _ in $(seq 50); do
  curl --silent --fail --output /dev/null "${base}appcast.xml" && break
  sleep 0.2
done

installed() {
  /usr/libexec/PlistBuddy -c "Print :CFBundleVersion" "$app/Contents/Info.plist" 2>/dev/null || true
}

# launch LOG: opens the app in the background, with what it logs also written to LOG. The
# system's log is not read: only an administrator may read it, and a runner's user need not be one.
launch() {
  : >"$1"
  open -g -n --env OS_ACTIVITY_DT_MODE=YES --stderr "$1" "$app"
}

# said LOG WORDS SECONDS: whether the app logged WORDS within SECONDS.
said() {
  for _ in $(seq "$3"); do
    sleep 1
    grep -qF "$2" "$1" && return 0
  done
  return 1
}

echo "Opening ${older[0]}, which should find ${newer[0]}"
launch "$work/older.log"
# The app says each step of its updater in the log (UpdatesModel).
said "$work/older.log" "the updater is ready: ${newer[0]}" 60 || {
  echo "the app did not say ${newer[0]} was ready. What it and the feed logged:" >&2
  cat "$work/older.log" "$work/feed.log" >&2
  exit 1
}

echo "Quitting it, which installs ${newer[0]}"
osascript -e "tell application id \"$identifier\" to quit"
for _ in $(seq 60); do
  [ "$(installed)" = "${newer[1]}" ] && break
  sleep 1
done
if [ "$(installed)" != "${newer[1]}" ]; then
  echo "build $(installed) is still installed, not ${newer[1]}" >&2
  exit 1
fi
codesign --verify --deep --strict "$app"

echo "Opening ${newer[0]}, which should start its updater in turn"
launch "$work/newer.log"
started=""
said "$work/newer.log" "the updater started" 30 && started=yes
osascript -e "tell application id \"$identifier\" to quit"
[ -n "$started" ] || {
  echo "${newer[0]} did not start its updater. What it logged:" >&2
  cat "$work/newer.log" >&2
  exit 1
}
echo "The app updated itself from ${older[0]} to ${newer[0]}, and the newer one runs."
