# Scribant's copy of yrs

This is [`yrs`](https://github.com/y-crdt/y-crdt) 0.28.2, the newest release, with fixes that no
release has yet. Decision [0118](../../docs/decisions/0118-a-patched-copy-of-yrs.md) says why we
carry it. The workspace and the document fuzz target depend on it by path, so every build of
`scribant-docs` uses it: the server, the client core, the CLI and every fuzz crate.

## What it holds

`src/` is upstream's `yrs/src/` at commit `31786ca1832fc06a466455f69162dd8e171ec7b3`, the head of
pull request [#787](https://github.com/y-crdt/y-crdt/pull/787) when it was copied on 2026-11-24.
That is:

| Upstream | What |
|---|---|
| `1c77e8b4`, release v0.28.2 | The release as published to crates.io. |
| `7891c79`, `463a71f` (merged as #780) | Pending updates applied out of order were never integrated. On upstream's `main`, in no release. |
| `cb12030`, `31786ca` (#787, **open**) | Hardening against malformed updates. It stops `BlockStore::push` freeing an item the document still links to (a read of freed memory), refuses clocks that overflow, and bounds what a count can reserve. |

Then three changes of ours, each marked `Scribant` in the source:

| File | What |
|---|---|
| `src/lib.rs` | `#![allow(warnings, …)]`. Our builds make warnings errors, and a dependency by path is not exempt as one from crates.io is. |
| `src/block_iter.rs`, `BlockIter::slice` | An item that gives nothing more is done. A string among an array's values is counted in UTF-16 units and read in characters, so a string with a character past U+FFFF never reached its counted length and the loop never ended. Not in upstream's `main` since its rewrite of 2026-12-22 (checked at `d2a982d`). |
| `src/block.rs`, `ItemContent::decode` | A subdocument in an update is refused. Integrating one puts a strong reference to the parent document in an item the parent owns, so neither is ever freed: each time such a document is opened, all of it stays in memory. The release does the same, through its public API too. Scribant's documents hold no subdocuments. Not in upstream's `main` since its rewrite of 2026-12-22 (checked at `d2a982d`). |

`Cargo.toml` is ours: upstream's, without the benchmarks. `LICENSE` and `README.md` are
upstream's. The source is not formatted or linted by us, so that a comparison with upstream
shows only the fixes.

## Checking it

- Our fuzz target is the judge: `scripts/fuzz.sh`, or the `update` target in
  `crates/scribant-docs/fuzz` alone. The inputs that found each fault are seeds there.
- Upstream's own tests run from this directory with `cargo test --lib`. The tests that read
  upstream's `assets/` directory (editing traces and data sets) fail here, because we do not
  carry those files. So do the three `doc::test::subdoc…` tests, which send a subdocument from
  one document to another: our copy refuses it.

## When upstream moves

The next release, 0.30, has a new API (upstream's `yrs/MIGRATION.md`), so going back to a
release means moving `scribant-docs` and everything that uses `yrs` to it.

The `Upstream` workflow (`.github/workflows/upstream.yml`) fails when `yrs` has a new release,
or when #787 is merged or closed. Then:

1. If a release holds everything in the first table, change `yrs` in the workspace's
   `Cargo.toml` and in `crates/scribant-docs/fuzz/Cargo.toml` back to that version, and fuzz the
   document target for at least thirty minutes.
2. If it runs clean, and the tests `a_wide_character_among_an_arrays_values_does_not_hang` and
   `a_subdocument_is_refused` pass, delete this directory and its entry in the workspace's
   `exclude`. If either fails or hangs, keep the copy, rebuilt on the new release with the fix it
   still needs. Run the fuzzer on Linux: the sanitizer finds leaks only there.
3. If the release does not hold everything, rebuild the copy on it: upstream's `yrs/src` at the
   release, then what is still missing.
4. Either way, change the release and the pull requests the workflow watches, and this file.
