/**
 * One issue (spec 8.11, decision 0104), after the mockups: its number, status and severity, its
 * title, the triage banner while it needs triage, its fields, what can be done with it, its
 * description, its comments and its history, with a box to comment along the bottom.
 */

import { ArrowLeft, CircleAlert, CircleCheck, Ellipsis, Flag, MessageSquare, Pencil, RotateCcw, Trash2, UserCheck } from "lucide-react";
import type { ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";

import { AttachmentList } from "../attachments/Attachments.tsx";
import type { Attachment } from "../attachments/types.ts";
import { Avatar } from "../avatar/Avatar.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { personColor, useChat } from "../chat/environment.tsx";
import { RichText } from "../chat/RichText.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { Menu, MenuItem, MenuTrigger } from "../menu/Menu.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { Select } from "../select/Select.tsx";
import { useStacked } from "../shell/Column.tsx";
import { SeverityBadge, severityWords, StatusBadge, statusWords, useIssuesNarrow } from "./Issues.tsx";
import type { IssueEvent } from "./places.ts";
import { ticketStatus } from "../support/types.ts";
import { TicketStatusBadge } from "../support/Ticket.tsx";
import { isDone, SEVERITIES, STATUSES, type IssueComment, type IssueList, type IssueReports, type IssueSummary } from "./types.ts";

import "../chat/rich-text.css";
import "./issues.css";

type Strings = ReturnType<typeof useStrings>;

/** A comment with its files as they are shown. */
export interface IssueCommentShown extends IssueComment {
  readonly attachments: readonly Attachment[];
}

/** An issue's history: its events, or why they are not shown. */
export type IssueHistoryState = { readonly kind: "loading" } | { readonly kind: "offline" } | { readonly kind: "shown"; readonly events: readonly IssueEvent[] };

export interface IssueDetailHandlers {
  readonly onStatus: (status: string) => void;
  readonly onSeverity: (severity: string | null) => void;
  readonly onComponent: (component: string | null) => void;
  readonly onMilestone: (milestone: string | null) => void;
  /** Assigns it to someone, or to nobody. */
  readonly onAssign: (person: string | null) => void;
  /** Opens its title and description to change them. */
  readonly onEdit: () => void;
  /** Opens Chat with its reporter and assignee, its link ready to send. */
  readonly onDiscuss: () => void;
  readonly onEditComment: (comment: IssueCommentShown) => void;
  readonly onDeleteComment: (comment: IssueCommentShown) => void;
  /** Back to the list, in a narrow column. */
  readonly onBack?: () => void;
}

export interface IssueDetailProps {
  readonly issue: IssueSummary;
  readonly description: unknown;
  readonly attachments: readonly Attachment[];
  readonly comments: readonly IssueCommentShown[];
  readonly list: IssueList;
  readonly history: IssueHistoryState;
  /** Who it may be assigned to: the org's active people. */
  readonly people: readonly { readonly id: string; readonly name: string }[];
  /** Whether the user may change it: its fields and its status. */
  readonly mayEdit: boolean;
  /** Whether the user may comment on it. */
  readonly mayComment: boolean;
  readonly on: IssueDetailHandlers;
  /** The box to comment in, along the bottom. */
  readonly composer: ReactNode;
  /** The comment being changed, and its editor, shown in its place. */
  readonly editing?: { readonly comment: string; readonly editor: ReactNode };
  /** Why the server refused filing it, with the button to discard it. */
  readonly refusal?: { readonly text: string; readonly onDiscard: () => void };
  /** The support tickets that report it (decision 0106). */
  readonly reports?: IssueReports;
  /**
   * Whether the page draws its actions: taking it, discussing it, editing it and marking it fixed.
   * Under touch on iOS they are to be the system's bar's, as a mail's are (decision 0132).
   */
  readonly actions?: boolean;
}

const NONE = "none";

/** Whether a body is a rich-text document, to be shown. */
function isDoc(body: unknown): body is Record<string, unknown> {
  return typeof body === "object" && body !== null && !Array.isArray(body);
}

/** The issue chosen: its fields, what it is, its comments and its history. */
export function IssueDetail({ issue, description, attachments, comments, list, history, people, mayEdit, mayComment, on, composer, editing, refusal, reports, actions = true }: IssueDetailProps): ReactNode {
  const t = useStrings();
  const narrow = useIssuesNarrow();
  // In iOS's stack the system's bar goes back (decision 0127).
  const stacked = useStacked();
  const { me, person, now } = useChat();
  const words = useMailWords(now());
  const assignee = issue.assignee === null ? null : person(issue.assignee);
  // An assignee no longer among the people offered is still shown.
  const offered = issue.assignee === null || people.some((p) => p.id === issue.assignee) ? people : [...people, { id: issue.assignee, name: assignee?.name ?? "" }];
  // A component or milestone the list no longer has is still shown, as it is.
  const components = issue.component === null || list.components.includes(issue.component) ? list.components : [...list.components, issue.component];
  const milestones = list.milestones.filter((m) => !m.closed || m.id === issue.milestone);
  const done = isDone(issue.status);
  return (
    <section className="cl-issues-detail-pane" aria-label={`${issue.key} ${issue.title}`}>
      <div className="cl-issues-detail-scroll">
        <div className="cl-issues-detail-marks">
          {narrow && !stacked && on.onBack !== undefined && <Button variant="quiet" icon={ArrowLeft} aria-label={t("issues-back")} onPress={on.onBack} />}
          <span className="cl-issues-key">{issue.key}</span>
          <StatusBadge status={issue.status} />
          <SeverityBadge severity={issue.severity} />
          {issue.pending && <span className="cl-issues-pending">{t("issues-pending")}</span>}
        </div>
        <h2 className="cl-issues-detail-title">{issue.title}</h2>
        {refusal !== undefined && (
          <div className="cl-issues-detail-banner">
            <Banner tone="danger" icon={CircleAlert} title={t("issues-refused-title")} actions={
                <Button variant="secondary" onPress={refusal.onDiscard}>
                  {t("issues-refused-discard")}
                </Button>
              }
            >
              {refusal.text}
            </Banner>
          </div>
        )}
        {issue.status === "triage" && refusal === undefined && (
          <div className="cl-issues-detail-banner">
            <Banner tone="info" icon={Flag} title={t("issues-triage-title")}>
              {t("issues-triage-body")}
            </Banner>
          </div>
        )}
        <div className="cl-issues-fields">
          <Select
            label={t("issues-field-assignee")}
            selectedKey={issue.assignee ?? NONE}
            isDisabled={!mayEdit}
            onSelectionChange={(key) => {
              if (key !== null) on.onAssign(key === NONE ? null : String(key));
            }}
          >
            {[
              <Option key={NONE} id={NONE}>
                {t("issues-unassigned")}
              </Option>,
              ...offered.map((p) => (
                <Option key={p.id} id={p.id} leading={<Avatar name={p.name} color={person(p.id).color} size="small" decorative />}>
                  {p.id === me ? t("issues-you", { name: p.name }) : p.name}
                </Option>
              )),
            ]}
          </Select>
          <Select
            label={t("issues-field-status")}
            selectedKey={issue.status}
            isDisabled={!mayEdit}
            onSelectionChange={(key) => {
              if (key !== null && key !== issue.status) on.onStatus(String(key));
            }}
          >
            {STATUSES.map((s) => (
              <Option key={s} id={s}>
                {statusWords(t, s)}
              </Option>
            ))}
          </Select>
          <Select
            label={t("issues-field-severity")}
            selectedKey={issue.severity ?? NONE}
            isDisabled={!mayEdit}
            onSelectionChange={(key) => {
              if (key !== null) on.onSeverity(key === NONE ? null : String(key));
            }}
          >
            {[
              <Option key={NONE} id={NONE}>
                {t("issues-severity-none")}
              </Option>,
              ...SEVERITIES.map((s) => (
                <Option key={s} id={s}>
                  {severityWords(t, s)}
                </Option>
              )),
            ]}
          </Select>
          <Select
            label={t("issues-field-component")}
            selectedKey={issue.component ?? NONE}
            isDisabled={!mayEdit}
            onSelectionChange={(key) => {
              if (key !== null) on.onComponent(key === NONE ? null : String(key));
            }}
          >
            {[
              <Option key={NONE} id={NONE}>
                {t("issues-no-component")}
              </Option>,
              ...components.map((c) => (
                <Option key={c} id={c}>
                  {c}
                </Option>
              )),
            ]}
          </Select>
          <Select
            label={t("issues-field-milestone")}
            selectedKey={issue.milestone ?? NONE}
            isDisabled={!mayEdit}
            onSelectionChange={(key) => {
              if (key !== null) on.onMilestone(key === NONE ? null : String(key));
            }}
          >
            {[
              <Option key={NONE} id={NONE}>
                {t("issues-no-milestone")}
              </Option>,
              ...milestones.map((m) => (
                <Option key={m.id} id={m.id}>
                  {m.name}
                </Option>
              )),
            ]}
          </Select>
        </div>
        {actions && (
        <div className="cl-issues-actions">
          {mayEdit && issue.assignee !== me && !done && (
            <Button variant="secondary" icon={UserCheck} onPress={() => on.onAssign(me)}>
              {t("issues-take")}
            </Button>
          )}
          <Button variant="secondary" icon={MessageSquare} onPress={on.onDiscuss}>
            {t("issues-discuss")}
          </Button>
          {mayEdit && (
            <Button variant="secondary" icon={Pencil} onPress={on.onEdit}>
              {t("issues-edit")}
            </Button>
          )}
          {mayEdit && !done && issue.status !== "triage" && (
            <Button variant="primary" icon={CircleCheck} onPress={() => on.onStatus("fixed")}>
              {t("issues-mark-fixed")}
            </Button>
          )}
          {mayEdit && done && (
            <Button variant="secondary" icon={RotateCcw} onPress={() => on.onStatus("open")}>
              {t("issues-reopen")}
            </Button>
          )}
        </div>
        )}
        <div className="cl-issues-description">
          <h3 className="cl-issues-section-heading">{t("issues-description")}</h3>
          {isDoc(description) ? <RichText doc={description} /> : <p className="cl-issues-quiet">{t("issues-no-description")}</p>}
          <AttachmentList variant="message" attachments={attachments} />
        </div>
        {reports !== undefined && reports.tickets.length > 0 && <ReportedBy reports={reports} done={done} />}
        {comments.length > 0 && (
          <section className="cl-issues-comments" aria-label={t("issues-comments", { count: comments.length })}>
            <h3 className="cl-issues-section-heading">{t("issues-comments", { count: comments.length })}</h3>
            <ol className="cl-issues-comment-list">
              {comments.map((c) =>
                editing?.comment === c.id ? (
                  <li key={c.id} className="cl-issues-comment">
                    {editing.editor}
                  </li>
                ) : (
                  <CommentRow key={c.id} comment={c} mine={c.author === me} on={on} />
                ),
              )}
            </ol>
          </section>
        )}
        <section className="cl-issues-history" aria-label={t("issues-history")}>
          <h3 className="cl-issues-section-heading">{t("issues-history")}</h3>
          {history.kind === "loading" && <p className="cl-issues-quiet">{t("issues-history-loading")}</p>}
          {history.kind === "offline" && <p className="cl-issues-quiet">{t("issues-history-offline")}</p>}
          {history.kind === "shown" && (
            <ol className="cl-issues-events">
              {history.events.map((event, i) => (
                <li key={`${event.at}-${String(i)}`} className="cl-issues-event">
                  <span className="cl-issues-event-text">{eventWords(t, event, (id) => person(id).name, list)}</span>
                  <time className="cl-issues-event-time" dateTime={event.at}>
                    {words.short(new Date(event.at))}
                  </time>
                </li>
              ))}
            </ol>
          )}
        </section>
      </div>
      {mayComment && <div className="cl-issues-comment-box">{composer}</div>}
    </section>
  );
}

function CommentRow({ comment, mine, on }: { readonly comment: IssueCommentShown; readonly mine: boolean; readonly on: IssueDetailHandlers }): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const author = person(comment.author);
  return (
    <li className="cl-issues-comment" data-pending={comment.pending || undefined}>
      <div className="cl-issues-comment-head">
        <Avatar name={author.name} color={author.color} size="small" decorative />
        <span className="cl-issues-comment-author">{author.name}</span>
        <time className="cl-issues-event-time" dateTime={comment.createdAt}>
          {words.short(new Date(comment.createdAt))}
        </time>
        {comment.edited && <span className="cl-issues-quiet">{t("issues-comment-edited")}</span>}
        {mine && (
          <MenuTrigger>
            <AriaButton className="cl-button cl-issues-comment-more" data-variant="quiet" data-icon-only aria-label={t("issues-comment-actions")}>
              <Ellipsis className="cl-button-icon" aria-hidden="true" focusable="false" />
            </AriaButton>
            <Menu aria-label={t("issues-comment-actions")}>
              <MenuItem id="edit" icon={Pencil} onAction={() => on.onEditComment(comment)}>
                {t("issues-comment-edit")}
              </MenuItem>
              <MenuItem id="delete" icon={Trash2} variant="danger" onAction={() => on.onDeleteComment(comment)}>
                {t("issues-comment-delete")}
              </MenuItem>
            </Menu>
          </MenuTrigger>
        )}
      </div>
      {isDoc(comment.body) && <RichText doc={comment.body} />}
      <AttachmentList variant="message" attachments={comment.attachments} />
    </li>
  );
}

