import assert from "node:assert/strict";
import { test } from "node:test";

import type { ConversationEntry, DocsItemView, HomeDocument, HomeIssue, HomeMail, HomeOverview } from "@scribant/bridge";

import { homeShown, type HomeSource } from "./home.ts";

const chat = (id: string, at: string, fields: Partial<ConversationEntry> = {}): ConversationEntry => ({
  id,
  kind: "open",
  name: id,
  topic: null,
  space: null,
  spaceName: null,
  participants: [],
  joined: true,
  starred: false,
  archived: false,
  unread: 1,
  mentions: 0,
  readThrough: null,
  lastMessageAt: at,
  last: null,
  pending: false,
  ...fields,
});

const mail = (item: string, fields: Partial<HomeMail> = {}): HomeMail => ({
  conversation: `c-${item}`,
  item,
  mailbox: "box",
  from: "maya",
  author: "maya",
  subject: item,
  snippet: "",
  at: "2026-11-18T09:00:00Z",
  unread: true,
  starred: false,
  waitingOnMe: null,
  waitingOnOthers: null,
  awaitingDecision: false,
  ticket: null,
  pending: false,
  ...fields,
});

const empty: HomeOverview = { needsYou: [], unread: [], waitingOnMe: [], waitingOnOthers: [], tickets: [], issues: [], documents: [], starred: [] };

const source = (account: string, overview: Partial<HomeOverview>, org = true): HomeSource => ({
  account,
  org: org ? { id: account, name: account.toUpperCase(), color: "blue" } : null,
  overview: { ...empty, ...overview },
  person: (who) => ({ name: who === "maya" ? "Maya Chen" : "Someone", color: "teal" }),
  title: (c) => `#${c.name ?? ""}`,
  container: (entry) => (entry.kind === "myFiles" ? "My files" : entry.name),
});

const keys = (items: readonly { key: string }[]) => items.map((i) => i.key.split("\n").join("/"));

test("one org's lists keep its order, named, and open what they show", () => {
  const reply = mail("m2", { waitingOnMe: "2026-11-19T09:00:00Z" });
  const shown = homeShown([
    source(
      "a",
      { needsYou: [{ reason: "reply", mail: reply }, { reason: "unread", conversation: chat("dev", "2026-11-18T10:00:00Z", { mentions: 1 }) }], waitingOnMe: [reply] },
      false,
    ),
  ]);
  assert.deepEqual(keys(shown.data.needsYou), ["a/mail/c-m2", "a/chat/dev"]);
  const [first, second] = shown.data.needsYou;
  assert.equal(first?.app === "mail" && first.from, "Maya Chen");
  assert.equal(second?.app === "chat" && second.title, "#dev");
  assert.equal(first?.org, null);
  // Mail opens at its newest item; a conversation, itself.
  assert.deepEqual(shown.openings.get("a\nmail\nc-m2"), { account: "a", object: "m2" });
  assert.deepEqual(shown.openings.get("a\nchat\ndev"), { account: "a", object: "dev" });
});

test("every org together: approvals, then replies soonest due, then unread, three at most", () => {
  const later = mail("later", { waitingOnMe: "2026-11-20T09:00:00Z" });
  const sooner = mail("sooner", { waitingOnMe: "2026-11-19T09:00:00Z" });
  const approve = mail("approve", { awaitingDecision: true });
  const mention = chat("dev", "2026-11-18T10:00:00Z", { mentions: 1 });
  const shown = homeShown([
    source("a", { needsYou: [{ reason: "reply", mail: later }, { reason: "unread", conversation: mention }] }),
    source("b", { needsYou: [{ reason: "approval", mail: approve }, { reason: "reply", mail: sooner }] }),
  ]);
  assert.deepEqual(keys(shown.data.needsYou), ["b/mail/c-approve", "b/mail/c-sooner", "a/mail/c-later"]);
  assert.equal(shown.data.needsYou[0]?.org?.name, "B");
});

test("every org together: unread and starred newest first, waiting soonest due with the undated last", () => {
  const shown = homeShown([
    source("a", {
      unread: [chat("old", "2026-11-17T10:00:00Z")],
      waitingOnMe: [mail("undated", { awaitingDecision: true })],
      waitingOnOthers: [mail("o-late", { waitingOnOthers: "2026-11-25T09:00:00Z" })],
      starred: [{ kind: "mail", mail: mail("s-old", { at: "2026-11-01T09:00:00Z" }) }],
    }),
    source("b", {
      unread: [chat("new", "2026-11-18T12:00:00Z")],
      waitingOnMe: [mail("due", { waitingOnMe: "2026-11-21T09:00:00Z" })],
      waitingOnOthers: [mail("o-soon", { waitingOnOthers: "2026-11-20T09:00:00Z" })],
      starred: [{ kind: "conversation", conversation: chat("s-new", "2026-11-18T13:00:00Z") }],
    }),
  ]);
  assert.deepEqual(keys(shown.data.unread), ["b/chat/new", "a/chat/old"]);
  assert.deepEqual(keys(shown.data.waitingOnMe), ["b/mail/c-due", "a/mail/c-undated"]);
  assert.deepEqual(keys(shown.data.waitingOnOthers), ["b/mail/c-o-soon", "a/mail/c-o-late"]);
  assert.deepEqual(keys(shown.data.starred), ["b/chat/s-new", "a/mail/c-s-old"]);
});

