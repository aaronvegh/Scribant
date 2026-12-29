# 0052: Chat's types, the Direct container, and the access rules Chat needs

- **Date:** 2026-11-16
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, piece 1.
- **Spec sections:** 4.10, 4.12, 4.14, 8.1, 8.2, 8.8

## Question

Spec 8.2 and 8.8 name Chat's types and say how access works in each kind of channel. They leave these open:

- what fields each type has, and which annotation kinds Chat uses;
- where the org's Direct container comes from, and who may start a direct conversation in it;
- how an announcement channel makes its members Commenters, when they inherit more from the space;
- how a Commenter "replies in threads", when a reply is a child and creating a child needs `create_child`;
- what verb reactions and pins need;
- where Chat's own rules are enforced: `@channel`, read-only archived channels, fixed participants. The generic mutation API lets any client write any object it may edit.

## Decision

### The types

All are built-in, declared in `coldline_model::builtin` (decision 0029). History is "edits" for each, as spec 8.8 gives.

| Type | Parent | Fields |
| --- | --- | --- |
| `coldline.direct` | The org root, one per org | none |
| `coldline.chat.channel` | `coldline.space` | `name` (1 to 80, searchable), `topic` (up to 250), `description` (Markdown, up to 4,000), `kind` (`open`, `private` or `announcement`, fixed at creation), `mention_all` (boolean: `@channel` allowed for everyone who may post) |
| `coldline.chat.direct` | `coldline.direct` | `participants`: 1 to 50 users, granting Contributor (spec 4.12), fixed at creation |
| `coldline.chat.message` | A channel, a direct conversation, or a message (a reply) | `body` (Coldline Rich Text, 8.1), `also_in_channel` (a reply also shown in the conversation), `notice` (a system notice instead of a body: `created`, `joined`, `left`, `added`, `removed`, `renamed`, `topic`, `archived`, `unarchived`), `notice_subject` (the person it is about), `notice_text` |

- **Channels have a lifecycle:** `active` → `archived` → `active`. Moving between states needs `edit`, so a channel's Managers archive it. An archived channel is read-only and stays searchable (8.2).
- **A conversation with the same participants is the same one.** Starting a one-to-one or group conversation finds the existing conversation with exactly those participants. To add someone, start a new conversation, as in Slack.
- `chat.mention_all` is a verb of the channel type. Managers and Owners hold every verb of a type (decision 0008), so they may use `@channel` anywhere. Everyone who may post may use it where the channel's `mention_all` is on.
- **Channel poster** (`coldline.chat.poster`) is a built-in role with Contributor's verbs, limited to channels and messages. It is the role granted to named posters in announcement channels (8.8). Built-in roles now come from the built-in declarations as well as spec 4.9's table, so the catalog has one source for each.

### The Direct container

- **The store makes `coldline.direct` the first time it is asked for** (`Store::direct_container`), under the org's write lock, journaled like any other new object, and records it in `orgs.direct_id`. Orgs made before Chat get theirs the same way as new ones, so no migration writes objects or events. The root now holds spaces and the Direct container.
- **No grants are made on it, and it grants nothing.** Like the root, every active member may view it and nothing else is allowed on it, so nobody can change, move, trash or share it. `coldline-authz` decides this, and refuses grants on it as on the root. Sync sends it to every member, as it does the root.
- **Any active member may create a `coldline.chat.direct` in it**, as any member may create a space when policy allows, and nothing else may be created in it. Access to each conversation comes only from its `participants` field. The container stops inheritance and has no grants, so nothing above reaches a conversation, and admins cannot read it without emergency access (4.11).

### Announcement channels: inheritance capped at Commenter

A container's inheritance has a third setting, besides on and off: **capped at Commenter.**

- What it inherits gives at most `view` and `comment`. Its own grants count in full.
- **The store keeps this in the boundary's entries.** A capped container is a boundary. An entry is marked capped when its grant was made above a capped container on the path down to the boundary. `coldline-authz` gives a capped entry only the verbs its role and Commenter share. A capped entry holds no role, so it never lets anyone grant, revoke or manage.
- **An announcement channel is created capped.** Space members can read, react and reply in threads. People granted Contributor, Channel poster or Manager on the channel can post.
- **A private channel stops inheritance.** People are added by a grant, and removed by revoking it (8.2).
- **An open channel inherits in full.**
- **The envelope gains `inherits_capped`, beside `inherits`,** and `setInherits` gains a `capped` flag, so older clients read and write as before. Only an inheriting container can be capped. Turning capping on or off needs `manage`, as stopping inheritance does (4.10).
- **Stopping inheritance never copies more than the cap gave.** When a container stops inheriting and copies what it inherited, each entry that was capped above it, or every entry if the container itself was capped, becomes a Commenter grant, or a Viewer grant for a role without `comment`.

