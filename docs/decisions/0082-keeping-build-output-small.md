# 0082: Keeping build output small

- **Date:** 2026-11-19
- **Status:** Decided. Aaron found 533 GB of build output in `target` on his Mac. The Linux CI runner's disk filled the same way and failed two runs. Claude made the technical choices, which Aaron delegates.
- **Spec sections:** none; this is how the repository is built.
- **Changes:** 0051

## Question

Cargo never deletes what an older build left in `target`. Each change of dependencies, features or flags leaves another copy of whatever it rebuilt. Two things made this worse:

- **Full debug info.** It made each test binary about 130 MB, plus about 90 MB of object files. On macOS the object files stay in `target/debug/deps` beside the binary, because they hold its debug info. The Mac's `target/debug/deps` held 1.2 million files and 344 GB, and `incremental` another 154 GB.
- **No pruning.** The Linux runner's VM keeps its build output and Docker's leftovers between jobs (decision 0051). Pruning it was left to Aaron by hand, so the disk filled: "Free space left: 54 MB", then a test could not start its PostgreSQL container.

## Decision

- **Debug builds keep line tables, not full debug info.** Dependencies keep none. Panics and backtraces still name files and lines in Coldline's code. A debugger session can ask for full debug info with `CARGO_PROFILE_DEV_DEBUG=full`. CI's Linux job already built this way through an environment variable; it is now the workspace's profile, for everyone.
- **`scripts/prune-target.sh [days]`** deletes build output that no build has touched in that many days (14 by default). Whatever a later build needs is rebuilt. `scripts/prune-target.sh --all` clears everything, as `cargo clean` does, along with the spikes' targets.
- **The Linux CI job frees its disk first.** It prunes build output older than three days. It removes stopped containers older than an hour, dangling images, and unused anonymous volumes, which each PostgreSQL test container leaves. Running containers, such as the other runner's, are never touched.

## Why

- **Line tables carry what is actually used:** where a panic happened. Full debug info served a debugger nobody runs on test binaries, at several times the size.
- **Pruning by age keeps what current work uses.** Whatever is older is the leftover of builds nobody will repeat, and is rebuilt if they are.
- **A runner that cleans up after itself** fails no PR for its disk, and needs nobody to remember.

## Consequences

- `Cargo.toml` has a `[profile.dev]`. CI's `CARGO_PROFILE_DEV_DEBUG` is gone.
- `scripts/prune-target.sh` is new. `ci.yml`'s Linux job gains "Free the runner's disk".
- Decision 0051's "Aaron prunes them when the disk fills" is replaced by the job's own pruning.
