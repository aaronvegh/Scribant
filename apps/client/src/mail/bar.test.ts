import { strict as assert } from "node:assert";
import { test } from "node:test";

import type { MailNavigationData } from "@scribant/ui";

import { conversationBar } from "./bar.ts";
import type { ConversationActions, ReadingState } from "./Conversation.tsx";

/** Words as their message ids, with any label after a colon. */
const t = (id: unknown, args?: Record<string, unknown>): string => (args?.label === undefined ? String(id) : `${String(id)}:${String(args.label)}`);

const nav: MailNavigationData = {
  container: null,
  mailboxes: [],
  folders: [
    { id: "f1", name: "Contracts", pending: false },
    { id: "f2", name: "Receipts", pending: false },
  ],
  labels: [
    { id: "l1", name: "Legal", pending: false },
    { id: "l2", name: "Later", pending: false },
  ],
  drafts: 0,
  atStart: true,
};

const inbox: ReadingState = { starred: false, archivable: true, filed: null, labelled: ["l1"], replying: true };

/** Runs whatever the bar's entry does, and says what the conversation was asked. */
function running(): { readonly done: string[]; readonly act: (run: (a: ConversationActions) => void) => void } {
  const done: string[] = [];
  const actions: ConversationActions = {
    reply: (everyone) => done.push(everyone ? "reply all" : "reply"),
    forward: () => done.push("forward"),
    archive: () => done.push("archive"),
    markUnread: () => done.push("unread"),
    star: () => done.push("star"),
    file: (folder) => done.push(`file ${folder}`),
    delete: () => done.push("delete"),
    label: (label, on) => done.push(`label ${label} ${String(on)}`),
    discuss: () => done.push("discuss"),
  };
  return { done, act: (run) => run(actions) };
}

test("a conversation in the Inbox has Archive and Delete in the bar, and the rest in its menu with folders and labels as submenus", () => {
  const { done, act } = running();
  const bar = conversationBar(inbox, nav, t as never, act);
  assert.deepEqual(
    bar.items.map((i) => [i.id, i.title]),
    [
      ["archive", "mail-command-archive"],
      ["delete", "mail-command-delete"],
    ],
  );
  assert.deepEqual(
    bar.menu.map((m) => m.id),
    ["reply-all", "forward", "star", "unread", "move", "labels", "discuss"],
  );
  const move = bar.menu.find((m) => m.id === "move");
  assert.deepEqual(move?.items?.map((i) => [i.id, i.title, i.enabled]), [
    ["folder.f1", "Contracts", true],
    ["folder.f2", "Receipts", true],
  ]);
  // A label on it is offered to remove, one not on it to add.
  const labels = bar.menu.find((m) => m.id === "labels");
  assert.deepEqual(labels?.items?.map((i) => i.title), ["mail-command-label-remove:Legal", "mail-command-label-add:Later"]);
  for (const item of bar.items) item.run();
  for (const entry of bar.menu) for (const one of [entry, ...(entry.items ?? [])]) one.run?.();
  assert.deepEqual(done, ["archive", "delete", "reply all", "forward", "star", "unread", "file f1", "file f2", "label l1 false", "label l2 true", "discuss"]);
});

test("filed, it moves back to the Inbox; in the Trash, Delete deletes for good; its own folder cannot be chosen", () => {
  const { done, act } = running();
  const filed = conversationBar({ ...inbox, filed: "f2", starred: true }, nav, t as never, act);
  assert.deepEqual(filed.items.map((i) => i.id), ["inbox", "delete"]);
  assert.equal(filed.menu.find((m) => m.id === "star")?.title, "mail-command-unstar");
  assert.equal(filed.menu.find((m) => m.id === "move")?.items?.find((i) => i.id === "folder.f2")?.enabled, false);
  filed.items[0]?.run();
  assert.deepEqual(done, ["file inbox"]);
  const trash = conversationBar({ ...inbox, filed: "trash" }, nav, t as never, act);
  assert.equal(trash.items.find((i) => i.id === "delete")?.title, "mail-command-delete-forever");
});

test("a conversation not read in a mailbox cannot be filed, and with no folders or labels there are no submenus; nothing open has no bar", () => {
  const { act } = running();
  const found = conversationBar({ ...inbox, archivable: false }, { ...nav, labels: [] }, t as never, act);
  assert.deepEqual(found.items, []);
  assert.deepEqual(found.menu.map((m) => m.id), ["reply-all", "forward", "star", "unread", "discuss"]);
  assert.deepEqual(conversationBar(null, nav, t as never, act), { items: [], menu: [] });
});

test("mail only machines sent has no reply box, so Reply heads the menu", () => {
  const { act, done } = running();
  const bar = conversationBar({ ...inbox, replying: false }, nav, t as never, act);
  assert.deepEqual(bar.menu.slice(0, 2).map((m) => m.id), ["reply", "reply-all"]);
  bar.menu[0]?.run?.();
  assert.deepEqual(done, ["reply"]);
});
