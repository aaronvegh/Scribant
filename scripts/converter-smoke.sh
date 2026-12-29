#!/bin/sh
# Smoke-tests the preview converter's image (decision 0110): run as Compose runs it, it makes a
# picture of a real PDF, docx and MP4, and a PDF of the docx; it leaves no job process or file
# behind; and it refuses to start with a network.
#
#     scripts/converter-smoke.sh IMAGE
set -eu

image=${1:?usage: scripts/converter-smoke.sh IMAGE}
name=scribant-converter-smoke-$$
socket=scribant-converter-smoke-socket-$$
work=scribant-converter-smoke-work-$$
files=$(mktemp -d)
chmod 0777 "$files"

cleanup() {
    docker rm -f "$name" >/dev/null 2>&1 || true
    docker volume rm -f "$socket" "$work" >/dev/null 2>&1 || true
}
trap cleanup EXIT

fail() {
    echo "converter smoke test: $*" >&2
    docker logs "$name" >&2 2>&1 || true
    exit 1
}

# Real files, made by the image's own tools: a docx with LibreOffice, a PDF with MuPDF and a
# two-second MP4 with FFmpeg.
docker run --rm --network none --entrypoint sh -v "$files:/files" "$image" -c '
    set -eu
    cd /tmp
    printf "Scribant\n\nA preview of a document.\n" > note.txt
    HOME=/tmp soffice --headless --norestore --convert-to docx --outdir /files note.txt >/dev/null
    printf "%s\n" "%PDF-1.4" > /dev/null
    mutool create -o /files/page.pdf /dev/stdin <<PAGE
%%MediaBox 0 0 595 842
BT /F1 24 Tf 72 700 Td (Scribant) Tj ET
PAGE
    ffmpeg -loglevel error -f lavfi -i testsrc=duration=2:size=320x240:rate=10 -pix_fmt yuv420p /files/clip.mp4
    chmod 0644 /files/*
'

docker volume create "$socket" >/dev/null
docker volume create "$work" >/dev/null
docker run -d --name "$name" --network none --read-only --tmpfs /tmp:size=64m,mode=1777 \
    --cap-drop ALL --cap-add CHOWN --cap-add DAC_OVERRIDE --cap-add FOWNER \
    --cap-add SETUID --cap-add SETGID --security-opt no-new-privileges:true \
    --pids-limit 256 --memory 2g \
    -v "$socket:/run/scribant-converter" -v "$work:/work" -v "$files:/files:ro" \
    -e SCRIBANT_CONVERTER_CLIENT_GID=0 \
    "$image" serve >/dev/null

ready=
for _ in $(seq 1 60); do
    if docker logs "$name" 2>&1 | grep -q "converter ready"; then ready=1; break; fi
    [ "$(docker inspect -f '{{.State.Running}}' "$name")" = true ] || fail "it stopped"
    sleep 1
done
[ -n "$ready" ] || fail "it never became ready"

convert() {
    docker exec "$name" scribant-converter convert "$1" "/files/$2" "/work/out-$1" \
        || fail "it made nothing of $2"
    docker exec "$name" sh -c "head -c 8 /work/out-$1.png | od -An -tx1 | tr -d ' \n'" \
        | grep -q '^89504e470d0a1a0a$' || fail "the picture of $2 is not a PNG"
}

convert pdf page.pdf
convert office note.docx
docker exec "$name" sh -c 'head -c 5 /work/out-office.pdf' | grep -q '^%PDF-' \
    || fail "the docx was not made into a PDF"
convert video clip.mp4
echo "converter smoke test: made pictures of a PDF, a docx and an MP4, and a PDF of the docx"

# Nothing of a job is left: no process of the job user, and no job folder.
[ -z "$(docker exec "$name" sh -c 'ps -o uid= -e | grep -x " *10102" || true')" ] \
    || fail "a job process outlived its job"
docker exec "$name" sh -c '[ ! -e /work/job ] && [ -z "$(find /tmp /dev/shm -mindepth 1 | head -n 1)" ]' \
    || fail "a job's files were left behind"
echo "converter smoke test: no job process or folder outlived its job"

# With a network, it will not start.
if docker run --rm --read-only --cap-drop ALL --cap-add CHOWN --cap-add DAC_OVERRIDE \
    --cap-add FOWNER --cap-add SETUID --cap-add SETGID "$image" serve >/dev/null 2>&1; then
    fail "it started with a network"
fi
echo "converter smoke test: refused to start with a network"
