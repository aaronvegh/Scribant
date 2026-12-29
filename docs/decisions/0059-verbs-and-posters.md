# 0059: What the user may do, on the client; and naming posters

- **Date:** 2026-11-16
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, the third part of piece 6.
- **Spec sections:** 2.3, 4.9, 8.2, 9.2

## Question

Chat's UI (0058) offers a message's actions, and the composer, only to someone who may use them. The client could not tell who that was:

- Only the server decides access (spec 2.3), and the client holds no grants or roles.
- A change of role, from Viewer to Contributor, say, sends the client no event. Access events only tell it about objects it gains or loses sight of (0028).

Without knowing, the client would offer everything and let the server refuse. Then a space member would see a composer in an announcement channel, and a Pin that fails.

Building this showed a second gap. Spec 8.2 has named posters in announcement channels, and 0052 made the Channel poster role for them. But only Chat may change a channel, and Chat had no action that grants the role. So nobody could be named a poster.

## Decision

### The user's verbs

- **`Objects.verbs(id)`** gives the user's verbs on an object, by name: core verbs such as `edit` and `create_child`, and the type's own (spec 4.9).
  - It needs `view`; for an object the user cannot view, it fails as `get` does.
  - The server answers with the store's `verbs_on`, which Chat already uses through the SDK.
- **The client asks the server, and keeps the answer.** It asks the way it asks for grants: a call, not a live query, as 0043 decided for what the server decides. `Account::verbs(object)` returns:
  - the server's answer when online. It is kept in the local database, in a table whose rows go with their object, so losing access to an object forgets them too.
  - otherwise the kept answer, marked as not current.
  - nothing, with a network error, when there is no kept answer.
- **The app asks again** when it opens a conversation, when the conversation changes, and when the account reconnects.
- **What is kept only chooses what to offer.** Every change is still checked when it is made, and a refusal still shows (0054).
- **For Chat, the conversation's verbs settle everything:**
  - a message inherits exactly its conversation's verbs, unless someone has stopped inheritance on that one message;
  - an announcement channel's cap applies at the channel, so its messages get the same capped verbs;
  - a message's author also gets `edit` and `delete` on it.

  So the UI asks only for the conversation's verbs, and offers:

  | Verb on the conversation | What it offers |
  | --- | --- |
  | `create_child` | Posting and pinning |
  | `comment` | Replying and reacting |
  | `manage` | Deleting another person's message |
  | `edit` | Changing the channel and archiving it |
  | `share` | Adding and removing people, or posters |

  Editing and deleting their own messages is for authors, as before.

### Naming posters

- **`channel.add` and `channel.remove` take an announcement channel as well as a private one:**
  - in a private channel, as before, they grant or revoke a place as Contributor, told in a notice;
  - in an announcement channel, they grant or revoke Channel poster. Nothing is posted about it, since being a poster changes who posts, not who is there.
  - removing a poster revokes only their poster grants, so a Manager stays one;
  - both need `share`, as any grant does.
- **An open channel still takes no one this way.** Anyone in its space can join it.

## Why

- **Asking, not syncing.** Keeping every object's verbs current on the client would need the server to work out, after every change of grants, roles or inheritance, whose verbs changed on what. That is the hardest question access answers, for a hint the server checks anyway. One small call when a screen opens is cheap, and current enough.
- **Keeping the answer** means a person reading offline still sees the screen as they may use it. Rows that go with their object never keep anything about what the user can no longer see.
- **The conversation's verbs, rather than each message's,** take one call per conversation, not one per message, and give the same answer. The one exception, a message with inheritance stopped, is something Chat never does.
- **Posters through `channel.add`** keep one way of adding people to a channel for the UI, with the role following from the channel's kind, which is fixed. A separate action would have repeated the same checks.

## Consequences

- **Protocol:** `Objects.verbs`, with the generated code.
- **Server:** the call, through `Store::verbs_on`.
- **Client:** the `verbs` module, the local schema's migration 8, `Account::verbs` and `VerbsView`, the Tauri command and the bridge.
- **Chat:** `channel.add` and `channel.remove` on announcement channels, with the Channel poster role's name; its action table.
- **Tests:**
  - in the client, the kept answer goes with its object;
  - over the plugin host, on PostgreSQL, a poster is named, posts and pins, may not name others, and is removed without losing their place;
  - against a real server: in an announcement channel, a space's Contributor may comment but not post until named a poster; the answer stays known offline; and an object the user cannot view is refused.
- **Next (piece 6d):** the app puts Chat in the shell with 0058's components and these verbs.
