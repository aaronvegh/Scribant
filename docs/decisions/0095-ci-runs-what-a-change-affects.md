# 0095: CI runs what a change affects, and the whole suite after each merge

- **Date:** 2026-11-20
- **Status:** Decided by Aaron, from Claude's proposal.
- **Spec sections:** 9.2
- **Changes:** 0002, 0051, [0082](0082-keeping-build-output-small.md)

## Question

Every pull request waited 23 to 30 minutes for CI, and the run on `main` after its squash merge repeated all of it. Most of that was work the change could not affect, or jobs waiting for a runner. How should CI run so it stops holding the work up, without letting faults through?

## Decision

**A pull request runs only the jobs its changes can affect.** `scripts/ci/changed-areas.sh` sorts each changed path into an area:

| Area | Paths | Jobs |
| --- | --- | --- |
| Rust | `crates/`, `apps/client/src-tauri/`, `deploy/`, `third_party/`, the Cargo files and the Rust scripts | Rust (Linux), Rust (macOS), Cap'n Proto schemas |
| Component library | `packages/`, the root `package.json`, pnpm's files, `tsconfig.base.json` | TypeScript, Stories |
| App and TypeScript scripts | the rest of `apps/client/`, the string, CSS, token, licence and release scripts | TypeScript |
| Dependencies | any `Cargo.toml`, `Cargo.lock`, `deny.toml`, any `package.json`, `pnpm-lock.yaml` | Licences and advisories, as well |
| None | `docs/`, `spikes/` | none |

A path in no area, the workflows and `scripts/ci/` run everything. A change to Rust's commands also changes `@coldline/bridge` in `packages/`, so it runs the stories too.

**The whole suite runs on `main` after every merge, and every night at 07:00 UTC.** (Changed 2026-12-01: after a merge, `main` runs by area; see the addendum.) A push to `main` runs everything unless only docs changed. The nightly run catches new advisories, a bad cache and flaky tests outside anyone's pull request. A manual run, and anything uncertain such as a new branch, also run everything.

**A red `main` is fixed before anything else.** A fault that only appears across areas is found by `main`'s run within the hour, instead of before the merge.

**Open pull requests are rebased only when they conflict,** not after every merge to start CI again. The run on `main` catches what two merged pull requests do together.

**The Linux tests run faster:**

- `scripts/ci/test-parallel.sh` builds every test binary, then runs three at a time, each whole, in its package's folder, as `cargo test` does. The binaries' shared PostgreSQL containers still work. The doctests run after them. cargo-nextest was not chosen: it runs each test in its own process, which would start a PostgreSQL container for each test.
- Each Linux runner keeps its build output between jobs in `/home/runner/target/<runner>`, outside the checkout. The checkout's clean had removed `target/` at the start of every job, so every job restored dependencies from the cache (46 s) and rebuilt the whole workspace (about 4 minutes). rust-cache is no longer used in that job. `scripts/prune-target.sh` follows `CARGO_TARGET_DIR`, so the three-day prune of decision 0082 still applies.

**The flaky emoji stories wait for their data.** The picker loads its emoji data on first use, which took more than the default second on a busy runner and turned `main` red. The picker's own stories had waited five seconds, and one of them failed on the mockups pull request after 19. Every story that opens the picker now waits up to 30 seconds for the data, within the test's 60.

## Why

Measured on 2026-11-20, from the runs of `fix/enrol-refused` and `main`:

- The Linux Rust job took 14 minutes: about 4 to build the tests and 9 to run them.
- The 111 test binaries ran one after another. The slowest were `fixtures` (165 s), `permissions` (39 s) and `access_model` (37 s). Most binaries spend their time waiting on PostgreSQL, not on the processor.
- Jobs queued for runners: the Linux Rust job started 9 minutes late, and the stories 14 minutes late.
- The mockups pull request changed only `packages/ui` and `docs/`, and still built and tested all of the Rust on two machines.

