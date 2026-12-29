/**
 * Mail's data as its components take it: the shapes of `@scribant/bridge`'s Mail views
 * (decision 0068), which the app passes straight through, written here so that the component
 * library does not depend on the bridge.
 */

import type { Attachment } from "../attachments/types.ts";
import type { LinkedIssue } from "../support/types.ts";

/** One of the user's mailboxes. */
export interface Mailbox {
  readonly id: string;
  /** The principal mail to it is addressed to. */
  readonly audience: string;
  /** `personal` or `role`. */
  readonly kind: string;
  readonly user: string | null;
  /** A role mailbox's address, without the `@`. */
  readonly address: string | null;
  readonly name: string | null;
  /** The user's own, not one they are a delegate for, or a role mailbox's. */
  readonly own: boolean;
  /** Items in its Inbox the user has not read. */
  readonly unread: number;
  /** For the user's own mailbox, its delegates. */
  readonly delegates: readonly string[];
  /** For a support mailbox, the key its tickets are numbered after, such as `SUPPORT` (decision 0103). */
  readonly ticketKey?: string | null;
}

/** A folder or label of the user's. */
export interface MailTag {
  readonly id: string;
  readonly name: string;
  readonly pending: boolean;
}

export interface MailNavigationData {
  readonly container: string | null;
  readonly mailboxes: readonly Mailbox[];
  readonly folders: readonly MailTag[];
  readonly labels: readonly MailTag[];
  readonly drafts: number;
  /** How much mail from outside is held in quarantine for the user's mailboxes. */
  readonly quarantined?: number;
  readonly atStart: boolean;
}

/** Which of a mailbox's lists. */
export type MailFolder =
  | { readonly kind: "inbox" }
  | { readonly kind: "sent" }
  | { readonly kind: "archive" }
  | { readonly kind: "trash" }
  | { readonly kind: "starred" }
  | { readonly kind: "folder"; readonly id: string }
  | { readonly kind: "label"; readonly id: string };

/** What the middle pane shows: one of a mailbox's lists, or the user's drafts. */
export type MailPlace = { readonly kind: "mailbox"; readonly mailbox: string; readonly folder: MailFolder } | { readonly kind: "drafts" };

/** A ticket: a customer's conversation in a support mailbox (decision 0103). */
export interface MailTicket {
  /** The support mailbox. */
  readonly mailbox: string;
  /** The key its tickets are numbered after: `SUPPORT`. */
  readonly key: string;
  /** Its number in the mailbox: `SUPPORT-318` is 318. */
  readonly number: number;
  /** `new`, `open`, `waiting` (on the customer) or `solved`. */
  readonly status: string;
  /** `low`, `normal`, `high` or `urgent`. */
  readonly priority: string;
  /** When its status last changed. */
  readonly at: string;
  /** The issues it reports that the user can see (decision 0106). */
  readonly issues?: readonly LinkedIssue[];
  readonly pending: boolean;
}

export interface MailClaim {
  readonly mailbox: string;
  readonly by: string;
  readonly done: boolean;
  readonly pending: boolean;
}

/** One conversation in a list, by its newest item there. */
export interface MailRow {
  readonly conversation: string;
  readonly item: string;
  /** Every item of the conversation, oldest first: what the list's actions act on. */
  readonly items: readonly string[];
  /** The audience of the mailbox it was sent from. */
  readonly from: string;
  readonly author: string;
  readonly to: readonly string[];
  readonly subject: string;
  readonly snippet: string;
  readonly at: string;
  readonly count: number;
  readonly unread: boolean;
  readonly starred: boolean;
  readonly importance: string | null;
  readonly respondBy: string | null;
  /** When a response from this mailbox is asked for by, while none has been sent. */
  readonly waitingOnMe: string | null;
  /** When a response to what this mailbox sent is asked for by, while none has come. */
  readonly waitingOnOthers: string | null;
  readonly awaitingDecision: boolean;
  readonly claim: MailClaim | null;
  readonly labels: readonly string[];
  /** Whether it attaches files. */
  readonly attached: boolean;
  readonly pending: boolean;
  /** Why Mail refused to send it; the app words it. */
  readonly refused: object | null;
  /** In the Quarantine, why the gateway held it: `spam`, `forged` or `failed` (decision 0098). */
  readonly held?: string | null;
  /** Whether mail in it that went outside failed to reach someone (decision 0100). */
  readonly undelivered?: boolean;
  /** Whether any of its mail came from outside, whoever wrote the newest (decision 0101). */
  readonly outside?: boolean;
  /** Its ticket in this list's mailbox, if that is a support mailbox (decision 0103). */
  readonly ticket?: MailTicket | null;
}

export interface MailListData {
  readonly rows: readonly MailRow[];
  readonly atStart: boolean;
}

export interface MailDecision {
  readonly by: string;
  /** `approved` or `declined`. */
  readonly decision: string;
  readonly pending: boolean;
}

export interface MailReceipt {
  readonly reader: string;
  readonly at: string;
}

export interface MailFiling {
  readonly mailbox: string;
  readonly folder: string;
}

