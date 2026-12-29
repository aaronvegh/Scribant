# 0122: Subdocuments are refused

- **Date:** 2026-11-25
- **Status:** Decided by Claude, as delegated.
- **Spec sections:** 5.8, 6.1, 10.5
- **Adds to:** [0118](0118-a-patched-copy-of-yrs.md)

## Question

The first run of every fuzz target on CI with our copy of `yrs` (run 45530124525, by hand, 2026-11-25) passed 23 targets and failed the document target. A 34-byte update made the process leak about 6 KB. The hour by hand on Aaron's Mac (0118) could not have found it: the sanitizer finds leaks on Linux only. What is leaking, and what do we do?

## What it is

The update puts a **subdocument** in the document: a whole `yrs` document held as a value in another. When `yrs` integrates one, it stores a strong reference to the parent document inside the subdocument's item, and the parent owns that item. Each keeps the other alive, so neither is ever freed.

- **It is upstream's own.** Release 0.28.2 leaks the same bytes for the same input, and its public API leaks with no update at all (insert a new document into a map, drop everything). Neither #787 nor our earlier fix is involved.
- **It is paid each time the document is loaded,** not for each update. Applying the input a hundred times to one document leaks what one does; loading a hundred documents leaks a hundred times as much, and what leaks is the whole document, whatever its size.
- **Any member can write one,** to a document of their own if nowhere else. The server loads a document to merge an update, to make a snapshot and to index it, and each app loads it when it is opened. So a member could make the server's memory grow until it stops. Nothing is read or written that should not be.

## Decision

**Our copy of `yrs` refuses a subdocument as it decodes an update.** `ItemContent::decode` gives an error for one, so `coldline-docs` reports the update as malformed, as it does any other it cannot read, and the document is unchanged.

- **Coldline's documents hold no subdocuments.** The editor's schema has none and nothing in the client core makes one, so nothing we write is refused.
- **The reference was not made weak.** The subdocument keeps a raw pointer to its item in the parent, and the strong reference is what keeps that pointer good. Loosening it would trade a leak for a read of freed memory.
- A test holds the input (`a_subdocument_is_refused`), and it is a seed of the fuzz target. On Linux, seven minutes of the target with the leak check on ran 3.3 million inputs and found nothing.

## Consequences

- Upstream's three tests that send a subdocument fail on our copy. `third_party/yrs/UPSTREAM.md` says so, and names both of our tests as what a release must pass before the copy goes.
- **Document fuzzing is judged on Linux.** A run on a Mac finds reads of freed memory and loops, but no leak. Phase 3's step 1 is done when the run of every target on CI passes. On 2026-11-25 the run on `main` after this change passed, all 25 targets for ten minutes each.
- A document already stored with a subdocument in it could no longer be loaded. None can exist unless a member crafted one by hand; ours on the box were all written by the editor.
- The box and the apps are open to this until they take the change: the box needs the new image, the apps the next Nightly.
- This is not reported upstream: `main` no longer leaks, since its rewrite of 2026-12-22 (decided by Aaron, 2026-12-28).
- If Coldline ever wants subdocuments, the cycle has to be solved first.
