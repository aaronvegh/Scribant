#!/usr/bin/env bash
# Proves the signing identity can sign, in seconds, before the build (decision 0050).
#
#   scripts/release/check-signing.sh <identity> <keychain>
#
# Signs a copy of /usr/bin/true as the release signs the app: the identity from the keychain,
# with the hardened runtime and a secure timestamp. If codesign refuses, it prints what the
# security daemons logged meanwhile: errors only, which name certificates and keychains, never
# keys or passwords.
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <identity> <keychain>" >&2
  exit 2
fi
identity=$1
keychain=$2

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp /usr/bin/true "$work/probe"

start=$(date "+%Y-%m-%d %H:%M:%S")
if codesign --force --timestamp --options runtime --keychain "$keychain" --sign "$identity" "$work/probe"; then
  echo "codesign can sign with $identity"
  exit 0
fi

sleep 1
echo "codesign cannot sign with $identity. What the security daemons logged:"
log show --start "$start" --style compact \
  --predicate 'process == "codesign" OR process == "trustd" OR process == "securityd"' 2>/dev/null \
  | grep -E "SecError|Exception|policy\]|MissingIntermediate|AnchorTrusted|keychain\]" | head -60 || true
exit 1
