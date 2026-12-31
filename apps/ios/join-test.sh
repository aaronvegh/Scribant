#!/usr/bin/env bash
# The app for the iPhone and iPad joins a real server (spec 5.2, 5.3): starts a server of its
# own beside any dev server (scripts/dev-server.sh, in .ios-join-test/), enrols this script as
# the org's Owner through the CLI, invites Sam, trusts the server's certificate authority in a
# simulator of the test's own, and runs the UI test that joins as Sam, by typing the address and
# the code, and opens the app again. Needs Docker, for the server's PostgreSQL.
#
# Mail (spec 8.3): when the test asks, the Owner sends Sam mail; the test reads and answers it,
# and writes new mail to the Owner, and the script finds both in the Owner's Inbox.
#
# Issues (spec 8.11): when the test asks, the Owner makes a list in the org's space and files an
# issue for Sam; the test comments on it, marks it fixed, and files one of its own, and the
# script reads both from the server.
#
# Docs (spec 8.4): the test makes a document in the org's space, writes in it and comments on
# a word; the script finds the comment, with the word it is about, on the server.
# It makes three folders there and drags one onto another, opens that folder over the space
# and goes back; the script finds the one folder in the other on the server.
#
# Admin (spec 10.1): the test finds no way into Admin while Sam holds no org role; when it asks,
# the Owner makes Sam an Admin; the test opens Admin, and in Policies has new devices wait for
# approval, and in People chooses which of two addresses Sam's mail goes out from; the script
# finds both on the server.
#
# Home, Search and Settings (spec 8.6): the test finds the document on Home and opens it, finds
# the issue in a search and opens it over the results, and chooses to be notified of everything
# in Settings; the script finds Sam's level on the server.
#
# Push (spec 5.10, decision 0144): the test checks that the app gave the server its token. With
# the app in the background, the Owner writes to Sam, and the script sends the alert the
# Notification Service Extension shows for it, for Sam's real notification, since the simulator
# never runs the extension (decision 0006); a tap on it must open the conversation. The
# extension itself is checked by hand on a phone, on each release.
#
#   apps/ios/join-test.sh [SIMULATOR]   on the simulator named, "Scribant iPhone 17 Pro" by default:
#                                       made, of the kind its name ends with, if there is none
#
# IOS_PICTURES=DIR keeps a picture of each step there.
set -euo pipefail
cd "$(dirname "$0")/../.."

WORK=.ios-join-test
SIMULATOR=${1:-Scribant iPhone 17 Pro}
mkdir -p "$WORK"

server() {
  DEV_SERVER_DIR=$WORK DEV_SERVER_CONTAINER=scribant-ios-join-test-postgres DEV_SERVER_PG_PORT=55438 \
    DEV_SERVER_LISTEN=127.0.0.1:8447 DEV_SERVER_ORG=Acme scripts/dev-server.sh "$@"
}

running=
finish() {
  [ -n "$running" ] && kill "$running" 2>/dev/null || true
  # dev-server.sh runs the server through `cargo run`, whose server outlives it.
  pkill -f -- "--config $WORK/server.toml" 2>/dev/null || true
  server down >/dev/null 2>&1 || true
}
trap finish EXIT

echo "Starting the server"
if nc -z 127.0.0.1 8447 >/dev/null 2>&1; then
  echo "something already answers on port 8447: a server left from another run?" >&2
  exit 1
fi
server down >/dev/null
server >"$WORK/server.log" 2>&1 &
running=$!
# Stopped at the end without the shell saying so.
disown "$running"
for _ in $(seq 600); do
  nc -z 127.0.0.1 8447 >/dev/null 2>&1 && break
  if ! kill -0 "$running" 2>/dev/null; then
    cat "$WORK/server.log" >&2
    echo "the server stopped" >&2
    exit 1
  fi
  sleep 1
done
nc -z 127.0.0.1 8447 >/dev/null 2>&1 || { echo "the server did not start" >&2; exit 1; }
fingerprint=$(sed -n 's/^signing key fingerprint: //p' "$WORK/invitation.txt")
owner_code=$(sed -n 's/^enrolment code: //p' "$WORK/invitation.txt")
[ -n "$fingerprint" ] && [ -n "$owner_code" ] || { echo "the invitation could not be read" >&2; exit 1; }

