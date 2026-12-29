/** Home's invented day, for its stories and the mockups: at Chat's fixed time. Stories only. */

import { Bug, FileText, Mail, MessageCircle } from "lucide-react";

import { at } from "../chat/fixtures.tsx";
import type { HomeConversation, HomeData, HomeDocument, HomeIssue, HomeMailItem } from "./types.ts";

export const apps = {
  chat: { id: "chat", name: "Chat", icon: MessageCircle, color: "teal" },
  mail: { id: "mail", name: "Mail", icon: Mail, color: "blue" },
  issues: { id: "issues", name: "Issues", icon: Bug, color: "pink" },
  docs: { id: "docs", name: "Docs", icon: FileText, color: "amber" },
} as const;

const mail = (fields: Partial<HomeMailItem> & Pick<HomeMailItem, "key" | "subject" | "from">): HomeMailItem => ({
  app: "mail",
  org: null,
  at: at(9, 0),
  unread: false,
  waitingOnMe: null,
  waitingOnOthers: null,
  awaitingDecision: false,
  ticket: null,
  ...fields,
});

export const chat = (fields: Partial<HomeConversation> & Pick<HomeConversation, "key" | "title">): HomeConversation => ({
  app: "chat",
  org: null,
  at: at(10, 0),
  direct: false,
  unread: 0,
  mentions: 0,
  ...fields,
});

export const budget = mail({ key: "budget", subject: "Q4 hosting budget", from: "Priya Nair", unread: true, awaitingDecision: true, waitingOnMe: at(17, 0) });
const contract = mail({ key: "contract", subject: "Contract renewal: two clauses to settle", from: "Maya Chen", unread: true, waitingOnMe: at(17, 0, 1), at: at(9, 48) });
const platform = chat({ key: "platform", title: "#platform-dev", unread: 12, mentions: 2, at: at(13, 40) });
export const jonas = chat({ key: "jonas", title: "Jonas Weber", direct: true, unread: 1, at: at(11, 5) });
export const design = chat({ key: "design", title: "#design", unread: 4, at: at(12, 20) });
const offsite = mail({ key: "offsite", subject: "Offsite: travel and rooms", from: "Sam Ortiz", waitingOnOthers: at(12, 0, 2), at: at(16, 2, -1) });
export const invoice = mail({ key: "invoice", subject: "Invoice 2026-118", from: "Lena Marsh", at: at(11, 30, -3) });
const sync = mail({ key: "sync", subject: "Sync stops after the Mac sleeps", from: "Dana Whitfield", at: at(9, 31), ticket: { prefix: "SUPPORT", number: 318, status: "open", priority: "high" } });
const invoiceAddress = mail({
  key: "address",
  subject: "Invoice address needs changing",
  from: "Ines Okafor",
  at: at(11, 5, -1),
  ticket: { prefix: "SUPPORT", number: 309, status: "waiting", priority: "normal" },
});

const issue = (fields: Partial<HomeIssue> & Pick<HomeIssue, "key" | "title" | "issueKey">): HomeIssue => ({
  app: "issues",
  org: null,
  at: at(10, 0),
  status: "open",
  severity: null,
  list: "Bugs",
  ...fields,
});

const doc = (fields: Partial<HomeDocument> & Pick<HomeDocument, "key" | "title">): HomeDocument => ({
  app: "docs",
  org: null,
  at: at(10, 0),
  kind: "document",
  where: "Platform › Releases",
  ...fields,
});

const sleepBug = issue({ key: "bug-142", title: "Sync stops after the Mac sleeps", issueKey: "BUG-142", status: "progress", severity: "critical", at: at(13, 12) });
const badge = issue({ key: "bug-151", title: "Unread badge stays after reading on the iPhone", issueKey: "BUG-151", severity: "medium", at: at(16, 40, -1) });
const pricing = issue({ key: "web-27", title: "Pricing page copy for the 0.3 release", issueKey: "WEB-27", list: "Website", at: at(9, 15, -2) });
export const plan = doc({ key: "plan", title: "Release 0.3 plan", at: at(13, 5) });
const notes = doc({ key: "notes", title: "Release notes for customers.docx", kind: "file", at: at(10, 20) });
const runbook = doc({ key: "runbook", title: "On-call runbook", where: "Platform › Runbooks", at: at(17, 30, -1) });

export const data: HomeData = {
  needsYou: [budget, contract, platform],
  unread: [platform, design, jonas],
  waitingOnMe: [budget, contract],
  tickets: [sync, invoiceAddress],
  issues: [sleepBug, badge, pricing],
  waitingOnOthers: [offsite],
  documents: [plan, notes, runbook],
  starred: [design, invoice],
};
