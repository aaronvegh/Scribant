/**
 * A support ticket's parts in Mail (decision 0103): its fields above the conversation, with the
 * issues it reports (decision 0106), its marks in a list, the switch between replying and writing a note, and which tickets a list shows.
 * A note itself is a mail item, which the reading pane marks as never sent.
 */

import { Bug, CircleCheck, X } from "lucide-react";
import type { ReactNode } from "react";

import { Avatar } from "../avatar/Avatar.tsx";
import { Badge, type BadgeTone } from "../badge/Badge.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { StatusBadge } from "../issues/Issues.tsx";
import { isDone } from "../issues/types.ts";
import { useStrings, type Translate } from "../l10n/Strings.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import { Select } from "../select/Select.tsx";
import { IssuePicker, type IssuePickerProps } from "./IssuePicker.tsx";
import { TICKET_PRIORITIES, TICKET_STATUSES, type LinkedIssue, type Ticket, type TicketPriority, type TicketStatus, type TicketView } from "./types.ts";

import "./ticket.css";

const VIEWS: readonly TicketView[] = ["all", "mine", "new", "open", "waiting", "solved"];

/** A status in words: "Waiting on customer". */
export function statusWords(t: Translate, status: TicketStatus): string {
  switch (status) {
    case "new":
      return t("ticket-status-new");
    case "open":
      return t("ticket-status-open");
    case "waiting":
      return t("ticket-status-waiting");
    case "solved":
      return t("ticket-status-solved");
  }
}

/** A priority in words: "Urgent". */
export function priorityWords(t: Translate, priority: TicketPriority): string {
  switch (priority) {
    case "low":
      return t("ticket-priority-low");
    case "normal":
      return t("ticket-priority-normal");
    case "high":
      return t("ticket-priority-high");
    case "urgent":
      return t("ticket-priority-urgent");
  }
}

function viewWords(t: Translate, view: TicketView): string {
  switch (view) {
    case "all":
      return t("ticket-view-all");
    case "mine":
      return t("ticket-view-mine");
    case "new":
      return t("ticket-view-new");
    case "open":
      return t("ticket-view-open");
    case "waiting":
      return t("ticket-view-waiting");
    case "solved":
      return t("ticket-view-solved");
  }
}

/** What the reply box says while empty, for a reply or a note. */
export function useReplyPlaceholder(kind: ReplyKind): string {
  const t = useStrings();
  return kind === "reply" ? t("ticket-reply-placeholder") : t("ticket-note-placeholder");
}

const STATUS_TONE: Readonly<Record<TicketStatus, BadgeTone>> = { new: "info", open: "neutral", waiting: "neutral", solved: "success" };

export interface TicketFieldsProps {
  readonly ticket: Ticket;
  readonly onStatus: (status: TicketStatus) => void;
  readonly onPriority: (priority: TicketPriority) => void;
  /** Claims the ticket for the user, or lets it go. */
  readonly onClaim: (on: boolean) => void;
  /** The issues it reports, and linking more (decision 0106). */
  readonly issues?: TicketIssueHandlers;
}

/** What the Reports field does: opens an issue, links one, or unlinks one. */
export interface TicketIssueHandlers {
  readonly onOpen: (issue: LinkedIssue) => void;
  readonly onUnlink: (issue: LinkedIssue) => void;
  /** The picker that finds an issue to link. */
  readonly picker: IssuePickerProps;
}