### Replies need `comment`

Creating a message under a message, a reply in a thread, needs `comment` on the message answered, not `create_child`.

- A reply is a comment on a message. Commenters can reply in threads anywhere, as spec 8.2 says for announcement channels.
- In general: **a type may name the verb that creates its children of a given type**. `coldline.chat.message` names `comment` for replies. Every other creation still needs `create_child`.

### Annotation kinds

| Kind | On | Shared | Keyed | Verb or holder | Holds |
| --- | --- | --- | --- | --- | --- |
| `coldline.chat.reaction` | message | yes | by emoji | `comment` | — |
| `coldline.chat.pin` | message | yes | one per message | `create_child` | — |
| `coldline.chat.membership` | channel | no (shared since [0053](0053-chat-app-and-messaging.md)) | — | its holder | `starred` (a kind of its own since 0053) |
| `coldline.chat.read` | channel, direct | no | — | its holder | `through` (the last message read), `at` |
| `coldline.chat.saved` | message | no | — | its holder | — |
| `coldline.chat.reminder` | message | no | — | its holder | `at` |
| `coldline.chat.draft` | channel, direct, message | no | — | its holder | `body`, `send_at` |

- A **membership** annotation is what "joining" a channel means: the channel is in that person's list, and its notifications reach them. It changes no permission (8.2). A direct conversation needs none: every participant is in it.
- **Reactions** need `comment`, so Commenters react in announcement channels.
- **Pins** need what posting needs, so readers of an announcement channel do not pin.
- **Drafts** follow their author across devices (8.2). Scheduled sending is a draft with `send_at`. The job that sends it and the reminders come in piece 5.

### Chat's rules are enforced by the Chat app

The Chat types and kinds belong to the `coldline-chat` app.

- **A type or kind names its app in its declaration** (`app = "coldline.chat"`), and must be in the app's namespace.
- **The store writes them only when that app is acting.** A permission context can name the app acting for the person (`PermissionContext::for_app`). Without it, the store refuses (`AppOwned`) to create, change, move, archive, trash, restore, share, switch inheritance, transfer ownership or link from an object of the app's types, or to set or clear an annotation of its kinds. The check sits in the store, so it holds however a client or service calls, and the person's own permissions are checked as for any app (decision 0029). Someone who cannot see the object is told it does not exist, as before.
- That is where `@channel` is checked, an archived channel kept read-only, a direct conversation's participants kept fixed and found again, and system notices posted. Adding someone to a private channel is a grant, made through the app so that it posts the notice.
- **Reading is not affected.** Sync, `get`, search and live queries show Chat's objects to everyone who may view them, like any object. The platform's own kinds, such as notification levels, still go on Chat's objects without the app.
- The plugin host and the `messaging` interface that let the app write them come in piece 2.

## Why

- **Capped inheritance keeps access in `coldline-authz` and in grants,** as spec 4 asks. The alternatives each had a fault. Copying the space's members onto the channel as Commenters goes stale when the space's membership changes. Leaving it to the app would put an access rule outside the one module that decides access.
- **Replies needing `comment`** is what spec 4.9 means by Commenter, applied to a reply that is a child object.
- **App-owned types** put Chat's rules in one place, behind the permission checks every app goes through. Rules in the generic API would make the platform know about Chat.
- **The Direct container as a type of its own** keeps the root's rule ("only spaces are created in the root") simple, and gives direct conversations one place with no grants above them. Making it on first use keeps one tested path for every org, where a migration would have had to write objects and events in SQL.
- **The cap as a flag beside `inherits`** keeps the change additive on the wire and in the outbox, where a three-valued setting would have changed every reader of `inherits`.

## Consequences

- **Spec:** 4.10 gains the third inheritance setting, 4.14 the capped entries, 8.2 these decisions, and 8.8 the `coldline.direct` row and the Channel poster role.
- **`coldline-authz`'s reference model and property tests** gain capped entries and replies needing `comment`, and must agree with the implementation as before.
- **The store** marks capped entries when it rebuilds boundaries. Its randomized test against a reference model (`access_model`) caps and uncaps containers, and a new test covers Chat's rules on PostgreSQL. The migration adds `objects.inherits_capped`, `access_entries.capped` and `orgs.direct_id`, with defaults, so existing data needs no rewriting.
- **`PermissionContext` is no longer `Copy`**, since it can name an app.
- **Piece 2** wires the plugin host into the server, adds `messaging`, and builds `coldline-chat` on these declarations.
