# 0040: The Compose package: one image, an `init` that writes the install, and a test that installs, upgrades, backs up and restores

- **Date:** 2026-11-14
- **Status:** Decided. Aaron chose the registry (GHCR, private for now) and the signing (a cosign key pair). He left the other technical choices to Claude.
- **Spec sections:** 6.9, 6.10, 6.11

## Question

Phase 1 step 10 asks for a signed server image for amd64 and arm64 with an SBOM. `docker compose up` starts the server and PostgreSQL, with optional S3 storage. First start runs setup: domain, TLS, storage and the first Owner's code. The step is done when CI starts the package from nothing, sets it up, writes data, upgrades it, backs it up, restores it elsewhere, and finds the data intact. Spec 6.9 says the images go to a public registry, and that Compose also starts LiveKit. It does not say:

- what the image holds, and what it runs as;
- how an install gets its settings and secrets, and who can read them;
- how the server gets a database role that row-level security applies to;
- where the image is published, and how it is signed while the repository is private.

## Decision

### The image

`deploy/Dockerfile` builds `coldline-server` and the `coldline` CLI in one image, on Debian trixie. Both base images are pinned by digest. The Rust build runs on the build machine's own architecture and cross-compiles for the other, so an arm64 image needs no emulated compiler. The runtime has `pg_dump` and `pg_restore` of PostgreSQL 18, from the PostgreSQL project's apt repository, whose signing key's fingerprint the build checks. The build context is an allowlist (`deploy/Dockerfile.dockerignore`).

The image starts as root, and its entrypoint (`deploy/entrypoint.sh`) does only what needs root:

- it reads the PostgreSQL administrator's password from its Docker secret, which only root can read;
- it gives the data volume and `/backups` to the `coldline` user (uid 10001) the first time;
- it then drops to that user with `setpriv`, with no capabilities and `no_new_privs`, and runs the command.

The default command, `serve`, runs `coldline prepare-database`, then `coldline install-audit`, then removes the administrator's URL from its environment, and runs the server. The server never holds the administrator's password. Any other word is a `coldline` command, such as `setup`, `backup` or `restore`. `restore` makes the role and the database but installs nothing, because a restore goes into an empty database.

### `coldline prepare-database`

It connects as the administrator. It makes the server's role from the configuration's `database_url`, with `LOGIN NOSUPERUSER NOBYPASSRLS`, or sets the password of the role if it exists. It refuses a role that is a superuser or bypasses row-level security. It makes the database, owned by that role, if it is missing. The server's queries therefore always meet the row-level security policies (spec 6.3, 6.5).

### `coldline init`

`docker compose run --rm setup init --domain <host> …` runs once, in an empty install directory. It takes:

- TLS: `tls-alpn-01` on port 443 (the default), `http-01` with `--http-bind` for another web server to forward to, or `own` with `--cert` and `--key`;
- storage: a Docker volume (the default), `seaweedfs` beside the server, or `s3` with a bucket of the operator's own;
- `--restore-passphrase-file`, for an install that a backup will be restored into.

It checks every choice and reads every input before it writes anything. It then writes:

| Path | Owner and mode | Holds |
| --- | --- | --- |
| `config/server.toml` | uid 10001, `0640` | The server's settings, checked by the server's own parser |
| `config/tls/` | key: uid 10001, `0600` | The operator's certificate, with `--tls own` |
| `secrets/master_key_passphrase` | uid 10001, `0600` | A random passphrase, or the restored install's |
| `secrets/postgres_password` | uid 999 (postgres), `0600` | A random password |
| `secrets/s3_secret_access_key` | uid 10001, `0600` | With S3 storage |
| `backups/` | uid 10001, `0700` | Backups |
| `compose.override.yaml` | `0644` | This install's ports, and the SeaweedFS services when chosen |

Random secrets are 48 hexadecimal characters, so they are safe in a URL. Without `--restore-passphrase-file`, `init` also makes the master key in the data volume, and prints the passphrase once, telling the operator to keep it apart from backups. `init` never replaces an install. The `setup` service that runs it has no network.

### The Compose file

`deploy/compose.yaml` runs `coldline` and `postgres` (`postgres:18.7`, pinned by digest), with named volumes for their data, and the secrets from `secrets/`. `compose.override.yaml`, which Compose reads by itself, holds what differs between installs. With SeaweedFS it adds the `seaweedfs` service, with an access key that `init` made, and a one-shot `seaweedfs-bucket` service that makes the bucket before the server starts.

The image is `ghcr.io/aaronvegh/coldline-server:main` unless `COLDLINE_IMAGE` names another, so `docker compose pull` follows `main`. Tagged releases arrive with the release process (Phase 1 step 15 and later).

LiveKit is not in the package yet. It arrives with calls, the step that first uses it (spec 6.9 is updated to say so). DNS checks for mail arrive with mail.

### Publishing

- **Registry:** GHCR, as `ghcr.io/aaronvegh/coldline-server`, private while the repository is private. Installs log in with a token that can read packages. When the repository is made public, the package is too.
- **Builds:** `.github/workflows/image.yml` builds the image for amd64 and arm64 on every push to `main`, and pushes it as `main` and `sha-<commit>`. BuildKit attaches an SPDX SBOM and provenance to each platform's image.
- **Signing:** with the project's cosign key. The private key and its password are GitHub secrets; the public key is `deploy/cosign.pub`. The signature covers the image index, so it covers each platform's image, SBOM and provenance. The workflow checks the signature against `deploy/cosign.pub` after it signs. While the repository is private, signatures stay out of Sigstore's public transparency log, because its entries are permanent and would name the image.

