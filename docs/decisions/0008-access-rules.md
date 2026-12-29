# 0008: Access rules the spec left open

- **Date:** 2026-11-12
- **Status:** Decided
- **Spec sections:** 4.2, 4.3, 4.4, 4.9, 4.10, 4.11, 4.12, 4.13, 4.14

## Question

Walking-skeleton step 3 (`coldline-authz`, and `can()` in every `coldline-store` operation) raised questions that spec 4.9 to 4.14 do not settle:

1. Spec 4.3 says a move needs `delete` on the old location and `create_child` on the new one. Spec 4.9 says `manage` allows moving. The two disagree.
2. Spec 4.2 says the creator sets an object's owner, and spec 4.12 gives the owner the Owner role. What is the default owner?
3. Parts of 4.9 to 4.14 depend on things that do not exist yet: plugins, notifications, mail and the admin console. What does step 3 cover?
4. Spec 4.11 lets Admins see metadata (names of spaces, sizes, activity) but not bodies. A name lives in the body, so this needs a read path of its own. When is it built?
5. The org root's owner would hold Owner on the root. Grants added there would reach every space, which spec 4.11 forbids. How does the root work?
6. Which verb does a lifecycle transition (for example draft to review) need?
7. Grants with an expiry "lapse automatically, and the lapse is audited" (4.10). The audit log is step 4 and the job queue comes later. What does step 3 do?
8. Built-in roles, plugin roles and org roles share one name space in grants. How do their names stay apart?
9. Built-in roles hold only core verbs. Under "no escalation", nobody could ever grant a plugin role that carries a custom verb such as `ticket.assign`.

## Decision

Aaron chose:

1. **A move needs `delete` on the object and `create_child` on the new parent**, as spec 4.3 says. "Move it" is removed from `manage` in 4.9. Authors can move their own items anywhere they can create.
2. **The creator owns a new object by default**, unless they name another active user. This fits spec 10.3, where a leaver's successor takes over "ownership of their objects". The author grant still matters after ownership moves on.
3. **Core now, the rest with its feature.** Step 3 covers users, nested groups, built-in roles, plugin roles, the org's own custom roles, grants with expiry, inheritance, access boundaries, the owner and author implicit grants, org roles, and the "Who can create spaces" policy. These come later, each with the feature that needs it:
   - plugin scopes (4.13), with the plugin runtime;
   - emergency access (4.11), with notifications and the admin console;
   - the mail, mailbox and direct-conversation implicit grants (4.12), with their apps.
4. **Admin metadata arrives with the admin console.** Until then Admins see only what their content grants allow.
5. **The root is special.** The owner field confers nothing on the root, and grants on the root are refused. Every active member may view the root. In the root, only spaces can be created, by whoever the space-creation policy allows (spec 10.2). Moving an object into the root follows the same rule.
6. **A lifecycle transition needs `edit`.** When the plugin SDK arrives, a type may require one of its own verbs for a transition.
7. **Expiry is checked at use.** `can()` treats a grant as absent from the moment it expires. A background job that deletes lapsed grants and audits the lapse comes with the job queue.
8. **Role names use namespaces:**
   - built-in roles are `coldline.viewer`, `coldline.commenter`, `coldline.contributor`, `coldline.editor`, `coldline.manager` and `coldline.owner`;
   - plugin roles live in the plugin's namespace, such as `acme.helpdesk.agent`;
   - roles an org defines are `coldline.custom.<name>`.
9. **Manager and Owner hold every custom verb of the object's type**, as well as the core verbs. Viewer to Editor stay core-only, so "Help desk agent = Editor + `ticket.assign`" still means something.

Decided in the implementation, within the spec and the answers above:

- **Who is told what.** An action that is not allowed returns "not found" to someone who cannot see the object, so ids reveal nothing; otherwise it returns "forbidden". An allowed action never needs `view`: an author keeps `edit` and `delete` even where they can no longer see (4.12).
- **Only an Owner grants or removes the Owner role.** Owner differs from Manager in exactly these powers (4.9), so a Manager granting it would escalate.
- **Org roles:**
  - Owners appoint Owners, Admins and Auditors, and only an Owner disables an Owner.
  - Admins manage people, groups, the org's own roles, policies, and plugin manifests.
  - The org keeps at least one active Owner.
- **Disabled users can do nothing**, whatever their grants (10.3).
- **Grants:**
  - Grants are added only to live objects, but can be removed from trashed ones.
  - The same principal cannot hold the same role twice by grants on one object.
- **Copying grants when inheritance stops.** Copied grants keep their expiry and are not checked for escalation: they preserve access rather than grant new access.
- **Listing children** needs `view` on the container, and shows only the children the user can view.
- **Groups:**
  - "8 levels" means a chain of at most 8 groups, one inside the next.
  - Group names are unique in an org, ignoring case.
- **Manifest syntax:**
  - A plugin manifest declares roles as `[role."ns.name"]` with `verbs` and optional `types`.
  - A type turns the author grant off with `capabilities = { author_grant = false }`.
- **Self-grants.** The 4.11 rule against self-grants through an org role has nothing to apply to yet: org roles give no content access until emergency access exists.

## Why

- Each choice keeps phase order and lets step 3 pass its own test without building what a later step must replace.
- Moving is like deleting from one place and creating in another, so it uses the same verbs.
- The root decision closes the only route by which an org role could reach every space's content.
- Namespaced role names reuse the reserved `coldline` namespace, so nothing new is reserved and nothing can collide.

## Consequences

- Spec 4.2, 4.3, 4.4, 4.9, 4.10, 4.11, 4.12 and 4.14 are updated in the same change, and section 12 gets a row.
- Spec 4.13 (plugin scopes), emergency access in 4.11, and three rows of the 4.12 table are not yet built. Each arrives with its feature.
- Lapsed grants stay in the database, counting for nothing, until the job queue removes them and step 4's audit log records it.
- Step 5 will add a per-session cache of the principal set (4.14). Until then the store reads it in each operation's transaction, which is always current.