/** What happened, in words: "Maya Chen assigned it to Jonas Weber". */
export function eventWords(t: Strings, event: IssueEvent, name: (id: string) => string, list: IssueList): string {
  const who = name(event.by);
  switch (event.kind) {
    case "filed":
      return t("issues-event-filed", { who });
    case "status":
      return t("issues-event-status", { who, status: statusWords(t, event.status) });
    case "assigned":
      return event.to === null ? t("issues-event-unassigned", { who }) : event.to === event.by ? t("issues-event-took", { who }) : t("issues-event-assigned", { who, to: name(event.to) });
    case "severity":
      return t("issues-event-severity", { who, severity: severityWords(t, event.severity) });
    case "component":
      return event.component === null ? t("issues-event-no-component", { who }) : t("issues-event-component", { who, component: event.component });
    case "milestone": {
      if (event.milestone === null) return t("issues-event-no-milestone", { who });
      const milestone = list.milestones.find((m) => m.id === event.milestone)?.name ?? t("issues-milestone-gone");
      return t("issues-event-milestone", { who, milestone });
    }
    case "title":
      return t("issues-event-title", { who, title: event.title });
    case "description":
      return t("issues-event-description", { who });
  }
}

/** The support tickets that report the issue: how many customers wait on it, and each ticket,
 * with its customer and a way into Mail where the user can read the mail (decision 0106). */
