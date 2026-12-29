#!/usr/bin/env bash
# Regenerates the Rust code for scribant-proto's schemas (decision 0010). The generated code is
# checked in, so building needs neither capnp nor capnpc-rust; CI runs this with --check and
# fails if the checked-in code is stale.
#
# Needs capnp at CAPNP_VERSION and capnpc-rust at CAPNPC_VERSION. The generated code embeds the
# compiler's output, so a different capnp version produces different code and fails the check:
#   scripts/install-capnp.sh <prefix>      (or Homebrew's capnp, when it is this version)
#   cargo install capnpc --version "$CAPNPC_VERSION" --locked
set -euo pipefail

CAPNP_VERSION=1.5.0
# SHA-256 of https://github.com/capnproto/capnproto/archive/refs/tags/v$CAPNP_VERSION.tar.gz,
# the same archive and checksum Homebrew's capnp formula uses. Read by scripts/install-capnp.sh.
CAPNP_SHA256=d5ebdf858e9885c33d4b3f765006d68bd66e9b002bf4d607ff4317ef9c1aac6a
CAPNPC_VERSION=0.27.0

cd "$(dirname "$0")/.."

command -v capnp >/dev/null || { echo "capnp is not installed" >&2; exit 1; }
installed=$(capnp --version | sed -n 's/^Cap.n Proto version //p')
if [ "$installed" != "$CAPNP_VERSION" ]; then
  echo "capnp $CAPNP_VERSION is needed, but $installed is installed: see the top of $0" >&2
  exit 1
fi
command -v capnpc-rust >/dev/null || {
  echo "capnpc-rust is not installed: cargo install capnpc --version $CAPNPC_VERSION --locked" >&2
  exit 1
}

schema_dir=crates/scribant-proto/schema
out_dir=crates/scribant-proto/src/generated
target=$out_dir
if [ "${1:-}" = "--check" ]; then
  target=$(mktemp -d)
  trap 'rm -rf "$target"' EXIT
fi

mkdir -p "$target"
capnp compile --import-path=crates --src-prefix="$schema_dir" -orust:"$target" "$schema_dir"/*.capnp
rustfmt --edition 2024 "$target"/*.rs

if [ "${1:-}" = "--check" ]; then
  if ! diff -r "$out_dir" "$target"; then
    echo "The generated code in $out_dir is stale. Run scripts/gen-capnp.sh and commit the result." >&2
    exit 1
  fi
  echo "Generated code is up to date."
fi
