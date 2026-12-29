import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import type { NotificationView } from "@scribant/bridge";
import { makeBundles, type Message } from "@scribant/ui/strings";

import type { ObjectView } from "@scribant/bridge";

import { ownName } from "./accounts.ts";
import { alertFor, burstAlert, placeStep, unreadCount } from "./notifications.ts";

const [english] = makeBundles(["en"], { en: [readFileSync(new URL("../locales/en/app.ftl", import.meta.url), "utf8")] }, (e) => {
  throw e;
});

function words(message: Message | string): string {
  if (typeof message === "string") {
    return message;
  }
  assert.ok(english);
  const found = english.getMessage(message.id);
  assert.ok(found?.value, `no message ${message.id}`);
  return english.formatPattern(found.value, message.args ?? null);
}

const base: NotificationView = {
  id: "n",
  object: "o",
  trigger: "mention",
  app: null,
  actor: "p",
  title: null,
  text: null,
  alert: true,
  read: false,
  at: "",
  pending: false,
};

const said = (n: NotificationView, actor: string | null) => {
  const alert = alertFor(n, { actor, object: "Roadmap", place: "Roadmap" });
  return [words(alert.title), words(alert.body)];
};

test("a mention or a share names who and what, or says so without them", () => {
  assert.deepEqual(said(base, "Ada"), ["Ada mentioned you", "in Roadmap"]);
  assert.deepEqual(said(base, null), ["You were mentioned", "in Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "share" }, "Ada"), ["Ada shared something with you", "Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "share" }, null), ["Something was shared with you", "Roadmap"]);
});

test("a message, a reply and new activity name who and where", () => {
  assert.deepEqual(said({ ...base, trigger: "message" }, "Ada"), ["Ada sent you a message", "in Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "message" }, null), ["You have a new message", "in Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "reply" }, "Ada"), ["Ada replied in a thread", "in Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "reply" }, null), ["New reply in a thread", "in Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "activity" }, "Ada"), ["Ada posted", "in Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "activity" }, null), ["New message", "in Roadmap"]);
});

test("mail names who sent it, with its subject", () => {
  assert.deepEqual(said({ ...base, trigger: "mail" }, "Ada"), ["Ada sent you mail", "Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "mail" }, null), ["You have new mail", "Roadmap"]);
});

test("a reminder shows the message, and a message not sent says where its draft is", () => {
  assert.deepEqual(said({ ...base, trigger: "reminder" }, "Ada"), ["Reminder", "Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "not_sent" }, "Ada"), [
    "Your scheduled message wasn't sent",
    "It's still a draft in Roadmap",
  ]);
});

test("an app's notification shows its own title and text", () => {
  assert.deepEqual(said({ ...base, trigger: "app", title: "Build failed", text: "main is red" }, "Ada"), ["Build failed", "main is red"]);
  assert.deepEqual(said({ ...base, trigger: "app" }, null), ["An app notified you", "Roadmap"]);
  assert.deepEqual(said({ ...base, trigger: "somethingNew" }, null), ["New notification", "Roadmap"]);
});

test("a burst is one alert saying how many, with the newest under it", () => {
  const newest = alertFor(base, { actor: "Ada", object: "Roadmap", place: "Roadmap" });
  assert.equal(burstAlert(1, newest, words), newest);
  const burst = burstAlert(3, newest, words);
  assert.deepEqual([words(burst.title), words(burst.body)], ["3 new notifications", "Ada mentioned you"]);
});

test("the badge counts what is unread in every org", () => {
  assert.equal(unreadCount([[base, { ...base, read: true }], [base], []]), 2);
  assert.equal(unreadCount([]), 0);
});

const object = (typeName: string, parent: string | null, body: Record<string, unknown>): ObjectView =>
  ({ id: "x", typeName, parent, body }) as unknown as ObjectView;

void test("an alert says where it is by the nearest named container, as a message's channel (decision 0048)", () => {
  assert.deepEqual(placeStep(object("coldline.chat.message", "c", { text: "hi" }), ownName), { kind: "up", parent: "c" });
  assert.deepEqual(placeStep(object("coldline.chat.channel", "s", { name: "home" }), ownName), { kind: "named", name: "home" });
  assert.deepEqual(placeStep(object("coldline.chat.direct", "s", {}), ownName), { kind: "direct" });
  assert.deepEqual(placeStep(object("coldline.space", null, {}), ownName), { kind: "nameless" });
  assert.deepEqual(placeStep(null, ownName), { kind: "nameless" });
  const mention = alertFor(base, { actor: "Ada", object: "Untitled", place: "home" });
  assert.equal(words(mention.body), "in home");
  // A direct conversation has no name: the title says it all.
  const direct = alertFor({ ...base, trigger: "message" }, { actor: "Ada", object: "Untitled", place: null });
  assert.equal(words(direct.title), "Ada sent you a message");
  assert.equal(words(direct.body), "");
  assert.equal(words(alertFor({ ...base, trigger: "not_sent" }, { actor: null, object: "Untitled", place: null }).body), "It's still a draft");
});
