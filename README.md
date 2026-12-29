# Scribant

Scribant is a secure, self-contained workspace for small software teams: chat, mail, files and documents, calls, projects, and the team's own apps built with the SDK, with an integrated assistant. Native apps for Apple platforms first; hosted or self-hosted with Docker. Open source under the AGPL.

**Status:** Phase 4, polish and self-hosting. Our own team works in it every day.

- [Specification](docs/spec.md): what Scribant is and how it works. The master copy.
- [Decisions](docs/decisions/): one record per decision made during development.
- [Design references](docs/design/): mockups of the shell and the apps.

## Layout

| Path | What it is |
| --- | --- |
| `crates/` | Rust: the server, the CLI, the client core and the libraries they share |
| `apps/mac/` | The native app: one Swift package for the Mac, the iPhone and the iPad, and the Mac's app |
| `apps/ios/` | The iPhone and iPad app, on the package in `apps/mac` |
| `apps/client/` | The earlier app, a React UI in a Tauri shell, frozen; its editor draws a document's page in the native apps |
| `packages/` | TypeScript: design tokens, the component library, and the typed bridge to Rust, for the earlier app |
| `deploy/` | Docker packaging, and how to run a server |
| `scripts/` | Checks, builds and releases |
| `docs/` | Spec, decisions and design references |

## Building

Requires Rust 1.98 (pinned in `rust-toolchain.toml`), Node 22 and pnpm 10.

```sh
cargo build --workspace
cargo test --workspace
pnpm install
pnpm typecheck
```

## Running a server

The server needs PostgreSQL 18, a database owned by an ordinary role (not a superuser), and a configuration file such as:

```toml
database_url = "postgres://scribant:…@db/scribant"
master_key_file = "/etc/scribant/master.key"
master_key_passphrase_file = "/run/secrets/master_key_passphrase" # kept apart from the key
files_dir = "/var/lib/scribant/files"   # encrypted file content, or a [files_s3] bucket (decision 0038)
search_dir = "/var/lib/scribant/search" # search indexes; can be deleted and rebuilt
[tls]
mode = "builtin"          # or "proxy" behind a TLS proxy, or "acme" (below)
cert = "/etc/scribant/cert.pem"
key = "/etc/scribant/key.pem"
```

For certificates from Let's Encrypt, the `[tls]` table is instead (decision 0037):

```toml
[tls]
mode = "acme"
domains = ["scribant.example.org"]
contact = ["ops@example.org"]
challenge = "tls-alpn-01"           # needs the server on port 443; or "http-01" with:
# http_listen = "0.0.0.0:8080"      # where port 80's /.well-known/acme-challenge/ reaches
state_dir = "/var/lib/scribant/acme"
```

Then, once:

```sh
SCRIBANT_ADMIN_DATABASE_URL=postgres://postgres:…@db/scribant scribant install-audit --role scribant
scribant master-key create /etc/scribant/master.key --passphrase-file /run/secrets/master_key_passphrase
scribant setup --config server.toml --host scribant.example.org --org-name "Example" --owner-name "Ada"
```

`setup` prints the first Owner's enrolment code and the org key's fingerprint. Start the server with `scribant-server --config server.toml`. Any setting can be overridden by a `SCRIBANT_*` variable, such as `SCRIBANT_LISTEN` (decision 0010).

### Backups

```sh
SCRIBANT_ADMIN_DATABASE_URL=postgres://postgres:…@db/scribant scribant backup --config server.toml --to /backups
SCRIBANT_ADMIN_DATABASE_URL=postgres://postgres:…@db/scribant scribant restore --config server.toml --from /backups
```

A backup holds the database, file content and the locked master key, all sealed: it opens only with the master key's passphrase, which it never holds. `--to-s3` and `--from-s3` use a `[backup_s3]` bucket instead. A restore goes into an empty database and empty file storage only, after checking everything it can (decision 0039).

## Licence

AGPL-3.0-or-later. See [LICENSE](LICENSE).
