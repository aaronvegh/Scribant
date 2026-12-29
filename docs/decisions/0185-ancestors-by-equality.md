# 0185: Ancestors found by equality

- **Date:** 2026-12-18
- **Status:** Decided by Claude, as delegated: a change to storage found while measuring the plan's stabilisation step 4 ([0184](0184-syncing-what-a-device-needs.md))
- **Spec sections:** 6.3
- **Builds on:** [0166](0166-access-worked-out-where-it-changed.md), [0168](0168-each-change-wakes-only-those-it-concerns.md)

## Question

On the large org, a team member's first sync took 9.6 s and a reconnect with nothing to send about 1 s. The box's PostgreSQL log showed that 9.7 of the 10.1 s its queries took was one query: what the user may hold in a scope. It took about 200 ms for any scope, large or small.

Its plan read every object in the org. `objects.path` holds each object's ancestors, and "below these" was `path && $1`, which the GIN index on `path` serves. But under row-level security, PostgreSQL uses an index for a condition only if the condition's operator is leakproof, so that a row of another org never reaches it. Equality on ids is leakproof; the array operators `&&` and `@>` are not. So every query for what is below an object, 14 of them in `scribant-store`, read the whole org. The same query also read every annotation in the org to find the user's notifications and every pin, though only those in the scope matter.

How should the server find what is below an object?

## Decision

**A table of ancestors, read by equality.** `object_ancestors` holds a row for each object and each of its ancestors: (org, ancestor, object), keyed in that order. Triggers keep it: a new object's rows are its path, and a moved object's rows change to its new path. Purging an object removes its rows by cascade. The migration fills it for every object already there.

**Every query for what is below an object reads it**, as `id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = …)`. The snapshot query gathers the scope's ids first, and its windows, kept notifications and pins look only there.

## Why

- **Row-level security stays as it is.** Marking the array operators leakproof would mean changing PostgreSQL's catalog as a superuser, for every array type, and their errors are not proven not to leak.
- **Triggers keep the table right whatever writes `objects`.** That includes the previous release while an upgrade runs (spec 6.10), a restore, and the fixtures.
- **The cost is small.** An object at depth *d* has *d* rows, at most 32. A move rewrites the rows of what is below it, which the move already rewrites.

## How it is checked

- The store's tests check after each tree change, including the access model's property test, that the table holds exactly each object's path.
- `scribant measure --sync` on the large org, before and after. On a local copy of its first 45 days, a team member's first sync spent 177 ms in queries instead of 836 ms, and took 0.88 s instead of 1.57 s, holding the same 1,691 objects. The cost now grows with what the user holds, not with the org.
