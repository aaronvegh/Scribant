# 0053: The Chat app, app actions over RPC, and the SDK's `messaging` interface

- **Date:** 2026-11-16
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, piece 2.
- **Spec sections:** 5.7, 7.3, 8.1, 8.2, 8.6

## Question

Decision 0052 made Chat's types and kinds writable only by the Chat app. Piece 2 builds that app, which leaves these open:

- how a client asks an app to do something, and what happens when it asks twice after a lost reply;
- what the SDK's `messaging` interface does, beyond `objects.create`;
- who `@here`, `@channel`, a direct message, a reply and a busy channel notify, which decision 0033 left to Chat;
- how the app learns whether the user may use `@channel`;
- what each Chat action does, and which of Chat's rules the app enforces.

## Decision

### App actions over RPC

- **`Session.apps()` gives an `Apps` capability with one method, `act`.** It names the app, the action, an optional target object, and JSON input. It returns the app's outcome, or one of the SDK's errors as a union, as `mutate` returns refusals.
- **Each action carries an id the client chose (a UUIDv7), as a mutation does (5.7).** The server keeps the result for seven days in `action_results`, beside mutations' results, so a client that sends it again after a lost reply gets the same result back and the app does not run twice. Another person's id is refused.
  - **The id is claimed before the action runs.** A send that arrives while it runs is refused, to be sent again later, so two sends at once cannot both run it.
  - **A claim lapses after five minutes**, in case the server stopped while the action ran.
  - **A failure of the server itself is not kept**, so the action may be tried again. Refusals are kept, as a mutation's are.
- **The server registers its built-in apps in a `PluginHost` at start.** Chat is the first. Every call builds the SDK for the acting user, the org and the app.
- **The host's permission context names the app (`PermissionContext::for_app`)**, so an app writes its own types and nothing else's (0052). The user's permissions and the app's scopes are checked as before (0029).

### `messaging`

`messaging` is the part of posting that Chat and Mail share, which an app could not do through `objects`.

- **`post` creates a message, and sends the notifications it causes, in one transaction.** The store already notifies people and groups mentioned in its body. The app adds audiences: who to tell, and why.
  - **`mention`**: `@here` and `@channel`. It reaches a person unless their level is `nothing`.
  - **`message`**: a direct message. It reaches a person unless their level is `nothing`.
  - **`reply`**: a reply in a thread they take part in. It reaches a person unless their level is `nothing`.
  - **`activity`**: any new message. It reaches a person only at level `everything`.
- **A person is told about a change once.** If several reasons apply, the first one counts: a mention in the body, then the audiences in the order given.
- **Posting is idempotent by the message's id**, which the client chose. If the actor already made that message in that conversation, `post` returns it and notifies nobody again. Otherwise the id is refused as before. So a retried action never posts twice, even when the server failed after the message was made.
- An audience names at most 1,000 people or groups, as many as an org's small teams need.
- **`online(conversation)`** gives the people online now who can view it (0032). The app uses it for `@here`. The server provides presence to the host through a trait, as it provides sealing.
- **The scope is `write` on the message's type.** `online` needs `read` on the conversation's type.

### The rest of the SDK

- **`objects.verbs(id)`** gives the user's verbs on an object. The app uses it to check `chat.mention_all`, and the UI will use it too.
- **`objects.direct_container()`** gives the org's Direct container.
- **`NewObject` gains `inherits_capped`, and an optional `id`.**
- **`coldline_sdk::rich_text`** re-exports the rich-text validator, so an app can read the mentions in a body.

### Membership is shared (a change to 0052)

To notify a channel's members for `@channel` and level `everything`, the app must read who has joined.

- **`coldline.chat.membership` is now a shared kind, with verb `view`.** Anyone who can view a channel may join it, and everyone who can view it sees who has.
- **Starring moves to a private kind of its own, `coldline.chat.starred`**, on channels and direct conversations. Nobody else sees what someone starred.

### Chat's actions

Every action takes JSON input, and gives the objects it made or changed as JSON data.

