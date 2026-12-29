# 0007: Sequencing inside the walking skeleton

- **Date:** 2026-11-12
- **Status:** Decided
- **Spec sections:** 4.2, 4.4, 4.14, 6.2, 6.3, 6.12, 8.8

## Question

Step 2 (`coldline-model` and `coldline-store`) raised five questions that the spec and the Phase 0 plan do not settle:

1. Every storage call takes a permission context (CLAUDE.md, spec 4.14), but `coldline-authz` is step 3, after the store.
2. The plan gives step 2 "one built-in type", but the tree needs its root type, `coldline.org` (spec 4.2), as well.
3. Spec 4.4's rich-text field kind is "stored as a structured document", but the structure depends on the editor that Spike 3 chooses.
4. Spec 6.2 writes the object, its history, its event and an audit row in one transaction. Events are step 4, and no step names the audit log (spec 6.12).
5. Spec 4.3 says each type declares which types it can contain, and spec 8.8 says a space holds plugin containers. A built-in type cannot list plugin types that do not exist yet, so a plugin type could never be placed in a space.

## Decision

Aaron chose:

1. **Context now, checks at step 3.** From step 2, every `coldline-store` operation requires a permission context: the org and the acting principal. Step 3 adds the `can()` checks inside the store. Nothing outside the store's own tests can call it before then, because the server arrives at step 5.
2. **Org and Space.** Step 2 registers two built-in types, `coldline.org` and `coldline.space`. Deeper trees, moves and subtree trash are tested with container types that the tests register at run time, the same way plugins register theirs. App types, such as folders and channels, arrive with their apps.
3. **Rich text after Spike 3.** The type registry supports every other field kind in spec 4.4. A type that declares a rich-text field is refused with a clear error until Spike 3 settles the format. Then the kind is added.
4. **The audit log with events, at step 4.** Step 2 writes the object and its history. Step 4 adds the event row and the audit row to the same transaction, with the hash chain and the insert-only database role.
5. **Containment from either side.** A container type lists the types it holds (`container`), and any type may list the containers it can live in (`parents`). The registry merges the two. A type may name as parents only built-in types and types in its own namespace, so a plugin cannot place itself inside another plugin's types.

## Why

- Each choice keeps phase order (CLAUDE.md rule 2) and lets each step pass its own test, without building anything that a later step must replace.
- Registering test types at run time exercises the registry the way plugins will use it.
- Accepting rich text as unchecked JSON now would let data in that might fail validation once the format is settled.

## Consequences

- **Until step 3, the store does not enforce access.** That is safe only because nothing outside its tests can call it. Step 3 is not done until every store operation checks `can()`.
- Step 4 covers both the event log and the audit log.
- Purging (spec 4.7) needs the job queue and retention policies, so it arrives with them. Step 2 covers live, trashed and restored objects.
- The plan's steps 2, 3 and 4 and spec 4.3 and 4.4 are updated in the same change. Section 12 gets a row.
