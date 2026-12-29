# 0087: Decision records are the log; the spec's table is no longer added to

- **Date:** 2026-11-19
- **Status:** Decided. Aaron agreed to drop the table, which Claude proposed.
- **Spec sections:** 12

## Question

Decision 0001 had every change that makes a decision add a row to the table in spec section 12. Each row goes in at the same place in the table, so whenever one pull request merged, every other open one conflicted on that line and had to be rebased. With several small pull requests open at once, this happened after nearly every merge.

## Decision

- **The decision records in `docs/decisions/` are the log of decisions,** numbered in order. Each one already says what was decided, by whom, and which spec sections it changes.
- **The table in spec section 12 is kept as the log up to 2026-11-19, and no rows are added to it.** Rows added by pull requests opened before this change stay.
- **A change that makes a decision still updates the spec's text and adds or updates the record, in the same change** (decision 0001, CLAUDE.md rule 3). Only the table row is gone.

## Why

- The row repeated the record's summary, so it added nothing a reader could not find in `docs/decisions/`.
- Edits to the spec's text are spread over its sections, so two pull requests rarely touch the same lines.
- A union merge in `.gitattributes` for a separate changelog file was considered. It is not clear that GitHub applies it when deciding whether a pull request can merge, and the file would still repeat the records.

## Consequences

- Spec section 12 says where decisions are listed.
- Decision 0001 points here.
- Two open pull requests can still pick the same next record number. Whichever merges second renumbers its record when it is rebased.
