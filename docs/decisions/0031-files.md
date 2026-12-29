# 0031: Files: sealed blobs in parts, tickets over HTTPS, platform fields, and grants that follow attachments

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 4.4, 4.5, 5.2, 5.9, 5.11, 6.1, 6.3, 6.5, 8.4, 8.8, 9.1

## Question

Phase 1 step 6 adds files, so that messages and mail can carry attachments. The spec gives the shape (5.9): uploads in 8 MiB chunks that resume, downloads by ticket with ranges, storage by SHA-256 with duplicates removed within one org, a data key per blob under the org key (6.5), thumbnails, an encrypted client cache (5.11) and `coldline-blob://` (9.1). Attaching gives recipients a scoped grant to view the file when the sender has `share` on it (4.5). The spec does not say:

- how a blob is laid out and sealed, so that a range can be read without the whole file, and how the org key is held;
- whether "storage by SHA-256" means objects are named by their hash;
- what a ticket is, how long it lasts, and what it is bound to;
- who writes a file's size, hash and version, and how the file type is declared;
- what "a scoped grant" from an attachment is, how long it lasts, and who holds it;
- how the client keeps an upload going across a dropped connection or a restart.

## Decision

**Blobs.** Each blob has its own random data key, wrapped by the org key with AES-256-GCM and bound to the org and the blob. Each org key is sealed by the instance master key, bound to the org and the key's version, and kept in `org_file_keys`; the server opens it once and keeps it in memory. The org's first key is made when it first needs one.

- A blob is stored in parts of 8 MiB, the upload's chunks, each an object of its own in object storage. A part starts with `CLB1` and a random salt; its key is HKDF-SHA256 of the data key with that salt.
- Each part is sealed in segments of 64 KiB with AES-256-GCM. A segment's nonce is its index with a flag on the last one; its additional data names the blob and the part. So segments cannot be moved, reordered or cut off unnoticed, and a range opens only the segments it covers.
- A part sent again is sealed again with a new salt, so no key and nonce are ever used twice.
- Objects are named `orgs/<org>/blobs/<blob id>/<part>`, by random id, **not by hash**. The SHA-256 is kept only in the database. A name made from the hash of the plaintext would let anyone who can list the storage check whether an org holds a known file.
- Storage is `object_store`: a local directory now (`files_dir`), S3 in step 10.

**Deduplication.** When an upload finishes, the service reads every part back, opens it and hashes it. Only content whose hash matches the declared one is accepted. If the org already holds a blob with that hash, the new file version uses it, and the upload's own parts are deleted. Two uploads of the same content finishing at once end with one blob. Content is never shared between orgs.

**Tickets.** A ticket is 32 random bytes in lower-case hex, shown once and stored only as its SHA-256.

- An upload ticket lasts 24 hours, and works only while the device that began the upload and its user are active. An upload left unfinished is removed with its parts when it lapses, by a job.
- A download ticket lasts 5 minutes and is bound to the session that asked for it: it ends when the session's connection closes. Each use checks again that the device and user are active and that the user can still view the file.
- A ticket that does not work is answered 404, the same as one that never existed. Tickets are never logged.
- `PUT /files/upload/<ticket>/<n>` takes one whole part, exactly the size the upload expects, at most 8 MiB, within 15 minutes. `GET /files/download/<ticket>` serves the whole content or one range (RFC 9110), with `Content-Disposition: attachment`, `nosniff`, a sandboxing CSP and `no-store`. `/.well-known/coldline` names the file service as `files_url`.
- The RPC calls are `Session.files`: `beginUpload`, `upload` (the parts that arrived, to resume), `finishUpload`, `cancelUpload` and `download`. `finishUpload` takes the upload's id; the ticket is used only over HTTPS.

**The file type.** `coldline.files.file` is a built-in type: a child of a space, holding nothing, with full history. Its `name` can be edited. Its `media_type`, `size`, `sha256` and `file_version`, and the thumbnail's `width`, `height` and `thumbnail`, are **system fields**: a new field key, `system = true`, allowed only on built-in types, at the top level, with no default and no grant. Nobody writes a system field through a create or update. The store writes them when an upload finishes and when a thumbnail is made, so a file's size and hash are always the ones the service checked. A file is made only by uploading one. Each upload of a new version adds a version, and the content of every version stays readable.

**Thumbnails.** When an image (PNG, JPEG, GIF or WebP) finishes uploading, a job decodes it, with limits on its size and memory, and makes a thumbnail at most 512 pixels on its long side: PNG if the image has transparency, otherwise JPEG. The thumbnail is a blob of its own. A file that does not decode simply has no thumbnail.

**Attachments give grants that follow the source.** When a file is attached to an object, everyone who can view that object gets Viewer on the file, through a grant that names the object it comes from (`via`):

