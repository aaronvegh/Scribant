import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { makeBundles, type Message, type MessageArgs } from "@scribant/ui/strings";

import { contextMenu } from "./contextMenu.ts";

const [english] = makeBundles(["en"], { en: [readFileSync(new URL("../locales/en/app.ftl", import.meta.url), "utf8")] }, (e) => {
  throw e;
});

function t(message: string | Message, args?: MessageArgs): string {
  const id = typeof message === "string" ? message : message.id;
  assert.ok(english);
  const found = english.getMessage(id);
  assert.ok(found?.value, `no message ${id}`);
  return english.formatPattern(found.value, (typeof message === "string" ? args : message.args) ?? null);
}

test("text the person can edit gets the edit menu", () => {
  const menu = contextMenu({ editable: true, selected: false }, t);
  assert.deepEqual(
    menu?.map((e) => (e.kind === "standard" ? e.item : e.kind)),
    ["cut", "copy", "paste", "separator", "selectAll"],
  );
  assert.equal(menu?.[0]?.kind === "standard" && menu[0].label, "Cut");
});

test("selected text that cannot be edited gets Copy alone", () => {
  assert.deepEqual(contextMenu({ editable: false, selected: true }, t), [{ kind: "standard", item: "copy", label: "Copy" }]);
});

test("anywhere else there is no menu at all", () => {
  assert.equal(contextMenu({ editable: false, selected: false }, t), null);
});
