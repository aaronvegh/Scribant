/**
 * Support tickets as Mail's components take them (decision 0103): a customer's conversation in a
 * support mailbox, with its status, priority and assignee.
 */

import type { MailClaim, MailTicket } from "../mail/types.ts";

export type TicketStatus = "new" | "open" | "waiting" | "solved";

export type TicketPriority = "low" | "normal" | "high" | "urgent";

export const TICKET_STATUSES: readonly TicketStatus[] = ["new", "open", "waiting", "solved"];

export const TICKET_PRIORITIES: readonly TicketPriority[] = ["low", "normal", "high", "urgent"];

/** Which of a support mailbox's tickets a list shows: all of them, the user's, or by status. */
export type TicketView = "all" | "mine" | TicketStatus;

/** An issue a ticket reports, as the ticket shows it (decision 0106). */
export interface LinkedIssue {
  readonly id: string;
  /** Its key: "BUG-142". */
  readonly key: string;
  readonly title: string;
  /** `triage`, `open`, `progress`, `fixed` or `wontfix`. */
  readonly status: string;
  /** How many customers wait on it: its tickets that are not solved. */
  readonly waiting: number;
  /** Whether the user's link to it is not final yet. */
  readonly pending?: boolean;
}

/** A customer's conversation in a support mailbox. */
export interface Ticket {
  /** Its number in the mailbox: SUPPORT-318. */
  readonly number: number;
  /** What its numbers start with: "SUPPORT". */
  readonly prefix: string;
  readonly status: TicketStatus;
  readonly priority: TicketPriority;
  /** Who claimed it, by id. */
  readonly assignee: string | null;
  readonly issues: readonly LinkedIssue[];
  /** Whether the user's change to it is not final yet. */
  readonly pending?: boolean;
}

/** A status as the core gives it; one it does not know reads as open. */
export function ticketStatus(status: string): TicketStatus {
  return TICKET_STATUSES.find((s) => s === status) ?? "open";
}

/** A priority as the core gives it; one it does not know reads as normal. */
export function ticketPriority(priority: string): TicketPriority {
  return TICKET_PRIORITIES.find((p) => p === priority) ?? "normal";
}

/** A ticket as the fields show it: the core's, with whoever holds the claim in its mailbox. */
export function ticketOf(ticket: MailTicket, claim: Pick<MailClaim, "by"> | null | undefined): Ticket {
  return {
    number: ticket.number,
    prefix: ticket.key,
    status: ticketStatus(ticket.status),
    priority: ticketPriority(ticket.priority),
    assignee: claim?.by ?? null,
    issues: ticket.issues ?? [],
    pending: ticket.pending,
  };
}

/** Whether a list's row is in a view, for `me`. */
export function inTicketView(view: TicketView, ticket: Ticket | null, me: string): boolean {
  if (view === "all") return true;
  if (ticket === null) return false;
  if (view === "mine") return ticket.assignee === me && ticket.status !== "solved";
  return ticket.status === view;
}
