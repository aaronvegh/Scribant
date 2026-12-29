#!/usr/bin/env bash
# Builds and installs the Cap'n Proto compiler at the version pinned in scripts/gen-capnp.sh,
# from the release's source archive, after checking its SHA-256. CI uses this because Linux
# distributions ship older versions, and the generated code depends on the compiler's version.
#
#   scripts/install-capnp.sh <prefix>      installs to <prefix>/bin/capnp and <prefix>/include
set -euo pipefail

prefix=${1:?usage: $0 <prefix>}
here=$(cd "$(dirname "$0")" && pwd)
version=$(sed -n 's/^CAPNP_VERSION=//p' "$here/gen-capnp.sh")
sha256=$(sed -n 's/^CAPNP_SHA256=//p' "$here/gen-capnp.sh")

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
archive="$work/capnproto-$version.tar.gz"
curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 \
  --output "$archive" "https://github.com/capnproto/capnproto/archive/refs/tags/v$version.tar.gz"
echo "$sha256  $archive" | sha256sum --check --strict

tar xzf "$archive" -C "$work"
cmake -S "$work/capnproto-$version/c++" -B "$work/build" -G Ninja \
  -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=OFF -DWITH_OPENSSL=OFF -DWITH_ZLIB=OFF \
  -DCMAKE_INSTALL_PREFIX="$prefix"
cmake --build "$work/build"
cmake --install "$work/build"
"$prefix/bin/capnp" --version
