# 0081: Connection limits and bounded logs

- **Date:** 2026-11-19
- **Status:** Decided. Aaron reported the box's server writing about 60 GB of logs and asked that it never happen again. Claude made the technical choices, which Aaron delegates.
- **Spec sections:** 6.2, 6.9

## Question

The server on the box logged `accepting a connection error=Too many open files (os error 24)` thousands of times a second until the disk filled. Three things allowed it:

- **Nothing bounded the connections the server held.** After the TLS handshake, which has a timeout, an HTTP connection that never sent a request, or sat idle between requests, stayed open forever. Internet scanners leave such connections behind, as do clients whose network drops without a goodbye. Each one holds a file descriptor, and Docker's default soft limit is 1,024.
- **The accept loop logged every failure and retried at once.** When descriptors ran out, every accept failed immediately, so the loop spun.
- **Docker kept the container's logs without limit.** Its default `json-file` driver never rotates.

The spec says nothing about connection limits or logs.

## Decision

- **A connection that sends no request, or sits idle between requests, is closed after `header_timeout_secs`** (30 s by default, from 1 to 300). This is hyper's header-read timeout, which runs from when the connection starts waiting for a request. A WebSocket is unaffected after its upgrade: its pings close it if its peer goes (5.5).
- **TCP keepalive** probes a silent peer after 60 s, every 15 s, so a connection whose other end vanished is closed by the kernel.
- **At most `max_connections` are open at once** (10,000 by default). Beyond that, the server stops accepting. New connections wait in the kernel's queue until one closes, and the log says so at most once a minute. The server never takes on more connections than it has descriptors for.
- **A failed accept pauses the loop,** for 10 ms at first, doubling up to 1 s. **A run of failures is logged once a minute,** with how many failures went unlogged. When accepting works again, the log says so once.
- **The Compose file bounds each container's logs.** It uses Docker's `local` driver: compressed files of at most 10 MB, five per container. It gives the server 65,536 file descriptors, room for `max_connections` and its own files.

## Why

- **Timeouts close what scanners and dropped clients leave behind.** That is the leak itself, and hyper's own timer closes such connections without extra code in the server.
- **A cap with back-pressure, not refusal,** keeps a burst from failing clients that would be served a moment later. The kernel's queue already does the waiting.
- **Pausing and summarising** keep any future failure visible in the logs without letting it fill the disk.
- **Bounded logs belong in the deployment** whatever the server does. Postgres, or a future bug, could flood them too.

## Consequences

- **`coldline-server`:**
  - Two settings: `max_connections` (`COLDLINE_MAX_CONNECTIONS`) and `header_timeout_secs` (`COLDLINE_HEADER_TIMEOUT_SECS`).
  - The accept loop's back-off, the connection cap, TCP keepalive (`socket2`) and hyper's header timeout.
- **`deploy/compose.yaml`:** log rotation for both services, and `ulimits.nofile` for the server. An install changes only when its `compose.yaml` is replaced, so the README's Upgrade section says to copy over a new one when a release changes it.
- **Tests:** `tests/connections.rs` checks that a silent connection and an idle one are closed, and that beyond the limit a connection waits until another closes, then is served. A unit test in `net.rs` covers the back-off and the once-a-minute logging.
- Spec 6.2 records it.
