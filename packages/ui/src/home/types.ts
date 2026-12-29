/**
 * Home's data, as the app gives it to the page (spec 8.6, decision 0078): its items already named,
 * since each may come from a different org, whose people the page does not know.
 */

import type { GlyphColor } from "@scribant/tokens";

import type { IssueStatus, Severity } from "../issues/types.ts";
import type { TicketPriority, TicketStatus } from "../support/types.ts";

/** The org an item is from, when Home shows every org together. */
export interface HomeOrg {
  readonly id: string;
  readonly name: string;
  readonly color: GlyphColor;
}

/** The apps Home lists items from. */
export type HomeAppId = "chat" | "mail" | "issues" | "docs";

interface HomeItemBase {
  /** Unique on the page, across orgs. */
  readonly key: string;
  /** Set when Home shows every org. */
  readonly org: HomeOrg | null;
  /** The newest message's time, as RFC 3339. */
  readonly at: string | null;
}

/** A channel or direct conversation. */
export interface HomeConversation extends HomeItemBase {
  readonly app: "chat";
  /** Its name: a channel's, or the people in it. */
  readonly title: string;
  readonly direct: boolean;
  readonly unread: number;
  readonly mentions: number;
}

/** A mail conversation, by its newest item. */
export interface HomeMailItem extends HomeItemBase {
  readonly app: "mail";
  readonly subject: string;
  /** Who it is from, named. */
  readonly from: string;
  readonly unread: boolean;
  /** When the user's reply is asked for, if it is. */
  readonly waitingOnMe: string | null;
  /** When others' reply is asked for, if it is. */
  readonly waitingOnOthers: string | null;
  readonly awaitingDecision: boolean;
  /** Its ticket, if it is one assigned to the user (decision 0103). */
  readonly ticket: HomeTicket | null;
}

/** A ticket assigned to the user, as Home shows it. */
export interface HomeTicket {
  /** What its numbers start with: "SUPPORT". */
  readonly prefix: string;
  /** Its number in its mailbox: 318. */
  readonly number: number;
  readonly status: TicketStatus;
  readonly priority: TicketPriority;
}

/** An issue assigned to the user and not done (decision 0113). */
export interface HomeIssue extends HomeItemBase {
  readonly app: "issues";
  readonly title: string;
  /** Its key: "BUG-142". */
  readonly issueKey: string;
  readonly status: IssueStatus;
  readonly severity: Severity | null;
  /** The list it is in: "Bugs". */
  readonly list: string;
}

/** A document or file the user opened lately; `at` is when (decision 0113). */
export interface HomeDocument extends HomeItemBase {
  readonly app: "docs";
  readonly title: string;
  readonly kind: "document" | "file";
  /** Where it is: "Platform › Releases". */
  readonly where: string;
}

export type HomeItem = HomeConversation | HomeMailItem | HomeIssue | HomeDocument;

/** Home's lists (decision 0078). Each is whole; a card in "Needs you" stays in its list too. */
export interface HomeData {
  /** Up to three: approvals, then mail waiting on the user, then mentions and direct messages. */
  readonly needsYou: readonly HomeItem[];
  readonly unread: readonly HomeItem[];
  readonly waitingOnMe: readonly HomeItem[];
  /** Tickets assigned to the user and not solved: the most urgent first, waiting on the customer last. */
  readonly tickets: readonly HomeItem[];
  /** Issues assigned to the user and not done: the most severe first, then the newest. */
  readonly issues: readonly HomeItem[];
  readonly waitingOnOthers: readonly HomeItem[];
  /** What the user opened in Docs lately, newest first, at most five. */
  readonly documents: readonly HomeItem[];
  readonly starred: readonly HomeItem[];
}
