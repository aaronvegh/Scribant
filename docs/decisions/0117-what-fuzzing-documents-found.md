# 0117: What fuzzing documents found

- **Date:** 2026-11-24
- **Status:** Decided by Claude, as delegated. The last section was open; Aaron answered it on 2026-11-24, and [0118](0118-a-patched-copy-of-yrs.md) records the answer.
- **Spec sections:** 5.8, 6.1, 10.5
- **Adds to:** [0107](0107-document-sessions-and-storage.md), [0034](0034-fuzzing-weekly.md)

## Question

Phase 2's gate review read the weekly fuzz run of 2026-11-23. It was the first weekly run with the document target (`crates/coldline-docs/fuzz`, `update`), and it failed on it after seconds. Because `scripts/fuzz.sh` stopped at the first failure, the sixteen targets after it were not run that week: the file service, the converter, Markdown and DOCX import, the server's connection and routes, and the whole mail gateway.

Running the target by hand after each fix found four separate things. All are reached with a few bytes sent as a document update, a state vector or a version's snapshot. Any enrolled member can send them, to a document of their own in My files if nowhere else.

1. **A count that claims thousands of millions of entries.** `yrs` reserves room for the entries a count claims before it reads them. It reserves fallibly, so a claim the machine cannot meet is a decoding error. A claim it can meet is granted, and a hash table that large has a control byte written for each slot at once: real memory, from five bytes of input.
2. **A panic in `yrs`, then a second one, ends the process.** `coldline-docs` catches a panic in `yrs` and turns it into an error (0107). But a `yrs` transaction commits as it is dropped. When applying an update panicked, the transaction was dropped while that panic unwound, the commit panicked on the half-changed document, and a panic during another's unwinding aborts whatever has caught the first. **One 90-byte update stopped the server.**
3. **The fuzzer treated every caught panic as a fault.** Its hook aborts at any panic, so it could not tell a panic `coldline-docs` contains from one it does not, and it stopped at `yrs`'s debug assertions, which the server as shipped does not have.
4. **`yrs` reads memory it has freed.** Applying some updates, `TransactionMut::integrate_item` reads an item after the block store has freed it. This is in `yrs` 0.28.2, the newest release, in code that `unsafe` pointers run through. It is found within seconds, by more than one route.

## Decision

### Counts are checked before `yrs` reads them

Every entry takes at least one byte, so a count greater than the bytes after it is never genuine. `coldline-docs` now reads the counts that can be found without decoding blocks, exactly as `yrs` reads them, and refuses such a claim as malformed before `yrs` sees it (`counts.rs`):

- a state vector's entries;
- a snapshot's, after its delete set;
- an update's clients, and its first client's blocks.

The counts after that lie past blocks, which only `yrs` can read. Those reservations stay fallible, and the fuzzer's limit on memory in use watches them.

### A write transaction is dropped under a guard of its own

Every write to a document goes through one function, `writing`. It keeps the transaction clear of the first panic's unwinding and drops it afterwards, inside a second guard. Either panic gives `DocError::Failed`, and the document refuses everything after, as before. A test holds the update that stopped the server: without the change it aborts the test run.

### The fuzz target holds the crate to its contract

- **A panic that `coldline-docs` catches is not a fault.** The target takes the fuzzer's hook away. A panic that nothing catches still ends the run, because the harness aborts on one. What the sanitizer sees after a caught panic is still checked, such as the half-changed document being dropped.
- **It is built as it ships** (`cargo fuzz run -O`), without debug assertions, so it explores what the server would do.
- **A refused reservation gives null,** as it does outside the sanitizer, and one large request is not itself a fault. Memory that is used still is.
- The four inputs that are not memory faults are kept as seeds.

Only this target changes. The others keep the stricter defaults.

### One failure no longer hides the targets after it

`scripts/fuzz.sh` runs every target, and fails at the end naming those that failed.

## Still open: `yrs` reads freed memory

*Closed by [0118](0118-a-patched-copy-of-yrs.md): we carry a patched copy. What follows is as it stood when this was written.*

The fourth finding is not fixed, and the weekly run will stay red on this target until it is. This is deliberate: it is a real fault.

**What it means.** A member's device can make the server, or another member's app that opens the document, read freed memory. At best that is a crash. It may be worse. The perimeter is closed (spec 2.4), so this needs an enrolled device: a member acting against their own team, or a stolen device not yet revoked.

**What was tried.** Our documents never collect what is deleted (0108), so an update that holds collected blocks is never genuine, and refusing those stopped the first input. The fuzzer found the same fault by another route in two seconds: `yrs` collects an item itself when the item's parent cannot be found. Checks in front of `yrs` cannot close this. The change was taken out again, since it restricted updates without making them safe.

**The ways forward,** for Aaron to choose between:

1. **Report it to `yrs`'s maintainers, privately,** with the inputs, and take their fix. The inputs are in `crates/coldline-docs/fuzz/artifacts/update/` in the checkout on Aaron's Mac, which git ignores. This should happen whatever else does.
2. **Carry our own fix,** as a patched copy of `yrs` in the repository, until theirs is released. The fault is in the heart of the merge, so each fix needs the fuzzer's agreement, and there may be several.
3. **Merge documents outside the server's process,** in a sandbox like the preview converter's (0110). That protects the server's keys and other orgs' data from whatever `yrs` does. It does not protect the apps, which merge the same updates.
4. **Another library.** `y-octo` reads the same format. That is a spike of its own.

Claude's recommendation is 1 now, then 2 with the fuzzer as the judge, and 3 only if 2 does not converge.

## Consequences

- Spec 6.1's row for `coldline-docs` and spec 10.5 say what is checked and how the target is run.
- The server changes: our instance needs the new image once this is merged.
- The Mac app's core has the same fixes, in the next Nightly.
- After the merge, the fuzz workflow is run by hand on `main`, so the sixteen targets that were skipped are fuzzed.
