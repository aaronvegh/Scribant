#!/usr/bin/env bash
# Measures the Mac app against the performance budgets of spec 9.4 (decision 0089).
#
#   scripts/measure-mac.sh [path/to/Scribant.app] [--data FOLDER]
#
# Run it on the Mac, in Terminal. It measures the app given, by default the one in
# /Applications, on its own data or, with --data, on the enrolled folder given (as
# `apps/mac/build.sh --open` uses one, such as a large org's). Every copy of Scribant must be quit
# first, as its memory is read across all Scribant's processes. Then it:
#
#   1. starts the app five times, timing each start to the first view you can use, from the
#      cache;
#   2. starts it once more for you to use as the script asks: switching conversations and
#      mailboxes, sending, searching and scrolling, each timed by the app;
#   3. leaves it alone for a minute and measures its memory, with the web pages it shows (mail
#      and documents), beside what it took just after starting, before it was used;
#   4. quits it, and prints each measure against its budget.
#
# The app takes these timings only because the script starts it with SCRIBANT_MEASURE=1; it
# writes them to its standard error, which the script keeps in
# ~/Library/Logs/Scribant/measure-<time>/. Nothing is sent anywhere.
set -euo pipefail

app=/Applications/Scribant.app
data=""
while [[ $# -gt 0 ]]; do
  case $1 in
    --data) data=$2; shift 2 ;;
    *) app=$1; shift ;;
  esac
done
app=$(cd "$app" 2>/dev/null && pwd || echo "$app")
binary="$app/Contents/MacOS/WorkspaceApp"
if [[ ! -x "$binary" ]]; then
  echo "No Scribant app at $app" >&2
  exit 1
fi
if [[ -n "$data" && ! -d "$data" ]]; then
  echo "No folder at $data" >&2
  exit 1
fi
version=$(defaults read "$app/Contents/Info.plist" CFBundleShortVersionString)
out="$HOME/Library/Logs/Scribant/measure-$(date +%Y%m%d-%H%M%S)"
mkdir -p "$out"
log="$out/app.log"
memory="$out/memory.txt"
started="$out/memory-started.txt"
: >"$log"
pid=""

running() { [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; }

# Writes the memory footprint of each of Scribant's processes to `$1`: the app, and those macOS
# starts for it, such as WebKit's for the pages it shows (mail and documents) and AutoFill; and
# their categories to `$1` with ".categories" added.
read_memory() {
  local into=$1 pids p
  pids=$(lsappinfo list 2>/dev/null | awk '/^ *[0-9]+\) "(Scribant|[^"]*\(Scribant\))/ { found = 1; next } found && /pid = / { print $3; found = 0 }')
  : >"$into"
  : >"$into.categories"
  for p in $pids; do
    footprint -f bytes --noCategories -p "$p" 2>/dev/null | grep -E '^[A-Za-z].*Footprint:' >>"$into" || true
    footprint -p "$p" >>"$into.categories" 2>/dev/null || true
  done
}

quit_app() {
  if running; then
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 100); do
      running || return 0
      sleep 0.1
    done
    echo "Scribant did not quit; quit it by hand, then press Return." >&2
    read -r
  fi
}

# Starts the app with timings on, its timings added to the log.
start_app() {
  if [[ -n "$data" ]]; then
    SCRIBANT_MEASURE=1 SCRIBANT_DATA_DIR="$data" "$binary" 2>>"$log" >/dev/null &
  else
    SCRIBANT_MEASURE=1 "$binary" 2>>"$log" >/dev/null &
  fi
  pid=$!
}

# Waits for the log to hold `count` cold starts.
wait_for_start() {
  local count=$1
  for _ in $(seq 1 600); do
    if [[ $(grep -c 'kind=cold-start' "$log" || true) -ge $count ]]; then
      return 0
    fi
    sleep 0.1
  done
  echo "Scribant did not show a usable view within a minute." >&2
  exit 1
}

# Memory is read across every Scribant process, and two copies must not share data: every other
# copy is quit first, your everyday one too.
if pgrep -x WorkspaceApp >/dev/null; then
  echo "Scribant is open. Quit every copy of it (⌘Q), then run this again." >&2
  exit 1
fi

echo "Measuring Scribant $version${data:+ on $data}. Results go to $out"

echo
echo "1. Starting Scribant five times. Don't touch it while it starts and quits."
for i in 1 2 3 4 5; do
  sleep 2
  start_app
  wait_for_start "$i"
  sleep 1
  quit_app
done

echo
echo "2. Starting Scribant for you to use. Don't touch it until this says to: its memory is"
echo "   read first, as it is before being used."
sleep 2
start_app
wait_for_start 6
sleep 10
read_memory "$started"
echo "   Now, in Scribant, please:"
echo "   - in Chat, choose 20 conversations one after another, a mix of channels and direct ones;"
echo "   - in Mail, choose 10 mailboxes or lists one after another;"
echo "   - send 5 messages in Chat, in a conversation where that's fine (a direct one to yourself);"
echo "   - search for 10 different things in the Search window (⌥⌘F), or in Chat's search field"
echo "     (Go To, ⌘K, matches names on the Mac and doesn't ask the server, so isn't timed);"
echo "   - scroll a long channel and a long mailbox from top to bottom, quickly and slowly."
echo "   The memory budget is for three org accounts: it is read with those this data holds."
echo "   Press Return here when you're done."
read -r

echo "3. Now leave Scribant alone for a minute: its memory is measured at rest."
sleep 60
read_memory "$memory"
quit_app

echo
echo "4. Results"
python3 "$(dirname "$0")/measure-results.py" "$log" --version "$version" --memory "$memory" --started "$started" --app "$app"
