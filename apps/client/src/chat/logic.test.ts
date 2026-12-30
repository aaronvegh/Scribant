import assert from "node:assert/strict";
import { test } from "node:test";

import type { ConversationEntry, DirectoryView, MessageView } from "@scribant/bridge";

import {
  abilities,
  everyConversation,
  linkedObject,
  linksIn,
  markUnreadTargets,
  mayMentionAll,
  mayReply,
  mentionCandidates,
  posting,
  readTarget,
  usedEmoji,
} from "./logic.ts";

const ME = "0196a1e0-0000-7000-8000-000000000001";
const JONAS = "0196a1e0-0000-7000-8000-000000000002";

function message(id: string, fields: Partial<MessageView> = {}): MessageView {
  return {
    id,
    parent: "c",
    author: JONAS,
    createdAt: "2026-11-18T09:00:00Z",
    version: 1,
    edited: false,
    body: null,
    attachments: [],
    alsoInChannel: false,
    notice: null,
    noticeSubject: null,
    noticeText: null,
    replies: 0,
    lastReplyAt: null,
    repliers: [],
    threadMentions: 0,
    reactions: [],
    pinned: false,
    pending: false,
    refused: null,
    reminder: null,
    saved: false,
    ...fields,
  };
}

function conversation(fields: Partial<ConversationEntry> = {}): ConversationEntry {
  return {
    id: "c",
    kind: "open",
    name: "general",
    topic: null,
    space: "s",
    spaceName: "Company",
    participants: [],
    joined: true,
    starred: false,
    archived: false,
    unread: 0,
    mentions: 0,
    readThrough: null,
    lastMessageAt: null,
    last: null,
    pending: false,
    ...fields,
  };
}

const verbs = (...v: string[]): ReadonlySet<string> => new Set(v);

test("a message offers what the conversation's verbs allow, and its author edits it", () => {
  const theirs = message("01", { author: JONAS });
  const mine = message("02", { author: ME });
  // A space member in an announcement channel: react and reply, nothing more.
  assert.deepEqual(abilities(theirs, verbs("view", "comment"), ME, false), { react: true, reply: true, edit: false, delete: false, pin: false });
  // A poster pins; only a manager deletes someone else's message.
  assert.equal(abilities(theirs, verbs("view", "comment", "create_child"), ME, false).pin, true);
  assert.equal(abilities(theirs, verbs("view", "comment", "create_child"), ME, false).delete, false);
  assert.equal(abilities(theirs, verbs("view", "comment", "create_child", "manage"), ME, false).delete, true);
  // The author edits and deletes their own, whatever their verbs.
  assert.deepEqual(abilities(mine, verbs("view"), ME, false), { react: false, reply: false, edit: true, delete: true, pin: false });
  // Not yet known: offered, for the server to decide.
  assert.equal(abilities(theirs, null, ME, false).pin, true);
  // Archived: nothing.
  assert.deepEqual(abilities(mine, verbs("view", "comment", "create_child", "manage"), ME, true), { react: false, reply: false, edit: false, delete: false, pin: false });
  // A notice is never edited or deleted, even by whoever caused it.
  const notice = message("03", { author: ME, notice: "joined" });
  assert.equal(abilities(notice, verbs("manage"), ME, false).edit, false);
  assert.equal(abilities(notice, verbs("manage"), ME, false).delete, false);
});

test("the foot of a conversation follows joining, archiving and posting", () => {
  assert.equal(posting(conversation(), verbs("create_child")), "compose");
  assert.equal(posting(conversation({ joined: false }), verbs("create_child")), "join");
  assert.equal(posting(conversation({ archived: true }), verbs("create_child")), "archived");
  assert.equal(posting(conversation({ kind: "announcement" }), verbs("view", "comment")), "readOnly");
  assert.equal(posting(conversation({ kind: "announcement" }), null), "compose");
  // A direct conversation is never joined; its people are in it.
  assert.equal(posting(conversation({ kind: "direct", joined: false }), verbs("create_child")), "compose");
  assert.equal(mayReply(conversation({ kind: "announcement" }), verbs("comment")), true);
  assert.equal(mayReply(conversation({ archived: true }), verbs("comment")), false);
  assert.equal(mayMentionAll(conversation(), verbs("chat.mention_all")), true);
  assert.equal(mayMentionAll(conversation(), null), false);
  assert.equal(mayMentionAll(conversation({ kind: "direct" }), verbs("chat.mention_all")), false);
});

