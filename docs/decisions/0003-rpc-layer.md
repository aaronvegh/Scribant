# 0003: RPC layer (Spike 4)

- **Date:** 2026-11-12
- **Status:** Decided
- **Spec sections:** 5.1, 5.3, 5.5, 6.1, 6.2

## Question

Is `capnp-rpc` in Rust solid enough to be the only client–server protocol? If not, the plan's fallback is Cap'n Proto messages with our own small request–response framing.

## Decision

**Spike 4 passed. Use `capnp-rpc`, as spec 5.5 describes.** Carry it over a `VatNetwork` of our own built on WebSocket binary frames, not on `capnp_rpc::twoparty`. The fallback is not needed.

## Why

Every condition in the plan's test passed. The evidence is in `spikes/4-capnp-websocket`. Versions: `capnp-rpc` 0.27.5, axum 0.8.9, nginx 1.27.

| Condition | Result |
| --- | --- |
| Calls flow over a WebSocket through a reverse proxy | Pass. Sign-in, calls and a 900 KiB message go through nginx in Docker. Pings keep idle connections open past nginx's idle timeout |
| A dropped connection resumes from its cursor | Pass. About 1,600 events written during five drops (cut and silent) and two nginx restarts. The client ends identical to the server, with no gaps |
| Revoking a device drops its capabilities at once | Pass. The held session refuses calls, the client is told and disconnected in under 1 ms, and the next sign-in is refused. Other devices are unaffected |
| A malformed message cannot crash the server (fuzzed) | Pass. Six kinds of hostile frame each close only their own connection. Fuzzing ran 1.36 million single-frame inputs and about 8 million whole-connection inputs, as a stranger and as an enrolled device, with no crash, out-of-memory error or timeout |

## Consequences

- **`coldline-proto` owns the transport.** It holds the frame-based `VatNetwork`: one packed message per binary frame, at most 1 MiB per frame and 8 MiB unpacked, and exactly one message per frame. It sends a queued message at `send()`, not when polled, because the RPC layer may drop the promise. The spike's `src/wire.rs` is the reference, rewritten to product standards.
- **The server runs RPC on a pool of single-threaded runtimes.** `RpcSystem` is not `Send`, so each connection lives on one worker thread with a `LocalSet`. Org-wide state, the database pool and event fan-out must be `Send + Sync` and shared across workers. This shapes `coldline-server` at step 5.
- **Fuzzing is continuous, not one-off.** `capnp-rpc` has fixed a steady run of panics on unusual input across recent releases. The product keeps both fuzz targets (frame decoding, and a whole connection both before and after authentication), runs them in CI on every change to the Rust they fuzz ([0023](0023-fuzzing-when-rust-changes.md)), and re-fuzzes on every `capnp-rpc` upgrade. Each connection runs as its own task, so a panic ends one connection, not the server.
- **Ordinary calls still need limits.** Streaming calls get flow control from `capnp-rpc`; ordinary calls do not, and the outgoing queue is unbounded. Spec 6.2's limit on calls in flight per session is required, not optional.
- **The ping interval must stay below proxy idle timeouts.** Spec 5.5's 30 s is under nginx's 60 s default. The self-hosting guide (Phase 1) must say so. With 30 s pings, a silent connection is noticed in about 60 s.
- **Not covered by this spike:** TLS and the TLS exporter binding (spec 5.3), Secure Enclave keys (step 6), and many orgs per instance. These are tested at steps 5 and 6.
- The spec needs no change. Section 12 gets a row for this decision.
