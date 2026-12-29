import assert from "node:assert/strict";
import { test } from "node:test";

import { droppable, folderKey, folderOf } from "./places.ts";
import type { MailFolder, MailPlace } from "./types.ts";

const own = "box-own";
const at = (folder: MailFolder, mailbox = own): MailPlace => ({ kind: "mailbox", mailbox, folder });

test("conversations drop on the user's own Inbox, Archive, Trash, folders and labels", () => {
  for (const folder of [{ kind: "inbox" }, { kind: "archive" }, { kind: "trash" }, { kind: "folder", id: "f" }, { kind: "label", id: "l" }] as const) {
    assert.equal(droppable(at(folder), own), true, folderKey(folder));
  }
});

test("never on Starred, Sent, Drafts or another mailbox's lists", () => {
  assert.equal(droppable(at({ kind: "starred" }), own), false);
  assert.equal(droppable(at({ kind: "sent" }), own), false);
  assert.equal(droppable({ kind: "drafts" }, own), false);
  assert.equal(droppable(at({ kind: "inbox" }, "support"), own), false);
  assert.equal(droppable(at({ kind: "inbox" }), null), false);
});

test("the Trash is a list of its own, by key", () => {
  assert.deepEqual(folderOf(folderKey({ kind: "trash" })), { kind: "trash" });
});