# The CLI as the Owner's device, kept here. (Named by a flag: the server reads every SCRIBANT_
# variable as a setting, and refuses one it does not know.)
cli() { cargo run -q -p scribant-cli -- "$@" --data-dir "$PWD/$WORK/cli"; }
echo "Enrolling the Owner's CLI, and inviting Sam"
rm -rf "$WORK/cli"
cli enrol localhost:8447 --code "$owner_code" --name "iOS test runner" --fingerprint "$fingerprint" --ca "$WORK/ca.pem" >/dev/null
code=$(cli admin invite "Sam Ortiz" | sed -n 's/^enrolment code: //p')
[ -n "$code" ] || { echo "Sam's code could not be read" >&2; exit 1; }

# Calls one of the MCP server's tools as the Owner, through the CLI: the tool's name, then its
# arguments as JSON.
call() {
  {
    printf '%s\n' \
      '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"ios-join-test","version":"0"}}}' \
      '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
      "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$2}}"
    sleep 20
  } | cli mcp >"$WORK/call.log" 2>"$WORK/call.err" || true
  grep -q '"id":2' "$WORK/call.log" && ! grep -q '"isError":true' "$WORK/call.log"
}

# Asks the server's database, as PostgreSQL's superuser, which sees past each org's row security.
sql() {
  docker exec scribant-ios-join-test-postgres psql -U postgres -d scribant -tA -F ' ' -c "$1"
}

# A simulator of the test's own, of the device its name ends with, named by its id from here:
# a name alone can be two devices.
if ! xcrun simctl list devices available | grep -qF "    $SIMULATOR ("; then
  echo "Making the simulator $SIMULATOR"
  xcrun simctl create "$SIMULATOR" "${SIMULATOR#Scribant }" >/dev/null
fi
device=$(xcrun simctl list devices available | sed -n "s/^    $SIMULATOR (\([0-9A-F-]\{36\}\)).*/\1/p" | head -n 1)
[ -n "$device" ] || { echo "the simulator $SIMULATOR could not be found" >&2; exit 1; }

echo "Building the app"
apps/ios/build.sh >"$WORK/build.log" 2>&1 || { tail -n 40 "$WORK/build.log" >&2; exit 1; }

echo "Preparing $SIMULATOR"
xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" -b >/dev/null
# A device that has never held the app: no app, no keys. The server's certificate authority is
# one the device trusts, as an org's own is once its profile is installed.
xcrun simctl uninstall "$device" com.innoveghtive.Coldline 2>/dev/null || true
xcrun simctl keychain "$device" reset
xcrun simctl keychain "$device" add-root-cert "$WORK/ca.pem"

# What the Notification Service Extension would show for Sam's newest notification, pushed to
# the simulator: the push's own fields, the device and the notification, and what the extension
# adds, which the app reads when it is tapped. Its words say it was pushed, so that the test taps
# it and not an alert the app may have shown itself.
push() {
  local token device environment notification object account container
  token=$(sql "SELECT device_id, environment FROM push_tokens")
  read -r device environment <<<"$token"
  [ -n "$device" ] || { echo "the app gave the server no push token" >&2; return 1; }
  [ "$environment" = development ] || { echo "the simulator's token is for $environment, not development" >&2; return 1; }
  echo "The app gave the server its push token; the Owner writes to Sam"
  call direct_message '{"people":["Sam Ortiz"],"text":"A word in private"}' ||
    { echo "the message could not be sent" >&2; cat "$WORK/call.log" "$WORK/call.err" >&2; return 1; }
  for _ in $(seq 30); do
    read -r notification object <<<"$(sql "SELECT a.id, a.object_id FROM annotations a JOIN devices d ON d.user_id = a.holder WHERE d.id = '$device' AND a.kind = 'coldline.notification' ORDER BY a.set_at DESC LIMIT 1")"
    [ -n "$notification" ] && break
    sleep 1
  done
  [ -n "$notification" ] || { echo "Sam was not notified of the message" >&2; return 1; }
  # The account's id on the device, which only the device knows: its folder's name.
  container=$(xcrun simctl get_app_container "$device_sim" com.innoveghtive.Coldline data)
  account=$(ls "$container/Library/Application Support/com.innoveghtive.Coldline/accounts" | head -n 1)
  cat >"$WORK/push.json" <<JSON
{"aps": {"alert": {"title": "Ada", "subtitle": "Acme", "body": "Pushed: A word in private"}, "mutable-content": 1, "sound": "default"},
 "a": "$device", "n": "$notification",
 "scribant": {"account": "$account", "notification": "$notification", "object": "$object"}}
JSON
  xcrun simctl push "$device_sim" com.innoveghtive.Coldline "$WORK/push.json" >/dev/null
  echo "Pushed Sam's notification"
}