- The holders are every principal whose access at the source's boundary includes a role that allows `view` on the source's type, and the source's owner, while the source is live.
- They are rewritten whenever the source's access changes: grants, inheritance, fields that grant (decision 0030), moves, trash and restore, and owner transfer. So someone added to a conversation sees the files already in it, as they see its history (4.12), and someone removed loses them.
- A grant through a hidden field stays hidden: a Bcc recipient sees the attachment, and nobody else sees that they do.
- Attaching needs `share` on the file. Something attached holds nothing, and an object is never both an attachment's source and its target, so grants never chain.
- An attachment grant cannot be revoked by itself. It goes when the attachment is removed, or when the source's access no longer includes the holder.

**The client.** Choosing a file hashes it and records the upload in the account's encrypted database. While signed in, the engine sends uploads one at a time: it begins each with the server and keeps the ticket in the database; sends the parts the server does not yet have; and finishes it. The file then arrives by sync. After a drop or a restart, it asks the server which parts arrived and sends the rest. If the ticket has lapsed, it begins again. The source file is read in place: if it changes before the upload finishes, the upload stops and says so.

Opening a file downloads it into the account's cache, which is sealed as blobs are: segments of 64 KiB, AES-256-GCM, under a random cache key kept in the encrypted database, so under the keystore's key (5.11). A cut-off download resumes after its whole segments. The client checks the content's SHA-256 against the server's before using it. The cache keeps at most 2 GiB, removing what was used least recently. The web view reads cached content through `coldline-blob://localhost/<account>/<file>/<version>/<content|thumbnail>`, served in ranges of at most 8 MiB, as media elements ask.

**Fuzzing.** New targets: the `Range` parser, image decoding for thumbnails, opening stored parts and wrapped keys, and the file routes with real and made-up tickets.

## What waits, and for what

- **S3** storage, with MinIO in tests: step 10, when the server is deployed.
- **Rotating the org key** (6.5), which rewraps data keys and leaves blobs as they are: a `coldline admin` command in step 11. Keys already carry a version for it.
- **Per-org file size limits.** The limit is stored per org (5 GiB by default) and enforced when an upload begins; the command to change it comes with `coldline admin`, step 11.
- **Malware scanning** (5.9 says "optionally"): not in Phase 1. `finishUpload` is where it will run.
- **Removing blobs** no version uses: with purging, when the trash and retention are enforced (6.11). Until then nothing is deleted that a version might use.
- **Folders, My files, check-out, previews of PDF, Office and video**, and the files UI (8.4): with the Files app.
- **Org policy that limits or forbids the offline cache** (5.11): with org policy in the admin console.
- **Plugin UI in a sandboxed web view** must not reach `coldline-blob://` for files its user's plugin cannot see. That comes with the escape hatch (7.5).

## Why

- **Parts and segments.** Sealing each 8 MiB part as it arrives lets an upload resume part by part, and segments let a range be served by opening only what it covers. Sealing the whole file as one would need it all before anything could be read.
- **Random names.** Content-addressed names leak which files an org holds to anyone who can list the bucket. Deduplication needs only the hash, and the database holds it.
- **System fields.** If clients wrote a file's size and hash, a file could claim to be something it is not. Fields that only the platform writes keep what the body says equal to what was checked.
- **Grants that follow the source.** A grant given once, at attaching, would miss people who join later and keep people who leave. Rewriting it from the source's access, in the same transaction as every change to that access, keeps one rule, and the store's model test checks it.
- **Tickets bound to a session.** A download URL that leaks, for example into a log, works for at most 5 minutes and not after its session ends, and never for someone who has lost access.

## Consequences

- New crate `coldline-files`: the blob format, the org keys, the service, thumbnails, and its fuzz targets. The `Range` parser lives in `coldline-proto`, shared by the server and the client.
- New tables `org_file_keys`, `blobs`, `uploads`, `upload_parts`, `file_versions` and `download_tickets`, all under row-level security; `orgs.max_file_bytes`; `grants.via`, deleted with its source.
- New jobs: `expire_upload` and `thumbnail`, run by the file service.
- The protocol gains `Session.files`, the `Files` interface, `Upload` and `Content`, and `GrantRecord.via`. The client's grants carry `via`.
- The server's configuration gains `files_dir`, required.
- New store errors: `LinkGrant`, `UploadRefused`, `NoSuchUpload`, `UploadIncomplete`, `UploadMismatch`, `NoSuchTicket` and `NoThumbnail`.
- The client's database gains `uploads`, `cache_key` and `cache_entries`; the bridge gains the upload and `openFile` commands, and `blobUrl`.
- Type declarations gain `system` on fields.
- CI: the Mac job runs only `coldline-files`' unit tests, since its service tests need PostgreSQL in Docker. The Linux job builds with line-table debug info and frees the runner's unused toolchains, so the workspace's lint and test builds fit on its disk.
