# 0062: Private channel membership, giving up a grant, and what a device forgets

- **Date:** 2026-11-16
- **Status:** Decided. Aaron chose what adding and leaving mean in a private channel. Claude made the technical choices.
- **Spec sections:** 4.9, 5.6, 8.2

## Question

The two-client end-to-end test (step 13.7) took Ada and Bob through a conversation, a thread, a mention and an access change. It found two gaps.

1. **A private channel someone was added to did not show as theirs.** Ada added Bob to a private channel. He could read it, and Chat already counted him among its members: spec 8.2 says a private channel's members are those granted on it, so he was told of every message. But his list showed it among the channels he could join, not the ones he was in. And if he joined and then left it, he kept his access and kept being told, so leaving did nothing.
2. **A device forgot more than the server said it had lost.** When Bob was removed, his device deleted the channel and everything below it, as the server named it lost. That included the message he wrote there. He owns that message, so he may still view it, and the server still counted it among what he held. When Ada added him back, the server sent only what he had newly gained. His own message never came back.

## Decision

### Being added, and leaving (Aaron)

- **Being added to a private channel is being in it.** The channel is in the person's list at once, joined, with all of it unread.
- **Leaving a private channel gives up the place.**
  - Chat posts the "left" notice while the person may still post, clears their membership, then revokes the grants they hold on the channel themselves.
  - Only someone who manages it can add them back.
  - The app asks first: "Leave this private channel? You’ll lose access to it. Someone who manages it can add you back."
- **Someone in a private channel only through a group cannot leave it alone.** Chat refuses, saying someone who manages it can remove the group.
- **The person who made it may leave too.** Their Manager grant goes. They still own the channel object, so they may join again.
- **Removing someone** also clears their membership, so the members shown are only those still in it.
- Open and announcement channels are unchanged: leaving takes the channel out of the list, access stays, and the person may join again.

### Giving up one's own grant (spec 4.9)

- **Anyone who can view an object may give up a grant they hold on it themselves, without `share`.** "Themselves" means the grant names them directly, not through a group.
- **The exceptions:**
  - An Owner's grant passes only by transfer.
  - A disabled user views nothing, so gives up nothing.
- **Where it lives:** the rule is in `coldline-authz` (`check_revoke`, with `own`). The store passes `own` when the grant's principal is the acting user.

### In the client's list

- A private channel the user can see counts as joined, unless they own it. Anyone else sees a private channel only through a grant on it, which makes them a member.
- Its owner sees it in any case, so for the owner, joining decides, as for other channels.
- Org roles give no access to objects, so an org Owner or Admin does not see private channels they were not added to.

### What a device forgets (spec 5.6)

- **The server names every object a device has lost,** below a lost container too. The device now deletes exactly those, with their annotations, bodies and files, instead of everything below them as well.
- **What the user may still view below a lost container stays,** such as a message they wrote. The server and the device then agree on what the device holds.
- **When access returns,** the server sends what was lost, and the conversation is whole again.
- The app no longer offers a channel the person has left or lost, so a message kept this way is not shown on its own.

## Why

- **Added means in, leaving removes you,** because that is what people expect from a private channel in every chat tool, and it is what spec 8.2's definition of a private channel's members already implied.
- **Giving up one's own grant needs no `share`,** because it only takes access away from the person asking. Without this rule, nobody without `share` could leave a private channel, and Chat would have needed powers beyond the person's own.
- **The list's rule uses what the device already holds.** The device does not hold grants, but in a private channel, seeing it is the grant.
- **The device follows the server's list,** rather than the server hiding whatever lies below a container the person cannot see. That second approach was tried and failed the events tests: an item shared on its own, inside a space the person cannot see, must stay visible to them. That is a core feature (spec 4.10).

## Consequences

- **`coldline-authz`:** `check_revoke(granter, role, own)`, with a unit test.
- **Store:** passes `own` to `check_revoke`. The reference-model property test now lets a user give up their own grant.
- **Chat:** new `leave` and `remove` behaviour, tested in the plugin host's `chat.rs` (`leaving_a_private_channel_gives_up_the_place`).
- **Client core:**
  - `ConversationEntry.joined` for private channels;
  - `LocalStore::forget` deletes exactly what it is given.
- **UI:** a confirmation before leaving a private channel, with a story.
- **Test:** `crates/coldline-client-core/tests/two_clients.rs`, the end-to-end test that completes step 13.
