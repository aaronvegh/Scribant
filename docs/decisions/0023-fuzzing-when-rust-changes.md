# 0023: Fuzzing runs when the Rust it fuzzes changes

- **Date:** 2026-11-13
- **Status:** Replaced by [0034](0034-fuzzing-weekly.md)
- **Spec sections:** 2.8, 10.5

## Question

Decisions 0003 and 0010 have CI fuzz every target on every change. CI's change filter skips only changes that are entirely under `docs/` and `spikes/`, so a change to the React components fuzzed the server too. Should the Fuzzing job run for changes that cannot affect what it fuzzes?

## Decision

The Fuzzing job runs when a change touches anything its targets are built from:

- `crates/` (the fuzzed crates, their dependencies in the workspace, the Cap'n Proto schemas, and the fuzz crates themselves);
- `Cargo.toml` and `Cargo.lock`;
- `third_party/` (crates patched into the workspace);
- `rust-toolchain.toml`;
- `scripts/fuzz.sh`;
- `.github/workflows/ci.yml`.

Otherwise it is skipped, and a skipped job counts as passed for a required check. As before, anything CI cannot be sure about (a new branch, a force push, a manual run) runs everything. Every push to `main` that touches these paths fuzzes again.

The rest of 0003 holds: both targets are kept, and fuzzing runs again for longer after every `capnp` or `capnp-rpc` upgrade (which changes `Cargo.lock`, so CI fuzzes it too).

## Why

- The targets fuzz Rust only: the object model's parsers, the protocol's frame and object decoding, and a whole server connection. A change outside the paths above cannot change the code under test, so fuzzing it again finds nothing new.
- The job is the slowest in CI. It installs nightly Rust, builds `cargo-fuzz` from source and runs five targets for two minutes each. On PR 7, which changed the component library and docs, it took 24 minutes, against 7 for the next slowest job.
- `apps/client/src-tauri` is in the workspace but no fuzz target depends on it. A change to it that also changes `Cargo.lock` still fuzzes.

## Consequences

- Changes to the UI, the TypeScript packages and the client app finish CI much sooner.
- A new fuzz target outside `crates/` would need its path added to the filter. The comment on CI's `changes` job says what the filter covers.
- 0003 and 0010 now point here for when CI fuzzes.
