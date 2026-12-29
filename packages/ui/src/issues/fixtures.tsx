/**
 * Issues' story data, after the mockups: Harbor's bugs, with invented people and issues, at
 * Chat's fixed time.
 */

import { fn } from "storybook/test";

import { at, JONAS, LENA, MAYA, people, PRIYA, SAM, text } from "../chat/fixtures.tsx";
import type { IssueCommentShown, IssueDetailHandlers } from "./IssueDetail.tsx";
import type { IssueFiles } from "./IssueSheets.tsx";
import type { IssueEvent } from "./places.ts";
import type { IssueList, IssueMilestone, IssueReports, IssueSummary } from "./types.ts";

export { people };

const LIST = "0196b000-0000-7000-8000-000000000001";

function milestone(id: string, name: string, due: string | null, open: number, done: number, closed = false): IssueMilestone {
  return { id, name, due, closed, open, done, version: 1, pending: false };
}

export const list: IssueList = {
  id: LIST,
  space: "space-engineering",
  spaceName: "Engineering",
  name: "Harbor bugs",
  key: "BUG",
  description: "Bugs in Harbor, the Mac and iPhone app.",
  components: ["Sync engine", "Mail gateway", "Chat", "Docs"],
  milestones: [milestone("m02", "Release 0.2", "2026-11-06", 0, 9, true), milestone("m03", "Release 0.3", "2026-12-04", 8, 6), milestone("m04", "Release 0.4", null, 5, 0)],
  counts: { triage: 2, open: 7, progress: 5, fixed: 15, wontfix: 1 },
  assignedToMe: 3,
  unassigned: 2,
  componentCounts: [
    { name: "Sync engine", open: 3 },
    { name: "Mail gateway", open: 3 },
    { name: "Chat", open: 2 },
    { name: "Docs", open: 2 },
  ],
  version: 4,
  pending: false,
};

/** A second list, for the list chooser. */
export const otherList: IssueList = { ...list, id: "0196b000-0000-7000-8000-000000000002", name: "Website", key: "WEB", components: [], milestones: [], componentCounts: [] };

export const spaces = [
  { id: "space-engineering", name: "Engineering" },
  { id: "space-support", name: "Support" },
];

function issue(fields: Partial<IssueSummary> & Pick<IssueSummary, "id" | "number" | "title" | "status">): IssueSummary {
  return {
    list: LIST,
    key: `BUG-${String(fields.number)}`,
    severity: "medium",
    assignee: null,
    reporter: SAM,
    component: null,
    milestone: "m03",
    createdAt: at(10, 0, -9),
    modifiedAt: at(10, 0, -1),
    comments: 0,
    attachments: 0,
    version: 3,
    pending: false,
    ...fields,
  };
}

/** BUG-142, in progress, with comments and a history. */
export const bug142 = issue({ id: "i142", number: 142, title: "Sync stalls after the Mac wakes from sleep", status: "progress", severity: "high", assignee: JONAS, component: "Sync engine", reporter: LENA, comments: 2 });
/** BUG-151, fixed. */
export const bug151 = issue({ id: "i151", number: 151, title: "PDF export drops tables", status: "fixed", assignee: MAYA, component: "Docs", comments: 1 });

export const issues: readonly IssueSummary[] = [
  bug142,
  bug151,
  issue({ id: "i139", number: 139, title: "Thread reply count wrong after an edit", status: "open", assignee: PRIYA, component: "Chat" }),
  issue({ id: "i137", number: 137, title: "Mail import drops inline images", status: "open", severity: "low", assignee: SAM, component: "Mail gateway" }),
  issue({ id: "i133", number: 133, title: "Outbound mail lands in spam at Outlook", status: "progress", severity: "high", assignee: SAM, component: "Mail gateway", comments: 4 }),
  issue({ id: "i131", number: 131, title: "Search misses document titles with accents", status: "open", severity: "low", assignee: MAYA, component: "Docs" }),
  issue({ id: "i128", number: 128, title: "Attachments over 2 GB start again at 99%", status: "open", severity: "critical", assignee: JONAS, component: "Sync engine", comments: 1 }),
  issue({ id: "i120", number: 120, title: "Low-contrast icons in Night shift", status: "fixed", severity: "low", assignee: PRIYA, component: "Chat" }),
];

export const triage: readonly IssueSummary[] = [
  issue({ id: "i155", number: 155, title: "Quarantine shows the wrong sender for forwarded mail", status: "triage", severity: null, component: "Mail gateway", milestone: null, reporter: MAYA, createdAt: at(11, 40) }),
  issue({ id: "i154", number: 154, title: "Board cards don't update after a status change", status: "triage", severity: null, milestone: null, reporter: PRIYA, createdAt: at(9, 15) }),
];

export const descriptions: Readonly<Record<string, unknown>> = {
  i142: text("After sleeping for more than 30 minutes on Wi-Fi, the app shows “Connecting…” and new messages don't appear until it is opened again.", "Seen on macOS 26.1 with Scribant 0.2.4."),
  i155: text("A forwarded message held in quarantine shows the forwarder as the sender, not the original sender."),
};

export const comments: Readonly<Record<string, readonly IssueCommentShown[]>> = {
  i142: [
    { id: "c1", author: JONAS, createdAt: at(16, 20, -1), edited: false, body: text("I can reproduce it: the connection isn't opened again after wake."), attachments: [], version: 1, pending: false },
    { id: "c2", author: SAM, createdAt: at(9, 2), edited: true, body: text("Three customers have written in about this one. Is the fix in 0.3?"), attachments: [], version: 2, pending: false },
  ],
};

export const histories: Readonly<Record<string, readonly IssueEvent[]>> = {
  i142: [
    { kind: "filed", at: at(9, 12, -9), by: LENA },
    { kind: "severity", at: at(10, 4, -8), by: MAYA, severity: "high" },
    { kind: "assigned", at: at(10, 4, -8), by: MAYA, to: JONAS },
    { kind: "status", at: at(10, 4, -8), by: MAYA, status: "open" },
    { kind: "status", at: at(9, 40, -1), by: JONAS, status: "progress" },
  ],
  i155: [{ kind: "filed", at: at(11, 40), by: MAYA }],
};

export const handlers: IssueDetailHandlers = {
  onStatus: fn(),
  onSeverity: fn(),
  onComponent: fn(),
  onMilestone: fn(),
  onAssign: fn(),
  onEdit: fn(),
  onDiscuss: fn(),
  onEditComment: fn(),
  onDeleteComment: fn(),
};

export const noFiles: IssueFiles = { attachments: [], onAttach: fn(), onPasteFiles: fn(), onRemove: fn() };


/** The support tickets that report each issue (decision 0106): one customer's mail the user
 * cannot read. */
export const reports: Readonly<Record<string, IssueReports>> = {
  [bug142.id]: {
    waiting: 3,
    tickets: [
      { ticket: "SUPPORT-318", status: "open", customer: "Dana Whitfield", conversation: "t1" },
      { ticket: "SUPPORT-321", status: "waiting", customer: "Marco Ruiz", conversation: "t2" },
      { ticket: "SUPPORT-326", status: "new", customer: null, conversation: null },
    ],
    onOpen: fn(),
  },
  [bug151.id]: {
    waiting: 1,
    tickets: [{ ticket: "SUPPORT-301", status: "waiting", customer: "Tom Becker", conversation: "t4" }],
    onOpen: fn(),
  },
};
