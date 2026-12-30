import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import type { AccountView, ConnectionView, ObjectView } from "@scribant/bridge";
import { makeBundles, type Message } from "@scribant/ui/strings";

import { currentAccount, objectName, refusalText, statusText, switcherOrgs } from "./accounts.ts";
import { describe, refusedCode } from "./errors.ts";

// The messages are read in English, from the app's own .ftl, so these check the words too.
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
  const errors: Error[] = [];
  const text = english.formatPattern(found.value, message.args ?? null, errors);
  assert.deepEqual(errors, [], `formatting ${message.id}`);
  return text;
}

function account(id: string, over: Partial<AccountView> = {}): AccountView {
  return {
    id,
    orgName: `Org ${id}`,
    orgFingerprint: "00000001ffffffff",
    host: `${id}.example`,
    user: "u",
    userName: "Sam Ortiz",
    device: "d",
    connection: { kind: "live" },
    cursor: 1,
    pending: 0,
    getting: null,
    endsAt: null,
    ...over,
  };
}

test("the switcher's status puts the connection first, then what waits", () => {
  const offline: ConnectionView = { kind: "offline", retryInSeconds: 30, reason: "unreachable" };
  assert.equal(words(statusText(account("a"))), "Up to date");
  assert.equal(words(statusText(account("a", { pending: 2 }))), "2 waiting to send");
  assert.equal(words(statusText(account("a", { connection: offline, pending: 2 }))), "Offline, trying again in 30 s");
  assert.equal(words(statusText(account("a", { connection: { kind: "catchingUp" } }))), "Catching up");
});

test("each org is listed with its colour from its key, and named by its address until the directory names it", () => {
  const orgs = switcherOrgs([account("a"), account("b", { orgName: "", orgFingerprint: "00000002", pending: 1 })], words);
  assert.deepEqual(
    orgs.map((o) => [o.id, o.name, o.color, o.status]),
    [
      ["a", "Org a", "teal", "Up to date"],
      ["b", "b.example", "blue", "1 waiting to send"],
    ],
  );
});

test("the current account is the one wanted while it is here, else the first", () => {
  const list = [account("a"), account("b")];
  assert.equal(currentAccount(list, "b")?.id, "b");
  assert.equal(currentAccount(list, "gone")?.id, "a");
  assert.equal(currentAccount(list, null)?.id, "a");
  assert.equal(currentAccount([], "a"), null);
});

test("an object is called by its name, and a refusal says why", () => {
  const object = (body: Record<string, unknown>) => ({ body }) as unknown as ObjectView;
  const name = (o: ObjectView | null) => words(objectName(o));
  assert.equal(name(object({ name: "Roadmap" })), "Roadmap");
  assert.equal(name(object({ title: "Notes" })), "Notes");
  assert.equal(name(object({})), "Untitled");
  assert.equal(name(null), "something no longer here");
  assert.equal(name(object({ name: "  " })), "Untitled");
  assert.equal(name(object({ subject: "Budget" })), "Budget");
  assert.equal(words(refusalText({ kind: "denied", verb: "edit" })), "You no longer have permission (edit).");
  assert.equal(words(refusalText({ kind: "invalid", errors: ["a", "b"] })), "Not valid: a; b");
  assert.equal(words(refusalText({ kind: "refused", reason: "the channel is archived" })), "Not done: the channel is archived");
});

test("a failed command is told in a sentence, with the core's detail inside it", () => {
  assert.equal(words(describe({ kind: "unreachable", message: "timed out" })), "The server could not be reached. timed out");
  assert.equal(words(describe({ kind: "noAccount", message: "" })), "That account is no longer on this device.");
  assert.equal(words(describe(new Error("boom"))), "Something went wrong on this device: Error: boom");
  // A refusal reads the server's reason once, not "refused" twice.
  assert.equal(words(describe({ kind: "refused", message: "code refused" })), "The server refused: code refused");
  assert.equal(refusedCode({ kind: "refused", message: "refused" }), true);
  assert.equal(refusedCode({ kind: "unreachable", message: "timed out" }), false);
  assert.match(words({ id: "enrol-code-refused" }), /^The server didn't accept this code\./);
});
