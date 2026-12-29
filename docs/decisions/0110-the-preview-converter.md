# 0110: The preview converter

- **Date:** 2026-11-22
- **Status:** Decided by Claude, delegated by Aaron. Aaron allowed FFmpeg (LGPL-2.1-or-later) for the converter's image alone.
- **Spec sections:** 6.1, 6.4, 8.4
- **Plan:** Phase 2 step 12, second part (the first is [0109](0109-files-folders-versions-check-out.md))

## Question

Spec 8.4 gives files previews of images, PDFs, Office formats and video, "made by a sandboxed converter on the server (6.4)". Until now only images had them, decoded by the server itself. Step 12 is done when "a preview must come from a converter that cannot reach the network or other orgs' data". That raises these questions:

- Which tools open the files, and under which licences?
- Where do they run, and what can they reach?
- How does one file stay apart from the next, which may be another org's?
- How does the server send files and take back what is made, when what is made may come from a tool a file has taken over?
- What does each kind of file get, and how does a client ask for it?

## Decision

### The tools

- **LibreOffice** (MPL-2.0) makes an Office file into a PDF: `doc`, `docx`, `xls`, `xlsx`, `ppt`, `pptx`, `odt`, `ods`, `odp` and `rtf`. Debian's `-nogui` packages are used, with metric-compatible fonts (Liberation, Carlito, Caladea, DejaVu, Noto) so that documents keep their layout.
- **MuPDF** (AGPL-3.0, Coldline's own licence) draws a PDF's first page as a PNG, at 150 dpi and at most 1024 pixels a side. It was chosen over PDFium because Debian packages it, and its licence is ours.
- **FFmpeg** (LGPL-2.1-or-later) takes a video's frame at one second, or its first frame for a shorter one: `mp4`, `mov`, `webm` and `mkv`. It reads only the file (`-protocol_whitelist file`) and never stdin. LGPL is not on `deny.toml`'s list; Aaron allowed it for this image, which is separate from the server and loads FFmpeg as Debian builds it. No Rust crate links it.
- `tini` (MIT) is the image's first process, so the tools' orphaned children are reaped.

### A container of its own: `coldline-converter`

- A new crate, `coldline-converter`, holds the service and the protocol. The server uses only the protocol. The service runs in its own image, `ghcr.io/aaronvegh/coldline-converter`, built by `deploy/Dockerfile.converter` and published and signed by the Image workflow beside the server's.
- **Compose runs it with nothing to reach:**
  - `network_mode: none`;
  - a read-only root, with a 64 MiB `/tmp`, since LibreOffice keeps its pipe there whatever it is told;
  - every capability dropped but the five it needs to run jobs as another user and clean up after them (`CHOWN`, `DAC_OVERRIDE`, `FOWNER`, `SETUID`, `SETGID`), with `no-new-privileges`;
  - at most 256 processes and 2 GiB of memory;
  - no database, keys, settings or files of the server's. It shares one volume with the server, which holds only the socket, and has a work volume of its own.
- **It fails closed.** Before taking work, it refuses to start if any network interface but loopback is up. The kernel gives even a namespace with no network its fallback tunnel devices, such as `tunl0`, but they are down, and raising one needs `CAP_NET_ADMIN`, which the converter never has; an interface whose flags cannot be read counts as up. It then starts a process as the job user, cleans, and refuses to start if the process outlived the clean. It stops, rather than go on, if a job's process ever outlives its job.

### One file at a time, as a user of its own

- Jobs run one at a time. Each file is written to a fresh folder, `0700`, owned by the job user (`convert`, uid 10102), which is not the converter's.
- Each tool runs as the job user in that folder, with an empty environment (`HOME` and `TMPDIR` are the folder), stdin closed, in its own process group, under a time limit: 120 seconds for LibreOffice, 30 for MuPDF and FFmpeg.
- **After each tool, nothing of the job runs.** The converter runs itself as the job user, with `end-jobs`, which signals every process the job user may signal (`kill(-1, SIGKILL)`, through `nix`'s safe API), until `/proc` shows none but zombies, which `tini` reaps. Only then is the output read. A tool's error output is read to its end, its first 4 KiB kept for the log, so a tool that says much is never stalled. The output must be plain files reached through plain folders, never a link, and within the protocol's limits.
- **Before and after each job,** the job's folder is removed and `/tmp` and `/dev/shm`, the only other places the job user may write, are emptied. So a file that takes over a tool finds nothing of another file, which may be another org's, and leaves nothing for the next.

### The socket

- The server sends each file over a Unix socket on the shared volume, `/run/coldline-converter/converter.sock`, `0660` and owned by the server's group. One request and one reply cross each connection.
  - **Request:** `CLC1`, the kind (PDF, Office or video), an extension of 1 to 8 lower-case letters and digits taken from the media type, never the file's name, then the file's size and the file.
  - **Reply:** `CLR1`, then either the picture (at most 32 MiB) and a PDF (at most 256 MiB, empty unless the file is an Office file), or a reason nothing was made (at most 1 KiB). (Changed 2026-11-23: `CLR2` also carries the text of a PDF's or Office file's pages, at most 1 MiB, [0114](0114-search-text-and-document-notifications.md).)
- Every length is checked before anything is read, and both parsers are fuzzed (`request` and `reply`).
- **The server treats the reply as hostile.** It decodes the picture again with its own thumbnailer, as it does an uploaded image, into a PNG or JPEG of at most 512 pixels a side, and keeps a PDF only for an Office file, and only if it starts as one does. A picture that does not decode means no preview.
- The server streams the file to the converter a part at a time, opening each part as it goes, and waits at most 180 seconds, which holds within a job's four minutes (decision 0026).

### Which files, and what they get

- `coldline-model::preview` says which files get a preview, by media type: images, PDFs, the Office types and the video types above. PDFs and Office files of more than 128 MiB and videos of more than 1 GiB get none. The extension the converter is told comes from the same table.
- One job does all of it: `thumbnail`, which uploads and mail from outside already queue, now for every file that may have a preview. An image is decoded in the server, as before. Everything else goes to the converter. Mail from outside gets previews too: its attachments are the most hostile files there are, which is what the sandbox is for.
  - A PDF's thumbnail is its first page; a video's is its frame.
  - An Office file's thumbnail is its first page, and it also keeps the PDF made of it, its **preview**, for the viewer (step 14).
- The store records the thumbnail and the preview together, in one transaction, after locking the version. A second job for the same version now records nothing, where before it could leave a blob whose parts were removed. The file's body says it has a thumbnail, and its size, as for an image.
- A restored version keeps its preview with its thumbnail, and one without a thumbnail gets the job, whatever its kind.
- **Without a converter,** files other than images have no preview:
  - A server with no `[converter]` setting never sends one.
  - The server image names the socket (`COLDLINE_CONVERTER_SOCKET`). An install whose `compose.yaml` is from before previews has no folder for the socket, and the job ends with no preview.
  - A converter that is stopped or starting, where the folder is there but nothing answers, fails the job, which is tried again with backoff and parked after ten tries (decision 0026).
- Text extraction for search comes with step 15, from the same converter. (Done 2026-11-23, in the same job, [0114](0114-search-text-and-document-notifications.md).)

### Asking for a preview

- A download ticket names what it serves: the content, the thumbnail or the preview (`Rendition` in the store). `Files.download` gains `preview`, and asking for both a thumbnail and a preview is refused. A ticket for a preview is checked as any other: the user must be able to view the file each time it is used.
- The client core caches a preview beside the content and thumbnail. The cache's `thumbnail` column holds the rendition's code: 0 and 1, as the flag was, and 2 for a preview, so entries already cached keep theirs, as does each entry's encryption, and the schema is unchanged. `coldline-blob://…/<version>/preview` and `blobUrl(…, { preview: true })` show it.

## Why

- **A container of its own, rather than a sandbox inside the server's,** because the server holds every org's keys and database connection, and the tools that open Office files and videos are large C and C++ programs with a long history of vulnerabilities. A tool taken over in the converter's container finds no network, no secrets and nothing of the server's.
- **A user of its own for each job, and a full clean between jobs,** because one container serves every org on the instance. The container keeps a compromised tool away from the server; the job user and the clean keep it away from the next file.
- **Refusing to start, rather than trusting Compose,** because an install's `compose.yaml` is the operator's to edit. A converter that finds itself on a network does not run.
- **Decoding the picture again,** because the reply comes from where hostile files are opened. The server already decodes untrusted images safely; the converter's picture is one more.
- **One job for thumbnails and previews,** because they come from one run of the tools, and are recorded together.
- **MuPDF rather than PDFium,** because its licence is Coldline's own, Debian packages and patches it, and it draws a page with one command.

## Consequences

- `coldline-converter` is a new crate: the protocol, used by `coldline-files`, and the service binary. Its fuzz targets are in `scripts/fuzz.sh`.
- `deploy/compose.yaml` gains the `converter` service and the `converter-socket` and `converter-work` volumes. An install copies the new `compose.yaml` once to have previews; until then it has image thumbnails only.
- The Image workflow builds the converter's image on every change, smoke-tests it with `scripts/converter-smoke.sh` (a real PDF, docx and MP4 previewed, nothing left behind, and no start with a network), and gives it to the package test, in which a PDF uploaded from a client gets its thumbnail. `main` publishes and signs it as `coldline-converter:main` and `:sha-<commit>`.
- The store gains a migration (`file_versions.preview_id` and `preview_type`, and `download_tickets.preview`), `Rendition` and `StoreError::NoPreview`.
- `coldline-files` gains `Files::with_converter` and `FilesError::Converter`; the server gains `[converter] socket`.
- `clippy.toml` knows LibreOffice, MuPDF and FFmpeg as names.
- Tests:
  - the protocol's round trips and limits, with property tests, and the sandbox's network check and plain-file reads, in `coldline-converter`;
  - `coldline-files/tests/service.rs`, against a fake converter on a socket: a PDF and a docx previewed, the docx's PDF served only to those who can view it, a restored version keeping its preview, a hostile reply refused, a stopped converter retried, and no preview without one;
  - the smoke test and the package test above, on the real images.