echo "Running the test"
device_sim=$device
# Emptied first: the loop below reads it before xcodebuild has written to it.
: >"$WORK/test.log"
# The test reads these from its environment: xcodebuild passes on what begins TEST_RUNNER_.
TEST_RUNNER_SCRIBANT_ADDRESS=localhost:8447 TEST_RUNNER_SCRIBANT_CODE="$code" TEST_RUNNER_SCRIBANT_ORG=Acme \
  TEST_RUNNER_SCRIBANT_PICTURES="${IOS_PICTURES:+$(mkdir -p "$IOS_PICTURES" && cd "$IOS_PICTURES" && pwd)}" \
  xcodebuild test -project apps/ios/Workspace.xcodeproj -scheme App -only-testing:UITests/JoinAndReturn \
  -destination "platform=iOS Simulator,id=$device" -derivedDataPath apps/ios/build \
  -resultBundlePath "$WORK/result-$(date +%s)" ARCHS=arm64 CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY=- \
  >"$WORK/test.log" 2>&1 &
testing=$!
# Two addresses for Sam, on domains taken as verified: no DNS here holds their records.
sending_addresses() {
  local name
  for name in old new; do
    cli admin domain add "$name.example" >/dev/null || return 1
    cli admin address add "sam@$name.example" --user "Sam Ortiz" >/dev/null || return 1
  done
  sql "UPDATE mail_domains SET checked_at = now(), verified_at = now(), last_check = '{}'" >/dev/null
}
pushed=no
mailed=no
issued=no
adminned=no
while kill -0 "$testing" 2>/dev/null; do
  if [ "$adminned" = no ] && grep -qx "SCRIBANT-TEST: admin me" "$WORK/test.log"; then
    adminned=yes
    echo "Ada makes Sam an Admin"
    { sending_addresses && cli admin role add "Sam Ortiz" admin >/dev/null; } ||
      { echo "Sam could not be made an Admin" >&2; adminned=failed; }
  fi
  if [ "$mailed" = no ] && grep -qx "SCRIBANT-TEST: mail me" "$WORK/test.log"; then
    mailed=yes
    echo "Ada sends Sam mail"
    call send_mail '{"to":["Sam Ortiz"],"subject":"Quarterly numbers","text":"The numbers for the quarter are in. Could you read them before Friday?"}' ||
      { echo "the mail could not be sent" >&2; cat "$WORK/call.log" "$WORK/call.err" >&2; mailed=failed; }
  fi
  if [ "$issued" = no ] && grep -qx "SCRIBANT-TEST: issue me" "$WORK/test.log"; then
    issued=yes
    echo "Ada makes an issue list and files an issue for Sam"
    { call create_issue_list '{"space":"Acme","name":"Bugs","key":"bug"}' &&
      call file_issue '{"list":"BUG","title":"Invoices round wrongly","description":"The total is a cent off.","severity":"high","assignee":"Sam Ortiz"}'; } ||
      { echo "the issue could not be filed" >&2; cat "$WORK/call.log" "$WORK/call.err" >&2; issued=failed; }
  fi
  if [ "$pushed" = no ] && grep -qx "SCRIBANT-TEST: push me" "$WORK/test.log"; then
    pushed=yes
    push || pushed=failed
  fi
  sleep 1
done
wait "$testing" || { grep -E "error|failed|XCTAssert" "$WORK/test.log" | tail -n 40 >&2; exit 1; }
[ "$mailed" = yes ] || { echo "the mail step did not run" >&2; exit 1; }
[ "$issued" = yes ] || { echo "the issues step did not run" >&2; exit 1; }
[ "$pushed" = yes ] || { echo "the push step did not run" >&2; exit 1; }
# Sam's reply and new mail are in Ada's Inbox.
call list_mail '{}' || { echo "Ada's Inbox could not be read" >&2; cat "$WORK/call.log" "$WORK/call.err" >&2; exit 1; }
for subject in "Quarterly numbers" "From the iPhone test"; do
  grep -qF "$subject" "$WORK/call.log" || { echo "Ada's Inbox has no \"$subject\" from Sam" >&2; cat "$WORK/call.log" >&2; exit 1; }