| Action | Input | Does |
| --- | --- | --- |
| `channel.create` | `id`, `space`, `name`, `kind`, `topic`, `description` | Makes the channel. Open inherits, private stops inheritance, announcement inherits capped (0052). The creator joins it, and a `created` notice is posted. The creator is granted Manager on a private or announcement channel. |
| `channel.update` | `channel`, `base`, `name`, `topic`, `description`, `mention_all` | Changes the channel. `renamed` and `topic` notices are posted. The kind never changes. |
| `channel.archive`, `channel.unarchive` | `channel`, `base` | Moves its lifecycle, and posts a notice. |
| `channel.join`, `channel.leave` | `channel` | Sets or clears the user's membership, and posts a notice. |
| `channel.add`, `channel.remove` | `channel`, `principal` | In a private channel, grants Contributor to a person or group, or revokes that grant. An `added` or `removed` notice is posted. |
| `direct.open` | `participants` | Finds the conversation with exactly these participants and the user, or makes it. |
| `message.post` | `id`, `conversation`, `body`, `also_in_channel` | Posts a message, or a reply when `conversation` is a message. |
| `message.edit` | `message`, `base`, `body` | Changes a message's body. |
| `message.delete` | `message`, `base` | Moves a message to the trash. |
| `message.react`, `message.unreact` | `message`, `emoji` | Sets or clears the user's reaction. |
| `message.pin`, `message.unpin` | `message` | Pins or unpins it. |

**The rules the app keeps:**

- **An archived channel is read-only.** Nothing is posted, edited, deleted, reacted to or pinned in it, and it is not renamed. Only unarchiving and leaving work.
- **Threads are one level deep.** A reply to a reply is refused. `also_in_channel` is only for replies.
- **`@channel` and `@here`** need `chat.mention_all` on the channel, or `mention_all` set on it. In a direct conversation anyone may use them.
- **The creator of a private or announcement channel manages it.** Owning an object gives the Owner role on it alone, not on what is inside it (0008). Without the grant, the person who made a private channel could not read what others post in it. In an open channel, access comes from the space as before.
- **A system notice** is a message the app posts, with `notice` set and no body. Nobody edits one.
- **Editing and deleting** are for the author. A person with `manage` may also delete, to moderate. The store's permissions already allow this: the author owns their message.
- **A direct conversation has 1 to 50 participants**, the user among them, all active people. Two people opening the same new conversation at the same moment could each make one. When the app sees two, it keeps the older and puts the newer in the trash, if it is the one that made it, so both settle on one.
- **Who is notified of a new message:**

| Where | Who | Why |
| --- | --- | --- |
| A channel, at the top level | Its members | `activity` |
| A direct conversation, at the top level | Its participants | `message` |
| A reply | The thread's author and everyone who has replied | `reply` |
| A reply also posted to the conversation | As for a top-level message, too | `activity` or `message` |
| `@channel` | The channel's members, or the conversation's participants | `mention` |
| `@here` | Those online who can view it | `mention` |

  A channel's members are the people who joined it, and in a private channel also those granted on it directly. Edits notify only people and groups newly mentioned, as now (0033): `@channel` and `@here` notify only when a message is posted.

## Why

- **One `act` method over RPC** serves every app, Chat now and Mail and plugins later. A method for each Chat action would put Chat into the protocol.
- **Keeping results by id** gives actions the same "at most once" behaviour as mutations, so the client's outbox can queue actions offline (piece 3) without new rules.
- **Posting and its notifications in one transaction** means a failure never loses notifications or sends them twice. With the client's id, a retry is harmless.
- **Reasons, not words, in the notification.** The client says "Ada replied in a thread" in the reader's language, as it does for mentions (0048).
- **Shared membership** is what other chat tools show as a channel's member list. Starring stays private, because it says nothing others need to know.

## Consequences

- **Spec:** 7.3 gains `messaging`, `verbs` and the action RPC. 8.2 gains membership as shared, the actions, and the rules above. 8.6 gains the new reasons.
- **Proto:** `Session.apps` and `Apps.act`, additive.
- **Store:** `post_message`, `verbs_on`, `claim_action` and `finish_action` over a new `action_results` table pruned with mutation results, and one notification per person per change.
- **Server:** `Shared` holds the `PluginHost`. The server registers Chat at start and implements presence for the host.
- **The client** gets the new reasons' words now. Queuing actions in the outbox comes with piece 3.
- **Tests:** the Chat app runs against a real store, in the plugin host's tests, as several users. Notifications, idempotent posting and the server's action results are tested on PostgreSQL. The RPC is tested in the server, and fuzzed with the rest of the schema.
