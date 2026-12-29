#!/usr/bin/env bash
# The native Mac app joins a real server (spec 5.2, 5.3): starts a server of its own beside
# any dev server (scripts/dev-server.sh, in .join-test/), then runs the app's test that joins
# it with the real core, sees its Chat, sends and files mail, writes in a document through its
# page, joins a second org from a second server (spec 9.4), and leaves both. Needs Docker, for
# the servers' PostgreSQL, and the workspace's packages (`pnpm install`), for the page.
#
#   apps/mac/join-test.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

WORK=.join-test
SECOND=$WORK/second
mkdir -p "$WORK" "$SECOND"

# Each server's folder, container, ports and org, as scripts/dev-server.sh takes them.
first() {
  DEV_SERVER_DIR=$WORK DEV_SERVER_CONTAINER=scribant-join-test-postgres DEV_SERVER_PG_PORT=55434 \
    DEV_SERVER_LISTEN=127.0.0.1:8445 DEV_SERVER_ORG=Acme scripts/dev-server.sh "$@"
}
second() {
  DEV_SERVER_DIR=$SECOND DEV_SERVER_CONTAINER=scribant-join-test-postgres-2 DEV_SERVER_PG_PORT=55437 \
    DEV_SERVER_LISTEN=127.0.0.1:8446 DEV_SERVER_ORG="Harbour Studio" scripts/dev-server.sh "$@"
}

servers=()
finish() {
  for server in ${servers[@]+"${servers[@]}"}; do kill "$server" 2>/dev/null || true; done
  # dev-server.sh runs the server through `cargo run`, whose server outlives it.
  pkill -f -- "--config $WORK/server.toml" 2>/dev/null || true
  pkill -f -- "--config $SECOND/server.toml" 2>/dev/null || true
  first down >/dev/null 2>&1 || true
  second down >/dev/null 2>&1 || true
}
trap finish EXIT

# Starts a server, and waits until it answers on its port.
start() {
  local which=$1 dir=$2 port=$3 container=$4
  echo "Starting the $which server"
  if nc -z 127.0.0.1 "$port" 2>/dev/null; then
    echo "something already answers on port $port: a server left from another run?" >&2
    exit 1
  fi
  "$which" down >/dev/null
  "$which" >"$dir/server.log" 2>&1 &
  local server=$!
  servers+=("$server")
  for _ in $(seq 600); do
    nc -z 127.0.0.1 "$port" 2>/dev/null && return 0
    if ! kill -0 "$server" 2>/dev/null; then
      cat "$dir/server.log" >&2
      echo "the $which server stopped; PostgreSQL's log follows" >&2
      docker logs --tail 40 "$container" >&2 2>&1 || true
      exit 1
    fi
    sleep 1
  done
  echo "the $which server did not start" >&2
  exit 1
}
start first "$WORK" 8445 scribant-join-test-postgres
start second "$SECOND" 8446 scribant-join-test-postgres-2

read_invitation() {
  local fingerprint code
  fingerprint=$(sed -n 's/^signing key fingerprint: //p' "$1/invitation.txt")
  code=$(sed -n 's/^enrolment code: //p' "$1/invitation.txt")
  [ -n "$fingerprint" ] && [ -n "$code" ] || { echo "the invitation in $1 could not be read" >&2; exit 1; }
  echo "$fingerprint|$code"
}
IFS='|' read -r JOIN_TEST_FINGERPRINT JOIN_TEST_CODE <<<"$(read_invitation "$WORK")"
IFS='|' read -r JOIN_TEST_SECOND_FINGERPRINT JOIN_TEST_SECOND_CODE <<<"$(read_invitation "$SECOND")"
export JOIN_TEST_ADDRESS=localhost:8445 JOIN_TEST_FINGERPRINT JOIN_TEST_CODE JOIN_TEST_CA="$PWD/$WORK/ca.pem"
export JOIN_TEST_SECOND_ADDRESS=localhost:8446 JOIN_TEST_SECOND_FINGERPRINT JOIN_TEST_SECOND_CODE \
  JOIN_TEST_SECOND_CA="$PWD/$SECOND/ca.pem"

# A document's page, which the test loads in a web view as a document's window does.
echo "Building a document's page"
pnpm --filter @scribant/client build:document >/dev/null
export SCRIBANT_DOCUMENT_PAGE="$PWD/apps/client/dist-document"

echo "Joining them"
SWIFT_TEST_FLAGS="${SWIFT_TEST_FLAGS:-} --filter RealServerTests" apps/mac/build.sh --test
