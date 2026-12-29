# 0038: File content can live in S3, and the Compose package's S3 is SeaweedFS

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 6.1, 6.9

## Question

Decision 0031 kept file content in a directory (`files_dir`) and left S3, "with MinIO in tests", to Phase 1 step 10. Spec 6.9 has the Compose package start "an optional MinIO for S3-style storage". The spec does not say:

- how the S3 bucket and its credentials are configured;
- how the server's HTTPS to S3 is trusted;
- whether plain HTTP is allowed to a service on the same machine;
- what S3 service the Compose package ships, now that MinIO's community edition is no longer published.

## Decision

**File content is kept in `files_dir` or in `files_s3`, exactly one of them.**

```toml
[files_s3]
bucket = "coldline"                    # must exist
region = "us-east-1"                   # the default
endpoint = "http://seaweedfs:8333"     # for other services than AWS
# endpoint_ca = "…"                    # trust only this CA for the endpoint
access_key_id = "coldline"
secret_access_key_file = "/run/secrets/s3_secret_access_key"
```

- **The secret access key is read from a file**, such as a Docker secret, readable only by the server's user, like the master key's passphrase (decision 0036). It is never written in the settings.
- **With neither `access_key_id` nor `secret_access_key_file`**, credentials come from the environment (`AWS_ACCESS_KEY_ID` and so on) or the instance's role, as other AWS clients find them.
- **At start the server lists the bucket's `orgs/` prefix** and stops if it cannot. Wrong credentials or a missing bucket show at once, not at the first upload.
- **`http://` is allowed for an endpoint** on the same private network, such as the Compose package's own service. What is stored is sealed already, in parts under random names (decision 0031), so the network learns sizes and timing only. `https://` is trusted through the system's roots, or only `endpoint_ca`.
- **The layout is unchanged:** `orgs/<org>/blobs/<blob>/<part>`, the same as in a directory. Content can move between the two by copying.

**The server's HTTP client for S3 is its own.** `object_store` is built with its S3 support (`aws-base`) and `ring`, but without its bundled `reqwest` client. The server provides an HTTP client on `hyper` and `rustls`, shared with ACME (decision 0037). A connection may take 10 seconds to open, and a response 60 seconds to start.

**The Compose package's optional S3 service is SeaweedFS**, not MinIO. SeaweedFS runs as one container (`weed server -s3`) and is under the Apache 2.0 licence. The tests run against the same image, pinned to a version, so what is tested is what ships.

## Why

- **MinIO is no longer an option.** Its community edition stopped publishing images and binaries in October 2025, and its repository has since been archived. An image nobody patches has no place in a security-first package.
- **SeaweedFS over the other options.** Garage (AGPL) is good, but it needs a layout set up by hand before it stores anything. RustFS is new, and its S3 support is still labelled a preview. SeaweedFS is mature, and it starts with one command.
- **Our own HTTP client.** `object_store`'s bundled client turns on `reqwest`'s TLS with a compiled-in root list (CDLA-licensed, not on the allowed list) and a second crypto library (aws-lc-rs). Ours trusts the operating system's store, which the operator controls, and uses the `ring` provider that the rest of the server uses.
- **A secret in a file**, not in the settings, because settings files get copied, pasted into tickets, and kept in configuration repositories.

## Consequences

- Decision 0031's "S3 in step 10, MinIO in tests" is done this way, with SeaweedFS in place of MinIO.
- The files test runs the whole upload, resume and ranged download on both storages. Against SeaweedFS in Docker, it also checks that a cancelled upload's parts leave the bucket.
- Config tests cover the choice of storage, the settings, and their overrides from the environment.
- `coldline backup` copies blobs from whichever storage is configured.
