#!/usr/bin/env bash
# The runner's own keychains, for a release job to put back when it ends.
#
#   scripts/release/runner-keychains.sh list      the user's search list, one keychain a line
#   scripts/release/runner-keychains.sh default   the user's default keychain
#
# A job makes a keychain of its own in $RUNNER_TEMP, puts it in the list and may make it the
# default, and puts the runner's back at the end. A job that is cut off does not, and its
# keychain is then deleted with the rest of $RUNNER_TEMP: the list and the default name a file
# that is gone, and `security` fails with "A default keychain could not be found". So only
# keychains that are there, and are not a job's, count as the runner's; with none, the login
# keychain is.
set -euo pipefail

login="$HOME/Library/Keychains/login.keychain-db"

# Whether a keychain is the runner's own: a file, and not in a job's temporary folder.
own() {
  [ -f "$1" ] || return 1
  [ -z "${RUNNER_TEMP:-}" ] || case "$1" in "$RUNNER_TEMP"/*) return 1 ;; esac
}

case "${1:-}" in
  list)
    found=0
    while read -r keychain; do
      if own "$keychain"; then
        echo "$keychain"
        found=1
      fi
    done < <(security list-keychains -d user | tr -d '" ')
    [ "$found" = 1 ] || echo "$login"
    ;;
  default)
    keychain=$(security default-keychain -d user 2>/dev/null | tr -d '" ' || true)
    if own "$keychain"; then echo "$keychain"; else echo "$login"; fi
    ;;
  *)
    echo "usage: $0 list|default" >&2
    exit 2
    ;;
esac