/** A ticket's status, priority and assignee, above its conversation. */
export function TicketFields({ ticket, onStatus, onPriority, onClaim, issues }: TicketFieldsProps): ReactNode {
  const t = useStrings();
  const { me, person } = useChat();
  const assignee = ticket.assignee === null ? null : person(ticket.assignee);
  return (
    <section className="cl-ticket-fields" aria-label={t("ticket-fields")} data-pending={ticket.pending === true || undefined}>
      <div className="cl-ticket-field">
        <Select
          label={t("ticket-status")}
          selectedKey={ticket.status}
          onSelectionChange={(key) => {
            const status = TICKET_STATUSES.find((s) => s === key);
            if (status !== undefined && status !== ticket.status) onStatus(status);
          }}
        >
          {TICKET_STATUSES.map((s) => (
            <Option key={s} id={s}>
              {statusWords(t, s)}
            </Option>
          ))}
        </Select>
      </div>
      <div className="cl-ticket-field">
        <Select
          label={t("ticket-priority")}
          selectedKey={ticket.priority}
          onSelectionChange={(key) => {
            const priority = TICKET_PRIORITIES.find((p) => p === key);
            if (priority !== undefined && priority !== ticket.priority) onPriority(priority);
          }}
        >
          {TICKET_PRIORITIES.map((p) => (
            <Option key={p} id={p}>
              {priorityWords(t, p)}
            </Option>
          ))}
        </Select>
      </div>
      <div className="cl-ticket-field">
        <span className="cl-ticket-field-label">{t("ticket-assignee")}</span>
        <span className="cl-ticket-assignee">
          {assignee === null ? (
            <>
              <span className="cl-ticket-unassigned">{t("ticket-unassigned")}</span>
              <Button variant="secondary" onPress={() => onClaim(true)}>
                {t("ticket-take")}
              </Button>
            </>
          ) : (
            <>
              <Avatar name={assignee.name} color={assignee.color} size="small" decorative />
              <span>{assignee.name}</span>
              {ticket.assignee === me && (
                <Button variant="quiet" onPress={() => onClaim(false)}>
                  {t("mail-release")}
                </Button>
              )}
            </>
          )}
        </span>
      </div>
      {issues !== undefined && (
        <div className="cl-ticket-field cl-ticket-issues">
          <span className="cl-ticket-field-label">{t("ticket-issues")}</span>
          {ticket.issues.map((issue) => (
            <div key={issue.id} className="cl-ticket-issue" data-pending={issue.pending === true || undefined}>
              <Button variant="secondary" icon={Bug} onPress={() => issues.onOpen(issue)}>
                {issue.key}
              </Button>
              <span className="cl-ticket-issue-title">{issue.title}</span>
              <StatusBadge status={issue.status} />
              {isDone(issue.status) ? (
                <span className="cl-ticket-issue-fixed">{t("ticket-issue-done")}</span>
              ) : (
                issue.waiting > 1 && <span className="cl-ticket-issue-waiting">{t("ticket-issue-waiting", { count: issue.waiting })}</span>
              )}
              <Button variant="quiet" icon={X} aria-label={t("ticket-unlink-issue", { key: issue.key })} onPress={() => issues.onUnlink(issue)} />
            </div>
          ))}
          <span>
            <IssuePicker {...issues.picker} />
          </span>
        </div>
      )}
      <span className="cl-ticket-number">{t("ticket-number", { prefix: ticket.prefix, number: String(ticket.number) })}</span>
    </section>
  );
}

/** A ticket's status, as a badge. */
export function TicketStatusBadge({ status }: { readonly status: TicketStatus }): ReactNode {
  const t = useStrings();
  return <Badge tone={STATUS_TONE[status]}>{statusWords(t, status)}</Badge>;
}

/** A ticket's marks in a list: its status, a high or urgent priority, and the issues it reports. */
export function TicketMarks({ ticket }: { readonly ticket: Ticket }): ReactNode {
  const t = useStrings();
  return (
    <>
      <TicketStatusBadge status={ticket.status} />
      {(ticket.priority === "high" || ticket.priority === "urgent") && <Badge tone="danger">{priorityWords(t, ticket.priority)}</Badge>}
      {ticket.issues.map((issue) =>
        isDone(issue.status) ? (
          <Badge key={issue.id} tone="success" icon={CircleCheck}>
            {t("ticket-issue-fixed", { key: issue.key })}
          </Badge>
        ) : (
          <Badge key={issue.id} tone="neutral" icon={Bug}>
            {issue.key}
          </Badge>
        ),
      )}
    </>
  );
}

export type ReplyKind = "reply" | "note";

export interface ReplyKindSwitchProps {
  readonly kind: ReplyKind;
  readonly onKind: (kind: ReplyKind) => void;
  /** The customer, by name or address. */
  readonly customer: string;
  /** The support mailbox, as it is written: "support@". */
  readonly mailbox: string;
}

/** Above a ticket's reply box: whether it is a reply to the customer or a note, and where it goes. */
export function ReplyKindSwitch({ kind, onKind, customer, mailbox }: ReplyKindSwitchProps): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-ticket-reply-kind" data-kind={kind}>
      <SegmentedControl
        aria-label={t("ticket-reply-kind")}
        options={[
          { id: "reply", label: t("ticket-reply") },
          { id: "note", label: t("ticket-note-write") },
        ]}
        value={kind}
        onChange={(id) => onKind(id === "note" ? "note" : "reply")}
      />
      <span className="cl-ticket-reply-where">{kind === "reply" ? t("ticket-reply-to", { who: customer, mailbox }) : t("ticket-note-to", { mailbox })}</span>
    </div>
  );
}

export interface TicketViewPickerProps {
  readonly view: TicketView;
  readonly onView: (view: TicketView) => void;
  /** How many tickets each view holds. */
  readonly counts: Readonly<Record<TicketView, number>>;
}

/** Which of a support mailbox's tickets the list shows, in place of the folder picker. */
export function TicketViewPicker({ view, onView, counts }: TicketViewPickerProps): ReactNode {
  const t = useStrings();
  return (
    <Select
      label={t("ticket-views")}
      hideLabel
      selectedKey={view}
      onSelectionChange={(key) => {
        const chosen = VIEWS.find((v) => v === key);
        if (chosen !== undefined) onView(chosen);
      }}
    >
      {VIEWS.map((v) => (
        <Option key={v} id={v}>
          {t("ticket-view-count", { view: viewWords(t, v), count: counts[v] })}
        </Option>
      ))}
    </Select>
  );
}
