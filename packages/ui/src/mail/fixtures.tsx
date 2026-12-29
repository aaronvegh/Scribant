/**
 * Mail's story data, in the spirit of `focus-mail.png`: invented people and mail, at Chat's fixed
 * time, so that screenshots never change. Stories only.
 */

import { fn } from "storybook/test";

import { at, JONAS, LENA, MAYA, PRIYA, SAM, text } from "../chat/fixtures.tsx";
import type { MailReaderHandlers } from "./MailReader.tsx";
import type { MailSettingsHandlers } from "./MailSettingsSheet.tsx";
import type { Mailbox, MailItem, MailNavigationData, MailRow, MailSettingsData, Recipient } from "./types.ts";

export { at, JONAS, LENA, MAYA, PRIYA, SAM, text };

/** A mailbox's audience is its own principal: these stand for them. */
export const SAM_BOX = "0196a1e0-2000-7000-8000-000000000001";
export const SUPPORT_BOX = "0196a1e0-2000-7000-8000-000000000002";
export const LENA_BOX = "0196a1e0-2000-7000-8000-000000000003";
export const SUPPORT = "0196a1e0-3000-7000-8000-000000000002";

export const mine: Mailbox = { id: SAM_BOX, audience: SAM, kind: "personal", user: SAM, address: null, name: null, own: true, unread: 4, delegates: [PRIYA] };
export const support: Mailbox = { id: SUPPORT_BOX, audience: SUPPORT, kind: "role", user: null, address: "support", name: "Support", own: false, unread: 2, delegates: [] };
export const lenas: Mailbox = { id: LENA_BOX, audience: LENA, kind: "personal", user: LENA, address: null, name: null, own: false, unread: 1, delegates: [] };

export const navigation: MailNavigationData = {
  container: "0196a1e0-4000-7000-8000-000000000001",
  mailboxes: [mine, lenas, support],
  folders: [
    { id: "f-clients", name: "Clients", pending: false },
    { id: "f-receipts", name: "Receipts", pending: false },
  ],
  labels: [
    { id: "l-q4", name: "Q4 planning", pending: false },
    { id: "l-legal", name: "Legal", pending: false },
  ],
  drafts: 2,
  atStart: false,
};

export const candidates: readonly Recipient[] = [
  { id: SAM, name: "Sam Ortiz", kind: "person" },
  { id: JONAS, name: "Jonas Weber", kind: "person" },
  { id: MAYA, name: "Maya Chen", kind: "person" },
  { id: PRIYA, name: "Priya Nair", kind: "person" },
  { id: LENA, name: "Lena Marsh", kind: "person" },
  { id: "0196a1e0-5000-7000-8000-000000000001", name: "Platform team", kind: "group" },
  { id: SUPPORT, name: "support@", kind: "mailbox" },
];

export function row(fields: Partial<MailRow> & Pick<MailRow, "conversation" | "from" | "subject" | "at">): MailRow {
  return {
    item: fields.conversation,
    items: [fields.conversation],
    author: fields.from,
    to: [SAM],
    snippet: "",
    count: 1,
    unread: false,
    starred: false,
    importance: null,
    respondBy: null,
    waitingOnMe: null,
    waitingOnOthers: null,
    awaitingDecision: false,
    claim: null,
    labels: [],
    attached: false,
    pending: false,
    refused: null,
    ...fields,
  };
}

export const rows: readonly MailRow[] = [
  row({
    conversation: "m1",
    from: MAYA,
    subject: "Contract renewal: two clauses to settle",
    snippet: "Legal flagged the indemnity cap and the renewal notice period. Can you approve the revised wording?",
    at: at(9, 48),
    unread: true,
    count: 3,
    importance: "high",
    awaitingDecision: true,
    labels: ["l-legal"],
  }),
  row({ conversation: "m2", from: JONAS, subject: "Q4 roadmap review", snippet: "Notes from Tuesday, and the three things we still need to decide.", at: at(8, 15), unread: true, respondBy: at(17, 0, 2), waitingOnMe: at(17, 0, 2), labels: ["l-q4"] }),
  row({ conversation: "m3", from: PRIYA, subject: "Offsite: travel and rooms", snippet: "Booked the rooms for the 3rd. Trains are in the doc.", at: at(16, 2, -1), starred: true }),
  row({ conversation: "m4", from: LENA, subject: "Invoice 2026-118", snippet: "Attached the November invoice for the design work.", at: at(11, 30, -3), attached: true }),
  row({ conversation: "m5", from: JONAS, subject: "Welcome to the team, Maya", snippet: "Please say hello to Maya, who joins platform this week.", at: at(10, 0, -12), count: 6 }),
];