done
# Sam's comment and fix are on the issue, and the issue Sam filed is on the server.
call read_issue '{"issue":"BUG-1"}' || { echo "BUG-1 could not be read" >&2; cat "$WORK/call.log" "$WORK/call.err" >&2; exit 1; }
for said in "Status: fixed" "Fixed it on the iPhone."; do
  grep -qF "$said" "$WORK/call.log" || { echo "BUG-1 does not say \"$said\"" >&2; cat "$WORK/call.log" >&2; exit 1; }
done
call read_issue '{"issue":"BUG-2"}' && grep -qF "Filed from the iPhone" "$WORK/call.log" ||
  { echo "the issue Sam filed is not on the server" >&2; cat "$WORK/call.log" "$WORK/call.err" >&2; exit 1; }
# Sam's comment is on the document, about one of the words Sam typed in it: its thread keeps
# the words.
grep -qx "SCRIBANT-TEST: docs done" "$WORK/test.log" || { echo "the docs step did not run" >&2; exit 1; }
on_docs="FROM annotations a JOIN objects o ON o.id = a.object_id WHERE o.type_name = 'coldline.docs.document'"
commented=$(sql "SELECT count(*) $on_docs AND a.value::text LIKE '%Checked on the iPhone.%'")
quoted=$(sql "SELECT count(*) $on_docs AND a.value::text ~ '\"quote\": \"(Quarterly|forecast|written|here)'")
[ "$commented" -ge 1 ] && [ "$quoted" -ge 1 ] || {
  echo "Sam's comment, on a word of the document, is not on the server" >&2
  sql "SELECT a.kind, a.value $on_docs" >&2
  exit 1
}
# The folder Sam dragged onto the other is in it.
grep -qx "SCRIBANT-TEST: folders done" "$WORK/test.log" || { echo "the folders step did not run" >&2; exit 1; }
moved=$(sql "SELECT count(*) FROM objects c JOIN objects p ON p.id = c.parent_id WHERE c.body->>'name' = 'Untitled folder 3' AND p.body->>'name' = 'Untitled folder'")
[ "$moved" -ge 1 ] || {
  echo "the folder Sam dragged onto another is not in it on the server" >&2
  sql "SELECT c.body->>'name', p.body->>'name' FROM objects c JOIN objects p ON p.id = c.parent_id WHERE c.body->>'name' LIKE 'Untitled%'" >&2
  exit 1
}
# Sam chose in Settings to be notified of everything: the level is kept on the server.
grep -qx "SCRIBANT-TEST: settings done" "$WORK/test.log" || { echo "the settings step did not run" >&2; exit 1; }
level=$(sql "SELECT count(*) FROM annotations WHERE kind = 'coldline.notification_level' AND value::text LIKE '%everything%'")
[ "$level" -ge 1 ] || {
  echo "Sam's notification level is not on the server" >&2
  sql "SELECT kind, value FROM annotations WHERE kind = 'coldline.notification_level'" >&2
  exit 1
}
# Sam, made an Admin, had new devices wait for approval in Admin's Policies: the org says so.
grep -qx "SCRIBANT-TEST: admin done" "$WORK/test.log" || { echo "the admin step did not run" >&2; exit 1; }
approval=$(sql "SELECT device_approval FROM orgs")
[ "$approval" = t ] || {
  echo "the policy Sam set in Admin is not on the server" >&2
  sql "SELECT policy, changed_at FROM policy_changes" >&2
  exit 1
}
# Sam chose the address to send from, in Admin's People.
from=$(sql "SELECT d.name FROM mail_addresses a JOIN mail_domains d ON d.id = a.domain_id WHERE a.sends")
[ "$from" = new.example ] || { echo "the address Sam chose to send from is not on the server: \"$from\"" >&2; exit 1; }
# The app keeps Sam's unread count for the extension's badge, under the device (decision 0144).
group=$(xcrun simctl get_app_container "$device_sim" com.innoveghtive.Coldline group.com.innoveghtive.coldline)
read -r device_id _ <<<"$(sql "SELECT device_id, environment FROM push_tokens")"
plutil -p "$group/Library/Preferences/group.com.innoveghtive.coldline.plist" | grep -qF "\"unread.$device_id\" => " ||
  { echo "the app kept no unread count for the extension" >&2; exit 1; }
grep -E "Test Suite .* (passed|failed)|Executed" "$WORK/test.log" | tail -n 3
