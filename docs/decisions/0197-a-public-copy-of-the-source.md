# 0197: The source is public as a copy of each release, in a fresh repository

- **Date:** 2026-12-28
- **Status:** Decided by Aaron: a fresh repository, work in private, and what is left out.
- **Spec sections:** 1.3, 6.9
- **Builds on:** [0024](0024-contribution-terms.md), [0162](0162-phase-4-plan-approved.md), [0191](0191-releases.md), [0196](0196-one-name-everywhere.md)

## Question

The repository goes public in Phase 4 (0162). Its history and its pull requests hold the product's earlier names, and its CI runs on machines of ours that hold the signing keys. What is made public, and how?

## Decision

**A fresh public repository, `aaronvegh/Scribant`.** The one worked in until now stays private, under another name, and work goes on in it.

**Each release's source is published from the private repository to the public one,** as one commit and one tag. `scripts/release/publish-source.sh` does it as a release's last step.

**The code is published byte for byte.** `scripts/release/public-tree.mjs` makes the copy, and only documents under `docs/` are reworded.

**Left out:** the plans, the spikes, the instructions to Claude, our CI, and the decision records that are only about our own machines. In the other records, our machines' names and our instance's address are replaced. Aaron's name stays. The push relay's address stays too: every server is built with it.

**The copy is checked before it is published.** It fails if any file would give a machine of ours, our instance's address, a person's address or an earlier name.

**What fuzzing found in `yrs` is published with the rest, and not reported.** Upstream's `main` no longer has the endless loop or the leak ([0118](0118-a-patched-copy-of-yrs.md), [0122](0122-subdocuments-are-refused.md)): its rewrite, merged on 2026-12-22, removed both. The freed memory is public there already.

## Why

- **The signing keys.** A public repository's pull requests can run on its runners. Ours sign the apps and the images. Kept on a private repository, they never meet code from outside.
- **The history** holds names that must not be public (0196). To rewrite hundreds of commits would give a history that never was.
- **The specification and the records** say why the product can be trusted, which is what a team that runs it needs.

The cost is that nobody outside sees work between releases.

## Consequences

- 0024's first condition is met by GitHub's setting that turns pull requests off, in the public repository. Private vulnerability reporting is turned on there, and issues stay open.
- 0162's condition on the runners is met: they serve only the private repository.
- The whole history is not checked for secrets, because it is not published. Each copy is new, and the first was scanned.
- The images are made public apart from this, once, in GitHub's settings.