export const supportRows: readonly MailRow[] = [
  row({ conversation: "s1", from: LENA, to: [SUPPORT], subject: "Can't sign in on my new phone", snippet: "It says the device isn't enrolled.", at: at(13, 40), unread: true }),
  row({
    conversation: "s2",
    from: MAYA,
    to: [SUPPORT],
    subject: "Export of last year's mail",
    snippet: "Is there a way to export a whole mailbox?",
    at: at(10, 12),
    claim: { mailbox: SUPPORT_BOX, by: JONAS, done: false, pending: false },
  }),
  row({ conversation: "s3", from: PRIYA, to: [SUPPORT], subject: "Shared calendar", snippet: "Thanks, all sorted.", at: at(15, 5, -1), claim: { mailbox: SUPPORT_BOX, by: SAM, done: true, pending: false } }),
];

function item(fields: Partial<MailItem> & Pick<MailItem, "id" | "from" | "at">): MailItem {
  return {
    conversation: "m1",
    author: fields.from,
    to: [SAM],
    cc: [],
    bcc: [],
    subject: "Contract renewal: two clauses to settle",
    body: text("Hello"),
    attachments: [],
    replyTo: null,
    forwarded: null,
    auto: null,
    importance: null,
    respondBy: null,
    approval: false,
    decisions: [],
    claims: [],
    read: true,
    starred: false,
    labels: ["l-legal"],
    filed: [],
    receipts: [],
    pending: false,
    refused: null,
    ...fields,
  };
}

/** The conversation in `focus-mail.png`'s reading pane. */
export const conversation: readonly MailItem[] = [
  item({ id: "m1", from: MAYA, at: at(16, 20, -2), cc: [JONAS], body: text("Hi Sam,", "The renewal is due on 1 December. Legal have two changes. I'll send the wording once they're settled.") }),
  item({
    id: "m1b",
    from: SAM,
    to: [MAYA],
    cc: [JONAS],
    at: at(9, 2, -1),
    body: text("Thanks Maya. Send it over when it's ready and I'll look the same day."),
    receipts: [{ reader: MAYA, at: at(9, 30, -1) }],
  }),
  item({
    id: "m1c",
    from: MAYA,
    cc: [JONAS],
    at: at(9, 48),
    read: false,
    importance: "high",
    approval: true,
    respondBy: at(17, 0, 1),
    body: text(
      "Hi Sam,",
      "Legal flagged two clauses: the indemnity cap, which moves from 12 to 18 months of fees, and the renewal notice, from 30 to 60 days.",
      "Can you approve the revised wording so I can send it back to them tomorrow?",
      "Thanks, Maya",
    ),
  }),
];

export const settings: MailSettingsData = {
  signatures: [{ mailbox: SAM_BOX, body: text("Sam Ortiz", "Head of Platform") }],
  templates: [
    { id: "t1", name: "Thanks, will reply", subject: null, body: text("Thanks, I've got this and will reply by the end of the week.") },
    { id: "t2", name: "Weekly update", subject: "Platform: this week", body: text("Shipped:", "Next:", "Blocked:") },
  ],
  rules: [
    { id: "r1", from: [LENA], subject: null, mailbox: null, folder: "f-receipts", label: null, star: false, read: true },
    { id: "r2", from: [], subject: "roadmap", mailbox: null, folder: null, label: "l-q4", star: true, read: false },
  ],
  away: null,
  forwarding: [],
  pending: false,
};

export function readerHandlers(): MailReaderHandlers {
  return {
    onReply: fn(),
    onForward: fn(),
    onFile: fn(),
    onDelete: fn(),
    onStar: fn(),
    onMarkUnread: fn(),
    onLabel: fn(),
    onDecide: fn(),
    onClaim: fn(),
    onDone: fn(),
    onDiscuss: fn(),
    onDiscard: fn(),
    onBack: fn(),
  };
}

export function settingsHandlers(): MailSettingsHandlers {
  return {
    onSignature: fn(),
    onTemplate: fn(),
    onDeleteTemplate: fn(),
    onRule: fn(),
    onDeleteRule: fn(),
    onAway: fn(),
    onForwarding: fn(),
    onTag: fn(),
    onDeleteTag: fn(),
    onDelegate: fn(),
  };
}
