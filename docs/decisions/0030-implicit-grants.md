# 0030: Implicit grants from fields, stored beside explicit grants, with hidden fields kept out of bodies

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 4.4, 4.8, 4.12, 4.14, 6.3

## Question

Phase 1 step 5 adds the implicit grants that messaging needs (spec 4.12): a direct conversation's participants are its Contributors, a mail item's sender and recipients its Commenters, and a mailbox's user, or a role mailbox's group, its Manager. Bcc recipients are hidden from the others. Group membership, with nesting up to 8 levels, already exists in the store from Phase 0, tested against PostgreSQL. The spec does not say:

- how a type says which field grants what;
- whether implicit grants are worked out at each check (as 4.14 step 3 suggests) or stored;
- who may change a granting field, since changing it changes access;
- how a hidden field is kept from everyone but those who may see it, on every read path;
- whether implicit grants can be revoked like others.

## Decision

**A type declares its granting fields.** A field may say `grants = "<role>"`:

```toml
[type."coldline.mail.item".fields]
to  = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter" }
bcc = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter", hidden = true }
```

- It must be a top-level `principal` field or a list of them, with no default. A field inside a record, or a list's items, cannot grant, so that every grant has one plain source.
- The role must exist, apply to the type, and be a `coldline.*` role or one of the declaring namespace's own. Registration refuses anything else.
- Owner is never given by a field. It comes only from the owner field (4.9).
- A granting list names each principal once.
- `hidden = true` is allowed only on a granting field, never on a column, and never on a container type. A container's inherited grants can be copied into explicit ones when it stops inheriting (4.10), and those its Managers see. A mail item holds nothing (8.3), so this costs nothing.

**Implicit grants are stored.** Each principal in a granting field has a row in `grants`, naming the field, its place in it, and whether it is hidden. The rows are rewritten from the body in the same transaction as every create and update. Access boundaries, inheritance, listing, prefiltering and sync then treat them exactly as other grants, so a conversation's members see its messages through inheritance, a group in a mailbox's `holder` field reaches all its members through the principal set (4.14), and one rule, 4.14's lookup, decides everything. A field grant has no expiry and no reason, and an explicit grant of the same role to the same person may sit beside it. The owner and author grants stay as they were, worked out at each check.

**Changing a granting field is sharing.** Putting someone in the field grants them its role; taking them out revokes it. The rules of 4.9 and 4.10 hold: the writer needs `share` on the object, may give no role allowing more than they hold there, and needs `edit` to change the body at all. The writer's access is taken from before the change. On create, it is what the parent's entries give plus the creator's owner and author grants, so a creator may always name the people in what they make. `coldline_authz::check_field_grants` decides this. A field grant cannot be revoked directly: `revoke` says the access comes from the field and to change the field instead.

**Hidden fields never sit in the stored body.** Their principals live only in the grant rows. The store puts them back on reads, and only as far as the reader may see:

- the object's creator and its owner see the field whole, as the sender of a mail item sees its Bcc line;
- anyone else sees only the entries naming them or one of their groups, so a Bcc recipient sees themselves and nobody else;
- for anyone else the field is absent from the body.

Every read path goes through this: get, children, queries, sync snapshots and catch-up, conflicts and the objects returned from writes. Since the body itself never holds a hidden field, a read path added later that forgets this leaks nothing. Version history never holds one either. Only someone who sees a hidden field whole may change it, so that nobody replaces entries they cannot see. A hidden grant is listed in "who has access" under the same rule.

**Events and the audit log.** A change to a granting field is an update event like any other, reaching the whole subtree as a grant change does. The event names the fields that changed, never their content (decision 0009), so a change to `bcc` shows only that `bcc` changed. The audit row records each grant added and removed, with its field, hidden ones included: the audit log is for auditors.

**The reference model.** `coldline-authz`'s property tests now include granting fields, among them a hidden one, against a table of what each field gives. They check that the fields give exactly their roles, that access with field grants matches the reference, that changing a field follows the sharing rules, that no field change ever escalates, and that a hidden field shows each reader only themselves. The store's own model test now runs teams, whose `members` field grants Contributor, through random creates, member changes, moves, inheritance switches and group changes on PostgreSQL, against a model that treats a member exactly as a grant.

## What waits, and for what

- The built-in types themselves (`coldline.chat.conversation`, `coldline.mail.item`, `coldline.mail.mailbox`) are declared with Chat and Mail, steps 13 and 16, using this mechanism. The rule that recipients cannot be removed once mail is sent (4.12) is Mail's, and comes with it.
- `coldline admin` commands for groups and their members come with the admin CLI, step 11. Until then the store's calls are the interface, tested as before.
- Presence, mentions such as @here, and notifications (steps 7 and 8) must not reveal hidden grants. Each takes its list of people from what the reader may see.

## Why

- **Stored, not computed.** Working implicit grants out at each check would put a second, field-reading path beside the boundary lookup, and listing and sync would need it too. Rows written in the same transaction keep one path, already tested against a reference model.
- **Sharing rules on fields.** Otherwise anyone with `edit` could give anyone access by editing a list, and the sharing rules would mean nothing.
- **Hidden fields out of the body.** Hiding by filtering at each read relies on every read path, now and later, remembering to filter. Keeping the data only where the store must put it back makes forgetting safe.

## Consequences

- `grants` gains `field`, `hidden` and `position`. Uniqueness is now one explicit grant per (object, principal, role), and one row per principal in each field.
- The protocol's `GrantRecord` gains `field`, and the SDK's and client's grants carry it.
- New errors: `FieldGrant`, when revoking a field's grant directly.
- Type declarations gain `grants` and `hidden` on fields.
