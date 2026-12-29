#!/usr/bin/env bash
# Runs every fuzz target for a while (decision 0003): the object model's manifest, body,
# rich-text and email-address parsers, the protocol's parsers, a whole server connection before
# and after sign-in, the file service's image decoding, stored parts and HTTP routes (decision
# 0031), the head of a page fetched for a link preview (decision 0055), the TXT records of a
# mail domain (spec 6.8), the updates and state vectors of collaborative documents (decision 0107), the Markdown and
# DOCX files documents are imported from (decision 0111), and the SMTP gateway's commands, whole sessions, and messages read and sanitised (decision
# 0098), what the push relay reads from a server (decision 0143), and what the website's help
# form posts (decision 0194).
# CI runs this weekly on main, ten minutes a target (decision 0034); run that workflow by hand,
# or this script, after any capnp or capnp-rpc upgrade.
#
#   scripts/fuzz.sh [seconds per target]
#
# Needs nightly Rust, cargo-fuzz, and SCRIBANT_FUZZ_DATABASE_URL: a PostgreSQL superuser URL
# such as postgres://postgres:postgres@localhost:5432. The server target uses a real database
# (CLAUDE.md: storage is never mocked); it creates and replaces `scribant_fuzz` there.
set -euo pipefail

cd "$(dirname "$0")/.."
seconds=${1:-60}
: "${SCRIBANT_FUZZ_DATABASE_URL:?set SCRIBANT_FUZZ_DATABASE_URL to a PostgreSQL superuser URL}"

# run <fuzz crate> <target> [read-only seed directories...]: the first corpus directory grows;
# libFuzzer also reads any others given, and leaves them unchanged. A target that fails does not
# stop the ones after it: all are run, and the script fails at its end, naming them. An input
# that takes a minute is a fault (decision 0118): libFuzzer's own limit is twenty minutes, longer
# than a weekly run gives a target.
failed=()
run() {
  local dir=$1 target=$2
  shift 2
  echo "fuzzing $target for ${seconds}s"
  mkdir -p "$dir/corpus/$target"
  # shellcheck disable=SC2086 # BUILD is one flag or none
  (cd "$dir" && cargo +nightly fuzz run ${BUILD:-} "$target" "corpus/$target" "$@" -- \
    -max_total_time="$seconds" -max_len=65536 -rss_limit_mb=4096 -timeout=60 -print_final_stats=1 \
    ${MALLOC_LIMIT_MB:+-malloc_limit_mb="$MALLOC_LIMIT_MB"}) || failed+=("$target")
}

run crates/scribant-model/fuzz manifest seeds/manifest
run crates/scribant-model/fuzz body seeds/body
run crates/scribant-model/fuzz rich_text seeds/rich_text
run crates/scribant-model/fuzz email_address seeds/email_address
run crates/scribant-model/fuzz enrolment_link seeds/enrolment_link

run crates/scribant-proto/fuzz decode_frame
run crates/scribant-proto/fuzz read_object
run crates/scribant-proto/fuzz read_annotation
run crates/scribant-proto/fuzz range_header

# Two things differ for yrs, which reads documents (decision 0117).
# - It reserves room for the entries its input claims, fallibly: a reservation the machine
#   refuses is a decoding error, and one it grants is not written to before the entries are
#   read. So a refused allocation gives null, as it does outside the sanitizer, and one large
#   request is not itself a fault. Memory that is used still is: -rss_limit_mb.
# - It is built as it ships (-O), without its debug assertions. One of them refuses a client id
#   of more than 53 bits, which a release build reads.
ASAN_OPTIONS=allocator_may_return_null=1 MALLOC_LIMIT_MB=1048576 BUILD=-O \
  run crates/scribant-docs/fuzz update seeds/update

run crates/scribant-files/fuzz thumbnail
run crates/scribant-files/fuzz open_part

run crates/scribant-converter/fuzz request
run crates/scribant-converter/fuzz reply

run crates/scribant-push/fuzz request

run crates/scribant-help/fuzz help_form seeds/help_form

run crates/scribant-formats/fuzz markdown seeds/markdown
run crates/scribant-formats/fuzz docx seeds/docx

(cd crates/scribant-server/fuzz && cargo +nightly run --release --bin make_seeds -- corpus/rpc_connection)
run crates/scribant-server/fuzz rpc_connection
run crates/scribant-server/fuzz files_http
run crates/scribant-server/fuzz preview_head
run crates/scribant-server/fuzz mail_records
run crates/scribant-server/fuzz releases_feed seeds/releases_feed

run crates/scribant-smtp/fuzz smtp_command seeds/smtp_command
run crates/scribant-smtp/fuzz smtp_session seeds/smtp_session
run crates/scribant-smtp/fuzz mime_message seeds/mime_message
run crates/scribant-smtp/fuzz smtp_reply seeds/smtp_reply
run crates/scribant-smtp/fuzz delivery_report seeds/delivery_report
run crates/scribant-smtp/fuzz relay_event seeds/relay_event

if [ ${#failed[@]} -gt 0 ]; then
  echo "failed: ${failed[*]}" >&2
  exit 1
fi