test("every org together: your tickets most urgent first, waiting on the customer last, then newest", () => {
  const ticket = (number: number, status: string, priority: string) => ({ mailbox: "box", key: "SUPPORT", number, status, priority, at: "2026-11-18T09:00:00Z", issues: [], pending: false });
  const shown = homeShown([
    source("a", {
      tickets: [mail("high-waiting", { ticket: ticket(1, "waiting", "high") }), mail("normal-old", { ticket: ticket(2, "open", "normal"), at: "2026-11-17T09:00:00Z" })],
    }),
    source("b", {
      tickets: [mail("high-open", { ticket: ticket(3, "open", "high") }), mail("normal-new", { ticket: ticket(4, "new", "normal") }), mail("urgent", { ticket: ticket(5, "new", "urgent") })],
    }),
  ]);
  assert.deepEqual(keys(shown.data.tickets), ["b/mail/c-urgent", "b/mail/c-high-open", "a/mail/c-high-waiting", "b/mail/c-normal-new", "a/mail/c-normal-old"]);
  const [first] = shown.data.tickets;
  assert.deepEqual(first?.app === "mail" && first.ticket, { prefix: "SUPPORT", number: 5, status: "new", priority: "urgent" });
});

const issue = (id: string, severity: string | null, modifiedAt: string, status = "open"): HomeIssue => ({
  issue: {
    id,
    list: "l",
    key: `BUG-${id}`,
    number: 1,
    title: id,
    status,
    severity,
    assignee: "me",
    reporter: "maya",
    component: null,
    milestone: null,
    createdAt: modifiedAt,
    modifiedAt,
    comments: 0,
    attachments: 0,
    version: 1,
    pending: false,
    refused: null,
  },
  listName: "Bugs",
});

const opened = (id: string, at: string, path: HomeDocument["path"] = []): HomeDocument => {
  const item: DocsItemView = {
    id,
    parent: null,
    name: id,
    kind: "doc",
    mediaType: null,
    size: null,
    items: null,
    fileVersion: null,
    thumbnail: false,
    owner: "maya",
    created: at,
    modified: at,
    modifiedBy: "maya",
    access: { kind: "space", name: "Platform" },
    checkOut: null,
    starred: false,
    pending: false,
  };
  return { item, path };
};

test("every org together: your issues most severe first, none last, then most lately changed", () => {
  const shown = homeShown([
    source("a", { issues: [issue("high", "high", "2026-11-18T09:00:00Z"), issue("none", null, "2026-11-19T09:00:00Z")] }),
    source("b", { issues: [issue("critical", "critical", "2026-11-17T09:00:00Z"), issue("high-new", "high", "2026-11-19T09:00:00Z")] }),
  ]);
  assert.deepEqual(keys(shown.data.issues), ["b/issues/critical", "b/issues/high-new", "a/issues/high", "a/issues/none"]);
  const [first] = shown.data.issues;
  assert.deepEqual(first?.app === "issues" && [first.issueKey, first.status, first.severity, first.list], ["BUG-critical", "open", "critical", "Bugs"]);
  assert.deepEqual(shown.openings.get("b\nissues\ncritical"), { account: "b", object: "critical" });
});

test("recent documents say where each is, newest first, and at most five across orgs", () => {
  const platform = [
    { id: "s", name: "Platform", kind: "space" as const },
    { id: "f", name: "Releases", kind: "folder" as const },
  ];
  const one = homeShown([source("a", { documents: [opened("plan", "2026-11-18T09:00:00Z", platform), opened("salaries", "2026-11-17T09:00:00Z", [{ id: "m", name: "", kind: "myFiles" }])] }, false)]);
  const [plan, salaries] = one.data.documents;
  assert.equal(plan?.app === "docs" && plan.where, "Platform › Releases");
  assert.equal(salaries?.app === "docs" && salaries.where, "My files");
  const many = homeShown([
    source("a", { documents: [1, 3, 5].map((d) => opened(`a${d}`, `2026-11-1${d}T09:00:00Z`)) }),
    source("b", { documents: [2, 4, 6].map((d) => opened(`b${d}`, `2026-11-1${d}T09:00:00Z`)) }),
  ]);
  assert.deepEqual(keys(many.data.documents), ["b/docs/b6", "a/docs/a5", "b/docs/b4", "a/docs/a3", "b/docs/b2"]);
});