/** One item in a conversation. */
export interface MailItem {
  readonly id: string;
  readonly conversation: string;
  readonly author: string;
  readonly from: string;
  readonly to: readonly string[];
  readonly cc: readonly string[];
  readonly bcc: readonly string[];
  readonly subject: string;
  readonly body: Record<string, unknown> | null;
  /** The files it attaches (decision 0076). */
  readonly attachments: readonly Attachment[];
  readonly at: string;
  readonly replyTo: string | null;
  readonly forwarded: string | null;
  /** `away` or `forwarded`, for mail Mail sent by itself. */
  readonly auto: string | null;
  readonly importance: string | null;
  readonly respondBy: string | null;
  readonly approval: boolean;
  readonly decisions: readonly MailDecision[];
  readonly claims: readonly MailClaim[];
  readonly read: boolean;
  readonly starred: boolean;
  readonly labels: readonly string[];
  readonly filed: readonly MailFiling[];
  readonly receipts: readonly MailReceipt[];
  readonly pending: boolean;
  readonly refused: object | null;
  /** For mail from outside, what the gateway found (decision 0098). */
  readonly outside?: MailFromOutside | null;
  /** For mail sent outside, what happened to each outside recipient (decision 0099). */
  readonly delivery?: readonly MailDelivery[];
  /** For a conversation's first item, its ticket in each support mailbox (decision 0103). */
  readonly tickets?: readonly MailTicket[];
  /** Whether it is a ticket's internal note, which only the mailbox's people read and the gateway never sends. */
  readonly note?: boolean;
}

/** What the gateway found in mail from outside (decision 0098). */
export interface MailFromOutside {
  readonly checks: {
    readonly spf: string;
    readonly dkim: string;
    readonly dmarc: string;
    readonly score: number | null;
    /** Whether the checks could not run. */
    readonly failed: boolean;
    /** Whether it is a notice made from the mail relay's signed report, not mail through the
     * gateway, so the sender's checks do not apply (decision 0102). */
    readonly relayed?: boolean;
  };
  /** `spam`, `forged` or `failed`, if it was held. */
  readonly quarantine: string | null;
  readonly released: string | null;
  /** Its sanitised HTML, a file. */
  readonly html: string | null;
  /** The remote images its HTML names. */
  readonly remoteImages: readonly string[];
  readonly moreAttachments: number;
  readonly original: string | null;
  /** Whether it says it was sent by itself. */
  readonly automatic: boolean;
}

/** What happened to mail sent to someone outside (decision 0099). */
export interface MailDelivery {
  readonly contact: string;
  /** `waiting`, `sent` or `failed`. */
  readonly status: string;
  readonly at: string;
  /** What their server said. */
  readonly reply: string | null;
  /** While waiting, when it is tried next. */
  readonly next: string | null;
}

/** Mail being written. */
export interface Composed {
  /** The mailbox it is sent from, by the mailbox's id (not its audience); null for the user's own. */
  readonly from: string | null;
  readonly subject: string;
  readonly body: Record<string, unknown> | null;
  readonly to: readonly string[];
  readonly cc: readonly string[];
  readonly bcc: readonly string[];
  readonly replyTo: string | null;
  readonly forwarded: string | null;
  readonly importance: string | null;
  readonly respondBy: string | null;
  readonly approval: boolean;
  /** The files it attaches, by id. */
  readonly attachments: readonly string[];
  /** Whether it is a ticket's internal note, to the ticket's mailbox alone (decision 0103). */
  readonly note?: boolean;
}

export interface MailDraft {
  readonly id: string;
  readonly mail: Composed;
  /** The files it attaches, as they are shown. */
  readonly files: readonly Attachment[];
  readonly sendAt: string | null;
  readonly savedAt: string;
  readonly pending: boolean;
}

export interface MailConversationData {
  readonly items: readonly MailItem[];
  readonly drafts: readonly MailDraft[];
}

export interface MailSignature {
  readonly mailbox: string;
  readonly body: Record<string, unknown>;
}

export interface MailTemplate {
  readonly id: string;
  readonly name: string;
  readonly subject: string | null;
  readonly body: Record<string, unknown> | null;
}

export interface MailRule {
  readonly id: string;
  readonly from: readonly string[];
  readonly subject: string | null;
  readonly mailbox: string | null;
  readonly folder: string | null;
  readonly label: string | null;
  readonly star: boolean;
  readonly read: boolean;
}

export interface MailAway {
  readonly starts: string;
  readonly ends: string;
  readonly subject: string;
  readonly body: Record<string, unknown> | null;
}

export interface MailSettingsData {
  readonly signatures: readonly MailSignature[];
  readonly templates: readonly MailTemplate[];
  readonly rules: readonly MailRule[];
  readonly away: MailAway | null;
  readonly forwarding: readonly string[];
  readonly pending: boolean;
}

/** Someone or something mail can be addressed to. */
export interface Recipient {
  /** The principal: a person, a group, or a mailbox's audience; or an email address outside. */
  readonly id: string;
  readonly name: string;
  /** `person`, `group` or `mailbox`. */
  readonly kind: "person" | "group" | "mailbox";
  /** Whether they are outside the org: mail to them leaves through the gateway. */
  readonly outside?: boolean;
}

/** An empty piece of mail. */
export function emptyMail(): Composed {
  return { from: null, subject: "", body: null, to: [], cc: [], bcc: [], replyTo: null, forwarded: null, importance: null, respondBy: null, approval: false, attachments: [] };
}