### The package test

`crates/coldline-client-core/tests/package.rs` drives `docker compose` with `deploy/compose.yaml`, and a client as the app runs it:

1. `init` with the operator's own certificate, `up`, and `setup`. The client's preview shows the fingerprint that `setup` printed.
2. A device enrols, makes a space, and uploads a file of two parts.
3. The install is upgraded to this commit's image. The device reconnects, finds its data, and writes again.
4. `backup` runs while the server runs.
5. A second install is made with `init --restore-passphrase-file`, and `restore` fills it from the first install's backup.
6. The first install stops, and the second starts on the same port. The device from step 2 reconnects without enrolling again, finds all its data, and writes again.
7. `owner-code` issues a code, and a new device enrols with it. It downloads the file and gets the same bytes.

CI's `package` job runs it on every change to the server, its crates or `deploy/`. It installs the last image published from `main` and upgrades to the commit's own image. Until `main` has published an image, it starts on the commit's own image.

## Why

- **One image, and an entrypoint that drops root early,** keep the running server unprivileged, while the install still works on volumes that start out owned by root.
- **Secrets owned by their readers.** Docker Compose mounts file secrets with the file's own owner and mode. Writing each one owned by the one container that reads it, mode `0600`, is the only way to keep the PostgreSQL password from the server, and the master key's passphrase from PostgreSQL.
- **`prepare-database` refuses a superuser** because row-level security is the second wall between orgs (spec 4.14, 6.3), and a role that bypasses it would remove that wall without a sign.
- **`init` checks before it writes,** so a mistake leaves an empty directory to try again in, not half an install.
- **Private GHCR** is where the code is. A public registry would publish the server before the code is public.
- **No public transparency log for now.** The log exists so that anyone can check a signature. Nobody outside the project can pull the image yet, so the log would add nothing but a permanent public record of a private package. When the repository is made public, signing moves to the log, or to keyless signing, with a decision record.
- **The test uses the package as an operator does,** through `compose.yaml` and the image, so it catches mistakes in the entrypoint, the file owners and the Compose file that tests of the crates cannot.

## Consequences

- Aaron made the cosign key pair on 2026-11-15. He holds the private key and its password, which are also the repository secrets `COSIGN_PRIVATE_KEY` and `COSIGN_PASSWORD`. Claude never holds either. The public key is `deploy/cosign.pub`. A new pair means new secrets and a new `deploy/cosign.pub`, and images signed before then no longer pass the check.
- An install needs a token that can read packages from GHCR, until the repository is public.
- The PostgreSQL password may hold only URL-safe characters. `init` makes it so, and the entrypoint refuses one that is not.
- The server's logs have no colour codes when they are not written to a terminal, so `docker compose logs` reads cleanly.
- A backup's own folder is private (`0700`), so it stays private when it is copied out of `backups/`.
- Phase 1 step 15 deploys this package to the data-centre box, on its own port, 8443, with HTTP-01 forwarded from the web server already on port 80 there (decision 0041).

## Addendum, 2026-11-30: faster image builds, and only when needed

Merging #188, the push relay, kept the Linux CI VM busy for over an hour with one image. Three things made it slow, and each is changed:

- **Every build compiled the whole server.** `docker/setup-buildx-action` made a new builder for each job and removed it at the end, and with it the Dockerfile's Cargo cache mounts. A change to the Rust compiled everything three times: arm64 in `package`, then arm64 and amd64 again in `publish`. Now each CI machine keeps one builder, `coldline-image` (`scripts/ci/image-builder.sh`), so a build compiles only what changed. `scripts/ci/free-disk.sh` leaves that builder running, clears its cache when it has not been used for three days, and clears all of it when the disk runs low.
- **One machine built both platforms.** `publish` now runs once per platform, at the same time: amd64 natively on an x64 runner, which had been idle, and arm64 on the VM, where `package` has just built the same image. Each pushes by digest. A new `manifest` job joins each pair into one image, tags it `main` and `sha-<commit>`, and signs it. The signature still covers the index, and with it each platform's image, SBOM and provenance.
- **Main built an image after every merge,** even one that changed only the app's interface. Main now runs Image only for the same paths as a pull request: those that go into an image, or that build one.

The publish of #188's image then failed at its last step: the converter's signature was refused by GHCR. The runners on a machine share one user, and so one `~/.docker/config.json`. Another job's logout at its end removed the login a minute before the signing. Each image job now keeps its Docker settings, and with them its login, in its own folder (`scripts/ci/job-docker-config.sh`). The builders and Docker's plugins stay shared.

## Addendum, 2026-12-01: cosign is installed by our own script

The publish of the image failed twice on 2026-12-01 at its last job, before signing. `sigstore/cosign-installer` downloads three files from GitHub's release storage on every run, without retrying, and one of those downloads failed. The images had been pushed; only the index and its signature were missing.

`scripts/ci/install-cosign.sh` installs cosign v2.6.5 instead, as `install-cargo-deny.sh` installs cargo-deny. It downloads only the binary for the runner's platform, retrying up to five times, and checks it against the SHA-256 that the release's `cosign_checksums.txt` gives. The cargo-deny script retries in the same way.
