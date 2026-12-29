/**
 * The Issues app's data as its components take it (spec 8.11, decision 0104): the shapes of the
 * client core's views, which the bridge carries, so the app passes them straight through.
 */

export type IssueStatus = "triage" | "open" | "progress" | "fixed" | "wontfix";

export type Severity = "low" | "medium" | "high" | "critical";

export const STATUSES: readonly IssueStatus[] = ["triage", "open", "progress", "fixed", "wontfix"];
export const SEVERITIES: readonly Severity[] = ["low", "medium", "high", "critical"];

/** Whether `status` is done with: fixed, or closed without a fix. */
export function isDone(status: string): boolean {
  return status === "fixed" || status === "wontfix";
}

/** A milestone of a list. */
export interface IssueMilestone {
  readonly id: string;
  /** "Release 0.3". */
  readonly name: string;
  /** When it is due, as a date (`2026-12-04`), if it has one. */
  readonly due: string | null;
  readonly closed: boolean;
  /** Its issues not yet done, and those done. */
  readonly open: number;
  readonly done: number;
  readonly version: number;
  readonly pending: boolean;
}

/** How many of a list's issues are in each status. */
export interface IssueCounts {
  readonly triage: number;
  readonly open: number;
  readonly progress: number;
  readonly fixed: number;
  readonly wontfix: number;
}

/** An issue list, with its milestones and counts. */
export interface IssueList {
  readonly id: string;
  readonly space: string;
  readonly spaceName: string | null;
  readonly name: string;
  /** "BUG", which its issues' keys start with. */
  readonly key: string;
  readonly description: string | null;
  readonly components: readonly string[];
  readonly milestones: readonly IssueMilestone[];
  readonly counts: IssueCounts;
  readonly assignedToMe: number;
  readonly unassigned: number;
  readonly componentCounts: readonly { readonly name: string; readonly open: number }[];
  readonly version: number;
  readonly pending: boolean;
}

/** A space a list can be made in. */
export interface IssueSpace {
  readonly id: string;
  readonly name: string;
}

/** An issue as a list shows it. */
export interface IssueSummary {
  readonly id: string;
  readonly list: string;
  /** "BUG-142"; for one not yet numbered, the list's key alone. */
  readonly key: string;
  readonly number: number | null;
  readonly title: string;
  readonly status: string;
  readonly severity: string | null;
  readonly assignee: string | null;
  readonly reporter: string;
  readonly component: string | null;
  readonly milestone: string | null;
  readonly createdAt: string;
  readonly modifiedAt: string;
  readonly comments: number;
  readonly attachments: number;
  readonly version: number;
  readonly pending: boolean;
}

/** A comment on an issue. */
export interface IssueComment {
  readonly id: string;
  readonly author: string;
  readonly createdAt: string;
  readonly edited: boolean;
  readonly body: unknown;
  readonly version: number;
  readonly pending: boolean;
}

/** One issue, with what it says and its comments. */
export interface IssueDetailData {
  readonly issue: IssueSummary;
  readonly description: unknown;
  readonly comments: readonly IssueComment[];
}

/** A support ticket that reports an issue, as the issue shows it (decision 0106). */
export interface IssueReportShown {
  /** Its number: "SUPPORT-318". */
  readonly ticket: string;
  /** `new`, `open`, `waiting` or `solved`. */
  readonly status: string;
  /** The customer's name, if the user can read the mail. */
  readonly customer: string | null;
  /** Its conversation, to open in Mail, if the user can read it. */
  readonly conversation: string | null;
}

/** The tickets that report an issue, and how many customers wait on it. */
export interface IssueReports {
  readonly waiting: number;
  readonly tickets: readonly IssueReportShown[];
  /** Opens a ticket's conversation in Mail. */
  readonly onOpen: (conversation: string) => void;
}

/** One change in an issue's history, as the server keeps it. */
export interface IssueChange {
  readonly version: number;
  readonly at: string;
  readonly by: string;
  readonly change: string;
  readonly changes: unknown;
}

/** Which issues the list shows: one of the views, a milestone or a component. */
export type IssueView = "triage" | "open" | "mine" | "unassigned" | "closed";

export type IssuePlace =
  | { readonly kind: "view"; readonly view: IssueView }
  | { readonly kind: "milestone"; readonly id: string }
  | { readonly kind: "component"; readonly name: string };

/** The filters under the list's title. Null is any. */
export interface IssueFilterChoice {
  readonly severity: string | null;
  readonly component: string | null;
  readonly milestone: string | null;
  readonly text: string;
}

export const NO_FILTER: IssueFilterChoice = { severity: null, component: null, milestone: null, text: "" };