function ReportedBy({ reports, done }: { readonly reports: IssueReports; readonly done: boolean }): ReactNode {
  const t = useStrings();
  return (
    <section className="cl-issues-reports" aria-label={t("issues-reports")}>
      <h3 className="cl-issues-section-heading">{t("issues-reports")}</h3>
      <p className="cl-issues-reports-count" data-waiting={(!done && reports.waiting > 0) || undefined}>
        {!done && reports.waiting > 0 ? t("issues-reports-waiting", { count: reports.waiting }) : t("issues-reports-count", { count: reports.tickets.length })}
      </p>
      <ul className="cl-issues-report-list">
        {reports.tickets.map((r) => {
          const name = r.customer ?? t("issues-report-customer");
          const { conversation } = r;
          return (
            <li key={r.ticket} className="cl-issues-report">
              <Avatar name={name} color={personColor(r.customer ?? r.ticket)} size="small" decorative />
              <span className="cl-issues-report-who">
                {conversation === null ? (
                  <span className="cl-issues-report-name">{name}</span>
                ) : (
                  <AriaButton className="cl-issues-report-name cl-issues-report-open" aria-label={t("issues-report-open", { customer: name, ticket: r.ticket })} onPress={() => reports.onOpen(conversation)}>
                    {name}
                  </AriaButton>
                )}
                <span className="cl-issues-report-ticket">{r.ticket}</span>
              </span>
              <TicketStatusBadge status={ticketStatus(r.status)} />
            </li>
          );
        })}
      </ul>
    </section>
  );
}
