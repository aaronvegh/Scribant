#!/usr/bin/env bash
# A Scribant server on this Mac for trying the app: its own PostgreSQL in Docker, its own
# certificate authority, and one org with an Owner invited. Everything lives in .dev/, which is
# not committed. Not a deployment: that arrives in Phase 1 (spec 6.9).
#
#   scripts/dev-server.sh          set up what is missing, then run the server (Ctrl-C stops it)
#   scripts/dev-server.sh invite   print the Owner's invitation again
#   scripts/dev-server.sh down     stop and remove the PostgreSQL container (data is lost)
#   scripts/dev-server.sh fixtures [small]
#                                  start again with the fixture org (decisions 0071, 0116):
#                                  three months of Chat, Mail, support tickets from customers,
#                                  Issues, Docs and Files among about 15 people, which takes
#                                  about half an hour; `small` lays out less, in a few minutes.
#                                  It prints codes for Ada, the Owner, and for Claude.
#
# Run the app with `scripts/mac-app.sh --open`, the signed build: `tauri dev` cannot make the
# device key, so it cannot enrol. In the app, the org address is localhost:8443; paste
# .dev/ca.pem as the organisation's own certificate authority.
set -euo pipefail
cd "$(dirname "$0")/.."

# A test that wants a server of its own, beside the one for trying the app, names another folder,
# container and ports (apps/ios/join-test.sh), and can name its org.
DEV=${DEV_SERVER_DIR:-.dev}
CONTAINER=${DEV_SERVER_CONTAINER:-scribant-dev-postgres}
PG_PORT=${DEV_SERVER_PG_PORT:-55432}
LISTEN=${DEV_SERVER_LISTEN:-127.0.0.1:8443}
ORG=${DEV_SERVER_ORG:-Acme}
HOST=localhost
OPENSSL=/usr/bin/openssl

mkdir -p "$DEV"
chmod 700 "$DEV"

invite() {
  cat "$DEV/invitation.txt"
}

# Everything but the certificates: the database, its files and search index, and the org.
remove_org() {
  docker rm -f -v "$CONTAINER" >/dev/null 2>&1 || true
  rm -f "$DEV/invitation.txt" "$DEV/master.key" "$DEV/master-key-passphrase" "$DEV/pg-password"
  rm -rf "$DEV/files" "$DEV/search"
}

FIXTURE_SCALE=""
case "${1:-up}" in
  up) ;;
  invite) invite; exit 0 ;;
  down)
    remove_org
    echo "Removed $CONTAINER and the org; the certificates in $DEV are kept."
    exit 0
    ;;
  fixtures)
    FIXTURE_SCALE="${2:-team}"
    case "$FIXTURE_SCALE" in
      team | small) ;;
      *) echo "usage: $0 fixtures [small]" >&2; exit 2 ;;
    esac
    remove_org
    ;;
  *) echo "usage: $0 [up|invite|down|fixtures [small]]" >&2; exit 2 ;;
esac

# PostgreSQL, with the server's role.
if [ ! -f "$DEV/pg-password" ]; then
  "$OPENSSL" rand -hex 24 >"$DEV/pg-password"
fi
chmod 600 "$DEV/pg-password"
PASSWORD=$(cat "$DEV/pg-password")
if ! docker inspect "$CONTAINER" >/dev/null 2>&1; then
  # DEV_SERVER_PG_ARGS adds PostgreSQL settings, such as
  # "-c shared_preload_libraries=pg_stat_statements" to see where a fixture's time goes.
  # shellcheck disable=SC2086
  docker run -d --name "$CONTAINER" -p "127.0.0.1:$PG_PORT:5432" \
    -e POSTGRES_PASSWORD="$PASSWORD" postgres:18-alpine postgres ${DEV_SERVER_PG_ARGS:-} >/dev/null
fi
docker start "$CONTAINER" >/dev/null
# Ready over TCP, not the socket: on first start the image runs a temporary server on the socket
# alone to set the database up, then restarts it, and a check over the socket can pass in between.
until docker exec "$CONTAINER" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1; do sleep 0.5; done
if ! docker exec "$CONTAINER" psql -U postgres -tAc "SELECT 1 FROM pg_roles WHERE rolname = 'scribant'" | grep -q 1; then
  docker exec "$CONTAINER" psql -U postgres -c "CREATE ROLE scribant LOGIN PASSWORD '$PASSWORD'" >/dev/null
  docker exec "$CONTAINER" psql -U postgres -c "CREATE DATABASE scribant OWNER scribant" >/dev/null
  SCRIBANT_ADMIN_DATABASE_URL="postgres://postgres:$PASSWORD@127.0.0.1:$PG_PORT/scribant" \
    cargo run -q -p scribant-cli -- install-audit --role scribant
