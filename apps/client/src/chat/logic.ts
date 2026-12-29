/**
 * Chat's rules on the device, apart from React: what the person is offered from their verbs on
 * the conversation (decision 0059), where their read mark goes, what a message links to, and
 * who can be mentioned. The server checks everything again; these only choose what to show.
 */

import type { ConversationEntry, ConversationList, DirectoryView, MessageView } from "@scribant/bridge";
import type { MentionCandidate, MessageAbilities } from "@scribant/ui";

/** The person's verbs on a conversation, or null while not yet known. */
export type Verbs = ReadonlySet<string> | null;

/** Chat's verb for `@channel` and `@here` (decision 0052). */
export const MENTION_ALL = "chat.mention_all";

/**
 * What the person may do to a message. A conversation's messages inherit its verbs, so its
 * verbs decide; the author may also edit and delete their own. While the verbs are not known
 * everything is offered, and the server refuses what it must. Nothing changes in an archived
 * channel, and a notice is never edited or deleted.
 */
export function abilities(message: MessageView, verbs: Verbs, me: string, archived: boolean): MessageAbilities {
  if (archived) {
    return { react: false, reply: false, edit: false, delete: false, pin: false };
  }
  const may = (verb: string): boolean => verbs === null || verbs.has(verb);
  const mine = message.author === me && message.notice === null;
  return {
    react: may("comment"),
    reply: may("comment"),
    edit: mine,
    delete: message.notice === null && (mine || may("manage")),
    pin: may("create_child"),
  };
}

/** What stands at the foot of a conversation. */
export type Posting = "compose" | "join" | "archived" | "readOnly";

/**
 * Whether the person posts here, or what they see in the composer's place: Join for a channel
 * they have not joined, that it is archived, or that only named posters post (an announcement
 * channel, where they have `comment` but not `create_child`).
 */
export function posting(conversation: ConversationEntry, verbs: Verbs): Posting {
  if (conversation.archived) {
    return "archived";
  }
  if (conversation.kind !== "direct" && !conversation.joined) {
    return "join";
  }
  if (verbs !== null && !verbs.has("create_child")) {
    return "readOnly";
  }
  return "compose";
}

/** Whether the person may reply in a thread here: `comment`, in a channel not archived. */
export function mayReply(conversation: ConversationEntry, verbs: Verbs): boolean {
  return !conversation.archived && (verbs === null || verbs.has("comment"));
}

/** Whether `@channel` and `@here` are the person's to use here. */
export function mayMentionAll(conversation: ConversationEntry, verbs: Verbs): boolean {
  return conversation.kind !== "direct" && verbs !== null && verbs.has(MENTION_ALL);
}

/** Messages the server holds: not on their way, and not refused. */
function settled(m: MessageView): boolean {
  return m.version > 0 && m.refused === null;
}

/**
 * Where the read mark should go now the person has seen `messages`: the newest one the server
 * holds, if that is past the mark. Ids are `UUIDv7`, so later ones sort after (decision 0057).
 */
export function readTarget(messages: readonly MessageView[], readThrough: string | null): string | null {
  const newest = messages.filter(settled).at(-1);
  if (newest === undefined || (readThrough !== null && newest.id <= readThrough)) {
    return null;
  }
  return newest.id;
}

/**
 * Where the read mark goes to mark each message and what follows it unread: the settled message
 * before it, by message. None for the first one held, which cannot be marked this way, or for one
 * not settled. One pass over all of them, for a list of rows (decision 0089).
 */
export function markUnreadTargets(messages: readonly MessageView[]): ReadonlyMap<string, string> {
  const targets = new Map<string, string>();
  let before: string | null = null;
  for (const message of messages) {
    if (!settled(message)) continue;
    if (before !== null) targets.set(message.id, before);
    before = message.id;
  }
  return targets;
}

/** The most link previews shown under one message. */
export const MOST_PREVIEWS = 3;

/** The links in a message's rich text, in order, each once, at most `MOST_PREVIEWS`. */
export function linksIn(body: Record<string, unknown> | null): readonly string[] {
  const found: string[] = [];
  const walk = (node: unknown): void => {
    if (found.length >= MOST_PREVIEWS || typeof node !== "object" || node === null) {
      return;
    }
    const n = node as { marks?: unknown; content?: unknown };
    if (Array.isArray(n.marks)) {
      for (const mark of n.marks as { type?: unknown; attrs?: { href?: unknown } }[]) {
        const href = mark.attrs?.href;
        if (mark.type === "link" && typeof href === "string" && !found.includes(href) && found.length < MOST_PREVIEWS) {
          found.push(href);
        }
      }
    }
    if (Array.isArray(n.content)) {
      for (const child of n.content) walk(child);
    }
  };
  walk(body);
  return found;
}

/** The most people and groups offered after "@". */
const MOST_MENTIONS = 8;

/** The part of the directory a mention is found in: its people and its groups. */
export interface Mentionable {
  readonly people: readonly { readonly id: string; readonly name: string; readonly active: boolean }[];
  readonly groups: readonly { readonly id: string; readonly name: string }[];
}

/**
 * Who can be mentioned for what the person typed after "@": active people other than them and
 * groups, by name, and `@here` and `@channel` where they may use them.
 */
export function mentionCandidates(directory: Mentionable | null, query: string, me: string, all: boolean): readonly MentionCandidate[] {
  const q = query.trim().toLocaleLowerCase();
  const matches = (name: string): boolean => q === "" || name.toLocaleLowerCase().split(/\s+/).some((word) => word.startsWith(q)) || name.toLocaleLowerCase().startsWith(q);
  const found: MentionCandidate[] = [];
  for (const p of directory?.people ?? []) {
    if (p.active && p.id !== me && matches(p.name)) found.push({ kind: "user", id: p.id, label: p.name });
  }
  for (const g of directory?.groups ?? []) {
    if (matches(g.name)) found.push({ kind: "group", id: g.id, label: g.name });
  }
  const shown = found.slice(0, MOST_MENTIONS);
  if (all) {
    for (const kind of ["here", "channel"] as const) {
      if (matches(kind)) shown.push({ kind, id: null, label: kind });
    }
  }
  return shown;
}

/** The person's most recent reactions, newest first. */
export const MOST_RECENT_EMOJI = 18;

/** The recent reactions after using `emoji`. */
export function usedEmoji(recent: readonly string[], emoji: string): readonly string[] {
  return [emoji, ...recent.filter((e) => e !== emoji)].slice(0, MOST_RECENT_EMOJI);
}

/** Every conversation in the person's list, each once: starred, by space, then direct. */
export function everyConversation(list: ConversationList): readonly ConversationEntry[] {
  const seen = new Set<string>();
  const all: ConversationEntry[] = [];
  for (const c of [...list.starred, ...list.spaces.flatMap((s) => s.channels), ...list.direct, ...list.others]) {
    if (!seen.has(c.id)) {
      seen.add(c.id);
      all.push(c);
    }
  }
  return all;
}

/** A `coldline:` link to an object (decision 0027). */
export function objectLink(id: string): string {
  return `coldline:${id}`;
}

/** The object a `coldline:` link names, if it is one. */
export function linkedObject(href: string): string | null {
  const match = /^coldline:([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/i.exec(href.trim());
  return match?.[1]?.toLowerCase() ?? null;
}