Our CI Mac has 16 GiB of memory, and the VM already has half of it (0051), so more runners would not fit. Running less, and running it in parallel, is what is left.

## Consequences

- A pull request that changes only the UI takes about 3 minutes, and one that changes only Rust no longer waits for the stories.
- CLAUDE.md's rule 6 says that a pull request merges with its affected checks green, and that `main` is fixed first when it goes red.
- Spec 9.2: the stories run on every change to the component library, and on `main` every night.
- GitHub Pro is not needed: GitHub cannot require checks on this private repository either way, so the rule is kept by us.
- Three test binaries at a time use more of the VM's memory. If the out-of-memory killer returns (0051), the number of jobs given to `test-parallel.sh` comes down to 2.
- **Changed 2026-11-20: the kept build output filled the VM's 80 GiB disk** within a few hours, and a full disk killed both runners' jobs on #125. `scripts/ci/free-disk.sh` now runs first in the Linux Rust job and the image job:
  - It clears what is old: build output untouched for three days, containers, dangling images, and Docker build cache older than a day.
  - When less than 25 GiB is still free, it also removes the runner's whole kept build output and unused images.
  - The image job had never cleared anything.
  - CI also builds with `CARGO_INCREMENTAL=0`, since incremental records roughly double the build output and do not help CI's builds.
- **Changed 2026-11-20, again: tests' temporary files had filled /tmp with 23 GiB.** Clearing the build output then left too little room for a full build, which failed part-way on main and on #125. Now:
  - The Rust and image jobs set `TMPDIR` to the runner's own temporary folder, which the runner empties after each job.
  - `free-disk.sh` removes what the runner left in /tmp more than a day ago.
- **The tests' waits are 60 seconds,** up from 15 and 20, in the client core, events and server tests. Each wait ends as soon as what it waits for happens, so a passing test is no slower. A client-core test timed out at 20 seconds while three test binaries ran beside the other runner's full build.
- **Stories wait up to ten seconds** in any `find…` or `waitFor`, up from Testing Library's one second, set once in `.storybook/vitest.setup.ts`. The stories share the VM with a Rust build, and three of them failed on waits that were too short: Reaction Picker, the emoji picker, and the tooltip on hover, whose delay is 700 ms.
- **A failure is retried once in CI before it fails the run.** Aaron asked for CI to stop holding the work up, and failures that passed everywhere else had kept doing so, one after another.
  - A story that fails is tried again (Vitest's `retry`). A test binary that fails is run again on its own by `test-parallel.sh`, which reports one that then passes as flaky, with a warning naming it.
  - A failure that repeats still fails the run, and locally a failure is always final. Flaky tests are still fixed: the warnings name them.

## Addendum, 2026-12-01: main after a merge runs by area too

Aaron chose this. After a merge, `main` now runs only the jobs the merge affects, as its pull request did. The whole suite runs every night at 07:00 UTC, and on a manual run or anything uncertain, as before. Each merge had run every job again on the one Mac runner. That is about 30 to 45 minutes of Rust (macOS), TypeScript and the iOS test, and it held up the TestFlight build the merge also starts, and the next pull request's Mac jobs. The cost: a fault that appears only across areas is found by the night's run, within a day, not within the hour. A red `main` is still fixed before anything else. The iOS test still runs on `main` after every merge that changes the app's Rust or TypeScript, as that is its only run before TestFlight (decision 0140).

**Actions storage, the same day.** GitHub warned that the account's 500 MB of Actions storage for the month was used up. It held 1.8 GB of artifacts, 1.76 GB of them the Mac release's disk image, 11 MB from every merge, kept for 14 days, although each published build is on the updates server already. A release now keeps its disk image as an artifact only when it publishes nothing, for one day. The image builds no longer upload a build record for 90 days. The story diffs are kept for 7 days and the fuzzers' crashes for 14, where they had GitHub's default of 90.
