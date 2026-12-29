import { strict as assert } from "node:assert";
import { test } from "node:test";

import { isMessageWindow, messageAddress, messageWindow, readOnShowing, runCommand } from "./message.ts";

const ACCOUNT = "0196a1e0-1000-7000-8000-000000000001";
const CONVERSATION = "0196a1e0-2000-7000-8000-000000000002";
const MAILBOX = "0196a1e0-3000-7000-8000-000000000003";

test("a message window's address names its account and conversation, and the mailbox if there is one", () => {
  assert.deepEqual(messageAddress(`#account=${ACCOUNT}&conversation=${CONVERSATION}&mailbox=${MAILBOX}`), { account: ACCOUNT, conversation: CONVERSATION, mailbox: MAILBOX });
  assert.deepEqual(messageAddress(`#account=${ACCOUNT}&conversation=${CONVERSATION}`), { account: ACCOUNT, conversation: CONVERSATION, mailbox: null });
  for (const bad of ["", "#", `#account=${ACCOUNT}`, `#conversation=${CONVERSATION}`, `#account=&conversation=${CONVERSATION}`]) {
    assert.equal(messageAddress(bad), null, bad);
  }
});

test("a message window is named by its conversation, as the shell names it", () => {
  assert.equal(messageWindow(CONVERSATION), `message-${CONVERSATION}`);
  assert.equal(isMessageWindow(messageWindow(CONVERSATION)), true);
  for (const other of [null, "main", "settings", `compose-${CONVERSATION}`]) assert.equal(isMessageWindow(other), false, String(other));
});

test("the menu bar's Mail commands act on the window's conversation", () => {
  const done: string[] = [];
  const actions = {
    reply: (everyone: boolean) => done.push(everyone ? "reply all" : "reply"),
    forward: () => done.push("forward"),
    archive: () => done.push("archive"),
    markUnread: () => done.push("unread"),
    star: () => done.push("star"),
    file: (folder: string) => done.push(`file ${folder}`),
    delete: () => done.push("delete"),
    label: (label: string, on: boolean) => done.push(`label ${label} ${String(on)}`),
    discuss: () => done.push("discuss"),
  };
  const write = () => done.push("new");
  for (const id of ["new", "reply", "reply-all", "forward", "archive", "unread", "star"]) assert.equal(runCommand(id, actions, write), true, id);
  assert.deepEqual(done, ["new", "reply", "reply all", "forward", "archive", "unread", "star"]);
  assert.equal(runCommand("go-to", actions, write), false);
  assert.equal(done.length, 7);
});

test("an open conversation reads what is unread as it is first shown, and leaves what is marked unread after", () => {
  const shown = new Set<string>();
  // It opens on one read item and one unread.
  assert.deepEqual(readOnShowing([{ id: "a", read: true }, { id: "b", read: false }], shown), ["b"]);
  // Marked read, nothing more is asked.
  assert.deepEqual(readOnShowing([{ id: "a", read: true }, { id: "b", read: true }], shown), []);
  // The person marks each unread from the list while it is open: both stay unread.
  assert.deepEqual(readOnShowing([{ id: "a", read: false }, { id: "b", read: false }], shown), []);
  // A reply arrives while it is open: read, as they are looking at it.
  assert.deepEqual(readOnShowing([{ id: "a", read: false }, { id: "b", read: false }, { id: "c", read: false }], shown), ["c"]);
});
