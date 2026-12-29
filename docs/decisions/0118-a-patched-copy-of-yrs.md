# 0118: A patched copy of yrs

- **Date:** 2026-11-24
- **Status:** Decided by Aaron
- **Spec sections:** 5.8, 6.1, 10.5
- **Closes the open part of:** [0117](0117-what-fuzzing-documents-found.md)

## Question

`yrs` 0.28.2, the newest release, reads memory it has freed when it applies some updates (0117). Any enrolled member's device can send such an update, and both the server and every app that opens the document merge it. Checks in front of `yrs` cannot close it. What do we do until a release does?

## Decision

**Coldline builds its own copy of `yrs`, in `third_party/yrs`, until a release holds the fixes.** Aaron chose this on 2026-11-24, as the first step of Phase 3.

- **What the copy holds.** Release 0.28.2, a fix already on upstream's `main`, and the changes of upstream pull request [#787](https://github.com/y-crdt/y-crdt/pull/787), which is open. Then one fix of ours, below. `third_party/yrs/UPSTREAM.md` lists each by commit.
- **How it is used.** The workspace names `yrs` by path, so every crate that builds documents gets the copy: the server, the client core, the CLI and every fuzz crate. Nothing can pick up the release by accident.
- **Upstream's source stays upstream's.** It is not formatted or linted by us, so that a comparison shows only the fixes.
- **A weekly check watches upstream** (`.github/workflows/upstream.yml`). It fails when `yrs` has a new release, or when #787 is merged or closed. `UPSTREAM.md` says what to do then: go back to a release once one passes our fuzzer, and delete the copy.

## Why

**The fault was already known upstream.** #787 was opened on 2026-11-23, the day our weekly run first failed. It names the cause we found: when a block's clock does not follow the client's last block, `BlockStore::push` assumes it replaces a placeholder for content not yet arrived, and overwrites whatever is there. A crafted update puts a live item there. The item is freed while its neighbours still point to it. #787 reaches this by clocks that overflow; our inputs reach it through blocks marked as collected. Its fix is general: integration skips blocks that overlap what the document holds, and `push` refuses to replace anything but a placeholder.

**Upstream is active but its queue is long,** so waiting for a release is not a plan. The maintainers released 0.28.2 on 2026-11-19; more than twenty pull requests are open, some for months.

**The fuzzer is the judge,** as 0117 said it must be:

- Both inputs that read freed memory on 0.28.2 pass on the copy, with the three others from 0117.
- Fuzzing the copy found one more fault, in code #787 does not touch. An array's values can include a string; `yrs` counted it in UTF-16 units and read it in characters. A string with a character past U+FFFF never reached its counted length, and `BlockIter::slice` looped for ever. 52 bytes from a member tied up whatever read the document's text. **Our copy treats an item that gives nothing more as done.** Reading such a document then fails with an error, which `coldline-docs` already handles. A test holds the input; without the fix it does not end.
- With that fix, thirty minutes of the document target on Aaron's Mac ran 14.7 million inputs and found nothing. On 0.28.2 the freed memory is found in seconds.
- Upstream's own tests pass on the copy, the ones that need upstream's data files included (run in upstream's checkout with our fix).

**The other ways forward in 0117 were not needed.** A sandbox for merging (its third) would protect the server and not the apps. Another library (its fourth) is a spike. Both stay available if the copy stops being enough.

## Consequences

- The weekly fuzz run is expected to be green again on the document target. If it finds more in `yrs`, the fix goes in the copy and in `UPSTREAM.md`.
- **The fuzz script gives an input a minute.** libFuzzer's own limit is twenty, which is longer than a weekly run gives a target, so a loop that never ends was reported only by chance.
- The inputs that read freed memory are now seeds in the repository, since the build they are tested against has the fix. An instance that has not taken this change is still open to them: ours needs the new image once this is merged, and the apps the next Nightly.
- Our fix to `BlockIter::slice` is not upstream. Upstream's `main` no longer needs it, since its rewrite of 2026-12-22, so Aaron decided on 2026-12-28 not to report it.
- A member can still write a document that then cannot be read (the array above). That harms a document they could already delete, and nobody else's.
- Spec 6.1 and 10.5 say this.
