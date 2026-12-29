# 0037: The server gets its own certificates from ACME, and TLS still ends at it

- **Date:** 2026-11-14
- **Status:** Decided. Aaron chose to run on a port of Coldline's own beside Caddy, and left the technical choices to Claude.
- **Spec sections:** 6.9

## Question

Phase 1 step 10's first start sets up TLS: "ACME or the team's own certificate" (spec 6.9). Until now the server either loaded a certificate from files (`builtin`) or sat behind a TLS proxy (`proxy`). The spec does not say:

- whether a proxy such as Caddy should get the certificates, or the server itself;
- which ACME challenge is used, and how that fits a machine where another web server already holds ports 80 and 443;
- where the certificate, its key and the ACME account are kept, and when the certificate is renewed;
- what happens when the authority cannot be reached.

The first real deployment is on a machine where Caddy already serves other sites on ports 80 and 443, for `our-instance.example`.

## Decision

**The server gets and renews its own certificates**, in a third TLS mode, `acme`:

```toml
[tls]
mode = "acme"
domains = ["coldline.example.org"]
contact = ["ops@example.org"]          # optional
challenge = "http-01"                  # or "tls-alpn-01", the default
http_listen = "0.0.0.0:8080"           # only for http-01
state_dir = "/var/lib/coldline/acme"
# directory = "https://acme-v02.api.letsencrypt.org/directory"  (the default)
# directory_ca = "…"                   # trust only this CA for the directory, as for tests
```

- **One certificate covers every domain** in `domains`. Each one is proved with the chosen challenge.
- **TLS-ALPN-01** is answered on the server's own TLS listener, which must be reachable on port 443. A connection that negotiates `acme-tls/1` gets the challenge certificate and is closed after the handshake.
- **HTTP-01** is answered by a small HTTP server on `http_listen`. It serves only `/.well-known/acme-challenge/<token>`, and only while an order is in progress. Port 80 of the domain must reach it, directly or through another web server that forwards that path. This is how a server on a port of its own, beside Caddy, gets a certificate.
- **`state_dir` keeps the account, the certificate and its key**, readable only by the server's user, each written atomically. A restart serves the stored certificate at once, without asking the authority. A changed `directory` makes a new account. A changed `domains` list makes a new order.
- **Renewal is due when a third of the certificate's life is left** (30 days for Let's Encrypt's 90). The server checks at least every 12 hours. A failed order is tried again after a minute, then after twice as long each time, up to 6 hours, while the current certificate keeps being served. *Added 2026-11-19: the wait is kept in `state_dir` as `retry.json` until an order succeeds. A restart, such as an upgrade, no longer starts again at a minute, so a misconfigured install cannot use up the authority's limit on failed validations (Let's Encrypt allows 5 an hour). A stored certificate that cannot be read backs off the same way.*
- **The authority is trusted through the system's root certificates**, or only through `directory_ca` when it is set. The image ships `ca-certificates`.

**The deployment on Aaron's machine** runs Coldline on port 8443 with `challenge = "http-01"`. Caddy keeps ports 80 and 443 for its other sites. A plain site block on port 80 forwards `/.well-known/acme-challenge/*` for Coldline's host to `http_listen`. Clients reach `our-instance.example:8443`. The server ignores the port in the `Host` header when it picks the org, and the client takes the port from the org address.

## Why

- **TLS must end at the server.** Sign-in signatures cover the TLS exporter (decision 0010), which binds each sign-in to its own TLS connection, so a signature cannot be replayed on another one. Behind a TLS-terminating proxy the exporter part is empty, and that protection is lost. A proxy that passes TLS through unopened (Caddy's layer4 module) would keep it, but it is a custom build of Caddy. A port of Coldline's own is simpler, and leaves the other sites as they are.
- **HTTP-01 for a shared machine, TLS-ALPN-01 for a machine of its own.** TLS-ALPN-01 needs nothing but the server's port 443. HTTP-01 needs port 80, which another web server can forward without giving up its own TLS. DNS-01 needs an API at the DNS host, which many do not have (Fastmail, for this deployment), and it would give the server credentials for the whole DNS zone.
- **instant-acme** (Apache-2.0) is a small client that follows RFC 8555 and is in wide use. We give it our own HTTPS client, so trust comes from the operating system's store, which the operator controls, rather than from a root list compiled in. That also keeps the CDLA-licensed root list out of the dependency tree.
- **A third of the life left** is what Let's Encrypt advises. It leaves weeks of retries before an expiry. The 12-hour check catches a clock change or a replaced certificate.

## Consequences

- `builtin` and `proxy` are unchanged. The Compose package's setup offers `acme` (with either challenge) or the team's own certificate. *Added 2026-11-19: `init --tls own` and the server's start check the team's certificate and key together. A key or certificate that spells out its curve's parameters, as LibreSSL (macOS's `openssl`) writes them from `genpkey` and `req -newkey ec`, is refused with the command that makes a key naming its curve. Before, rustls refused it with a bare parse error at the server's start. Rewriting the key would not help, since a certificate made from it spells its public key out too and clients refuse it.*
- Pebble, Let's Encrypt's test authority, runs in the tests in Docker. It validates for real, by connecting back to the server: for TLS-ALPN-01 on the TLS listener, for HTTP-01 on `http_listen`. The tests check that the served certificate is Pebble's and names the domain. They check that the stored files are private. They check that a restarted server serves the stored certificate with the authority gone.
- Unit tests cover the renewal time, the challenge certificate's `acmeIdentifier` extension, trusting the system's roots, and the settings' checks.
- Plan step 15 moves from our CI Mac to the data-centre machine. The DNS record must point at its public address, and Caddy's port-80 block is added then.
