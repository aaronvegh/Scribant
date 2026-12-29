import assert from "node:assert/strict";
import { test } from "node:test";

import { columnMessage, type ColumnMessage } from "./columns.ts";

void test("what one page tells the other is read back as it was", () => {
  const messages: ColumnMessage[] = [
    { kind: "hello" },
    { kind: "show", account: "a", app: "mail", location: "{}" },
    { kind: "follow", account: "a", app: "chat", location: "{}" },
    { kind: "open", account: "a", object: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162", fromSearch: false },
    { kind: "open", account: "a", object: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162", fromSearch: true },
    { kind: "discuss", account: "a", people: ["p"], body: { text: "x" } },
  ];
  for (const message of messages) assert.deepEqual(columnMessage(structuredClone(message)), message);
});

void test("anything else is no message", () => {
  for (const value of [null, 1, "show", {}, { kind: "elsewhere" }, { kind: "show", account: "a", app: "mail" }, { kind: "open", account: 1, object: "x" }, { kind: "follow", account: "a", app: "mail", location: "x".repeat(64 * 1024 + 1) }, { kind: "discuss", account: "a", people: "p" }, { kind: "discuss", account: "a", people: Array.from({ length: 101 }, () => "p") }]) {
    assert.equal(columnMessage(value), null, JSON.stringify(value)?.slice(0, 80));
  }
});