fi

# A certificate authority of its own, and the server's certificate from it.
if [ ! -f "$DEV/server.pem" ]; then
  # P-256 keys by name, as rustls and webpki need them (LibreSSL otherwise writes the curve's
  # parameters out in full), and in PKCS#8.
  # LibreSSL writes a private value whose first byte is zero a byte short, about one key in
  # 256, which rustls refuses; such a key is made again. A whole one is 138 bytes in DER.
  key() {
    while :; do
      "$OPENSSL" ecparam -name prime256v1 -genkey -noout -param_enc named_curve |
        "$OPENSSL" pkcs8 -topk8 -nocrypt -out "$1"
      [ "$(sed '1d;$d' "$1" | base64 -d | wc -c | tr -d ' ')" = 138 ] && break
    done
  }
  key "$DEV/ca.key"
  key "$DEV/server.key"
  "$OPENSSL" req -x509 -new -sha256 -key "$DEV/ca.key" -out "$DEV/ca.pem" -days 365 \
    -subj "/CN=Scribant development CA" \
    -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" 2>/dev/null
  "$OPENSSL" req -new -key "$DEV/server.key" -out "$DEV/server.csr" -subj "/CN=$HOST" 2>/dev/null
  printf 'basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:%s\n' "$HOST" >"$DEV/server.ext"
  "$OPENSSL" x509 -req -in "$DEV/server.csr" -CA "$DEV/ca.pem" -CAkey "$DEV/ca.key" -CAserial "$DEV/ca.srl" -CAcreateserial -sha256 \
    -out "$DEV/server.pem" -days 365 -extfile "$DEV/server.ext" 2>/dev/null
  chmod 600 "$DEV/ca.key" "$DEV/server.key"
fi

cat >"$DEV/server.toml" <<EOF
database_url = "postgres://scribant:$PASSWORD@127.0.0.1:$PG_PORT/scribant"
master_key_file = "$PWD/$DEV/master.key"
master_key_passphrase_file = "$PWD/$DEV/master-key-passphrase"
files_dir = "$PWD/$DEV/files"
search_dir = "$PWD/$DEV/search"
listen = "$LISTEN"
workers = 2
log = "info,scribant=debug"

[tls]
mode = "builtin"
cert = "$PWD/$DEV/server.pem"
key = "$PWD/$DEV/server.key"
EOF
chmod 600 "$DEV/server.toml"

# The master key, locked with a random passphrase (decision 0036), and the org, once. A key
# from before passphrases cannot be used; start again with `down`.
if [ -f "$DEV/master.key" ] && [ "$(head -n 1 "$DEV/master.key")" != "coldline-master-key 2" ]; then
  echo "$DEV/master.key has no passphrase; run '$0 down' and then '$0' to start again." >&2
  exit 1
fi
if [ ! -f "$DEV/master.key" ]; then
  (umask 077 && "$OPENSSL" rand -hex 32 >"$DEV/master-key-passphrase")
  cargo run -q -p scribant-cli -- master-key create "$DEV/master.key" \
    --passphrase-file "$DEV/master-key-passphrase"
fi
if [ ! -f "$DEV/invitation.txt" ]; then
  if [ -n "$FIXTURE_SCALE" ]; then
    echo "Building the fixture org; this takes a while." >&2
    made=$(cargo run -q --release -p scribant-cli -- fixtures --config "$DEV/server.toml" \
      --host "$HOST" --org-name "$ORG" --owner-name "Ada" --scale "$FIXTURE_SCALE")
  else
    made=$(cargo run -q -p scribant-cli -- setup --config "$DEV/server.toml" --host "$HOST" \
      --org-name "$ORG" --owner-name "Ada")
  fi
  (umask 077 && {
    echo "Org address: $HOST:${LISTEN##*:}"
    echo "Its certificate authority: $PWD/$DEV/ca.pem"
    echo "$made"
  } >"$DEV/invitation.txt")
fi
invite
echo
exec cargo run -q -p scribant-server -- --config "$DEV/server.toml"