test("the read mark moves forward to the newest message the server holds", () => {
  const held = [message("01"), message("02"), message("03")];
  assert.equal(readTarget(held, null), "03");
  assert.equal(readTarget(held, "02"), "03");
  assert.equal(readTarget(held, "03"), null);
  // Never backwards, and never to one still on its way or refused.
  assert.equal(readTarget(held, "04"), null);
  assert.equal(readTarget([...held, message("04", { version: 0, pending: true })], "02"), "03");
  assert.equal(readTarget([...held, message("05", { refused: { change: "x", refusal: { kind: "conflict", current: null } } })], "03"), null);
  assert.equal(readTarget([], null), null);
});

test("marking unread moves the mark to the message before", () => {
  const held = [message("01"), message("02", { version: 0 }), message("03")];
  const targets = markUnreadTargets(held);
  assert.equal(targets.get("03"), "01", "past the one still on its way");
  assert.equal(targets.get("01"), undefined, "nothing before the first");
  assert.equal(targets.get("02"), undefined, "not one still on its way");
  assert.equal(targets.size, 1);
});

test("links are found in a message's marks, each once, at most three", () => {
  const link = (href: string) => ({ type: "text", text: href, marks: [{ type: "link", attrs: { href } }] });
  const body = {
    type: "doc",
    content: [
      { type: "paragraph", content: [link("https://a.example"), { type: "text", text: " and " }, link("https://a.example")] },
      { type: "bulletList", content: [{ type: "listItem", content: [{ type: "paragraph", content: [link("coldline:0196a1e0-0000-7000-8000-000000000009")] }] }] },
      { type: "paragraph", content: [link("https://b.example"), link("https://c.example")] },
    ],
  };
  assert.deepEqual(linksIn(body), ["https://a.example", "coldline:0196a1e0-0000-7000-8000-000000000009", "https://b.example"]);
  assert.deepEqual(linksIn(null), []);
});

test("mentions offer active people, groups, and @here and @channel where allowed", () => {
  const directory: DirectoryView = {
    orgId: "o",
    orgName: "Northwind",
    people: [
      { id: ME, name: "Sam Ortiz", active: true },
      { id: JONAS, name: "Jonas Weber", active: true },
      { id: "x", name: "Jo Former", active: false },
    ],
    groups: [{ id: "g", name: "Platform team", everyone: false }],
    mailboxes: [{ audience: "m", id: "mb", user: ME, address: null, name: null, group: null, delegates: [], ticketKey: null }],
    myGroups: [],
    myOrgRoles: [],
    navigation: [],
    home: null,
    wipeDays: null,
  endsAt: null,
  address: null,
  };
  assert.deepEqual(
    mentionCandidates(directory, "jo", ME, false).map((c) => c.label),
    ["Jonas Weber"],
  );
  assert.deepEqual(
    mentionCandidates(directory, "weber", ME, false).map((c) => c.label),
    ["Jonas Weber"],
  );
  assert.deepEqual(
    mentionCandidates(directory, "", ME, true).map((c) => c.kind),
    ["user", "group", "here", "channel"],
  );
  assert.deepEqual(
    mentionCandidates(directory, "cha", ME, true).map((c) => c.kind),
    ["channel"],
  );
  assert.deepEqual(mentionCandidates(null, "", ME, false), []);
});

test("recent emoji keep the newest first, each once", () => {
  assert.deepEqual(usedEmoji(["👍", "🎉"], "🎉"), ["🎉", "👍"]);
  assert.equal(usedEmoji(Array.from({ length: 30 }, (_, i) => String(i)), "x").length, 18);
});

test("every conversation is listed once", () => {
  const a = conversation({ id: "a", starred: true });
  const b = conversation({ id: "b" });
  const d = conversation({ id: "d", kind: "direct" });
  const o = conversation({ id: "o", joined: false });
  const list = { starred: [a], spaces: [{ id: "s", name: "Company", channels: [a, b] }], direct: [d], others: [o], moved: {} };
  assert.deepEqual(everyConversation(list).map((c) => c.id), ["a", "b", "d", "o"]);
});

test("coldline: links name objects", () => {
  assert.equal(linkedObject("coldline:0196A1E0-0000-7000-8000-000000000009"), "0196a1e0-0000-7000-8000-000000000009");
  assert.equal(linkedObject("https://example.com"), null);
  assert.equal(linkedObject("coldline:nope"), null);
});
