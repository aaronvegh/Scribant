/**
 * One mail conversation (spec 8.3): read as it opens, which marks it read, with a reply kept as
 * a draft at its foot. Mail's reading pane shows it, and so does a message window of its own.
 *
 * In a support mailbox, a customer's conversation is a ticket (decision 0103): its fields stand
 * over the items, and the reply at the foot switches to an internal note, which goes to the
 * mailbox alone and is never sent outside. A reply answers the newest item that is not a note.
 */

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { MailItemView } from "@scribant/bridge";
import {
  ConfirmDelete,
  emptyMail,
  MailPlaceholder,
  MailReader,
  ReplyKindSwitch,
  TicketFields,
  ticketOf,
  useChat,
  useReplyPlaceholder,
  useStrings,
  type Composed,
  type LinkedIssue,
  type Mailbox,
  type MailItem,
  type MailNavigationData,
  type ReplyKind,
} from "@scribant/ui";

import { refusalText } from "../accounts.ts";
import { attachPasted, useAttachments, useAttaching, useHeld, withProgress } from "../attachments.ts";
import { useDropTarget } from "../drops.ts";
import { describe } from "../errors.ts";
import { useLive } from "../useLive.ts";
import { composed, useDraftSteps } from "./environment.ts";
import { readOnShowing } from "./message.ts";
import { useOutside } from "./outside.tsx";
import { forwarding, type Answered, type Writing } from "./writing.ts";

/** What the menu bar may ask of the open conversation. */
export interface ConversationActions {
  readonly reply: (everyone: boolean) => void;
  readonly forward: () => void;
  readonly archive: () => void;
  readonly markUnread: () => void;
  readonly star: () => void;
  /** Files it: `archive`, `inbox` or a folder's id. */
  readonly file: (folder: string) => void;
  /** Moves it to the Trash; in the Trash, deletes it for good once the person agrees. */
  readonly delete: () => void;
  readonly label: (label: string, on: boolean) => void;
  readonly discuss: () => void;
}

/** What the menu bar, or iOS's bar, shows of the open conversation. */
export interface ReadingState {
  readonly starred: boolean;
  /** Whether it is read in a mailbox, and so can be filed. */
  readonly archivable: boolean;
  /** Where it is filed in that mailbox: `archive`, `trash` or a folder's id; none in the Inbox. */
  readonly filed: string | null;
  /** The labels on it. */
  readonly labelled: readonly string[];
  /** Whether a reply is written in the box at its foot: not to mail that only machines sent. */
  readonly replying: boolean;
}

export interface ConversationProps {
  readonly account: string;
  readonly conversation: string;
  /** The mailbox it is read in. */
  readonly mailbox: Mailbox | null;
  readonly own: Mailbox | null;
  readonly navigation: MailNavigationData | null;
  /** The domains whose remote images load without asking (decision 0100). */
  readonly trusted: readonly string[];
  readonly mine: ReadonlySet<string>;
  readonly onReplyTo: (item: Answered, all: boolean) => Composed;
  readonly onWrite: (writing: Writing) => void;
  readonly subjectWith: (kind: "re" | "fwd", subject: string) => string;
  readonly onClose: () => void;
  readonly onDiscuss: (item: MailItem) => void;
  readonly onFail: (error: unknown) => void;
  /** Where the conversation puts what the menu bar may ask of it, while it is open. */
  readonly actions: { current: ConversationActions | null };
  /** Tells the menu bar what it shows of the conversation; null once it closes. */
  readonly onReading: (state: ReadingState | null) => void;
  /** In a message window: the reader's toolbar is the title bar (see `MailReader`). */
  readonly titleBar?: "controls" | "plain";
  /** Whether the page draws the reader's toolbar: on iOS its actions are the system's bar's
   * (decision 0146). */
  readonly toolbar?: boolean;
}

/** One conversation: read as it opens, with a reply kept as a draft at its foot. */
export function Conversation({ account, conversation, mailbox, own, navigation, trusted, mine, onReplyTo, onWrite, subjectWith, onClose, onDiscuss, onFail, actions, onReading, titleBar, toolbar = true }: ConversationProps): ReactNode {
  const t = useStrings();
  const { person, openLink } = useChat();
  const live = useLive(account, { kind: "mailConversation", conversation });
  const view = live.state === "ready" ? live.value : null;
  const uploads = useAttaching(account);
  const held = useHeld(account, uploads);
  const items = useMemo(
    () => ((view?.items ?? []) as readonly MailItemView[]).map((i): MailItem => ({ ...i, attachments: withProgress(i.attachments, uploads) })),
    [view, uploads],
  );
  const newest = items.at(-1) ?? null;
  const outside = useOutside(account, items, trusted, openLink, onFail);
  // The issues a ticket may link to, found as the user types (decision 0106). Only the newest
  // search's answer is kept.
  const [issueChoices, setIssueChoices] = useState<readonly LinkedIssue[]>([]);
  const searched = useRef(0);
  const findIssues = useCallback(
    (text: string) => {
      const asked = ++searched.current;
      bridge
        .findIssues(account, text)
        .then((found) => {
          if (asked === searched.current) setIssueChoices(found);
        })
        .catch(onFail);
    },
    [account, onFail],
  );

  // What the user opens they have read: each item is marked as it is first shown, when the
  // conversation opens or as it arrives, even while another change to it is on its way. Once
  // only, so that marking it unread while it is open holds, whether it was unread or already
  // read when the conversation opened.
  const shown = useRef(new Set<string>());
  useEffect(() => {
    const unread = readOnShowing(items, shown.current);
    if (unread.length === 0) return;
    bridge.markMailRead(account, unread, true).catch(onFail);
  }, [items, account, onFail]);

  // The reply at the foot: the conversation's draft that answers it, if there is one, kept in
  // order with its send.
  const replyDraft = view?.drafts.find((d) => d.mail.replyTo !== null && d.mail.forwarded === null) ?? null;
  // The reply's files: its draft's once the conversation is known, and those attached since.
  const replyFiles = useAttachments(account, view === null ? null : (replyDraft?.files ?? []), uploads, replyDraft?.files ?? []);
  const area = useRef<HTMLDivElement>(null);
  const replying = newest !== null && !(newest.auto !== null && items.every((i) => i.auto !== null));
  const dropping = useDropTarget(
    area,
    replying
      ? (drop) => {
          bridge.attachDropped(account, drop).then(replyFiles.add).catch(onFail);
        }
      : null,
  );
  const steps = useDraftSteps(onFail);
  // In a ticket, whether the foot writes a reply to the customer or a note for the team: as the
  // draft left it.
  const [kind, setKind] = useState<ReplyKind>("reply");
  const placeholder = useReplyPlaceholder(kind);
  const started = useRef(false);
  if (!started.current && view !== null) {
    started.current = true;
    steps.reset(replyDraft?.id ?? null);
    if (replyDraft?.mail.note === true) setKind("note");
  }

  // The menu bar's view of it, and iOS's bar's (decision 0146), and nothing once it closes.
  const starred = newest?.starred ?? null;
  const archivable = mailbox !== null;
  const filed = (mailbox === null ? undefined : newest?.filed.find((f) => f.mailbox === mailbox.id)?.folder) ?? null;
  const labelled = [...new Set(items.flatMap((i) => i.labels))].sort().join(" ");
  useEffect(() => {
    onReading(starred === null ? null : { starred, archivable, filed, labelled: labelled === "" ? [] : labelled.split(" "), replying });
  }, [starred, archivable, filed, labelled, replying, onReading]);
  // Deleting from the Trash is for good, so it asks first, here where the system's bar asked.
  const [asking, setAsking] = useState(false);
  useEffect(
    () => () => {
      actions.current = null;
      onReading(null);
    },
    [actions, onReading],
  );

  if (live.state === "failed") return <MailPlaceholder>{t("mail-app-failed", { detail: t(describe(live.error)) })}</MailPlaceholder>;
  if (view === null) return <MailPlaceholder>{t("mail-app-loading")}</MailPlaceholder>;
  if (newest === null) return <MailPlaceholder>{t("mail-app-gone")}</MailPlaceholder>;

  const all = items.map((i) => i.id);
  // What a reply answers: the newest item that is not a ticket's note, since a note is the team's.
  const answered = items.findLast((i) => i.note !== true) ?? newest;
  // The conversation's ticket in the mailbox it is read in, and who holds it.
  const ticket = mailbox === null ? undefined : items[0]?.tickets?.find((k) => k.mailbox === mailbox.id);
  const claim = mailbox === null ? undefined : items.flatMap((i) => i.claims).find((c) => c.mailbox === mailbox.id);
  const noting = ticket !== undefined && mailbox !== null && kind === "note";
  const reply = (body: Record<string, unknown> | null): Composed => {
    const kept = replyDraft === null || replyDraft.mail.note === true ? null : (replyDraft.mail as Composed);
    const base: Composed = noting
      ? { ...emptyMail(), from: mailbox.id, to: [mailbox.audience], subject: subjectWith("re", answered.subject), replyTo: answered.id, note: true }
      : { ...(kept ?? onReplyTo(answered, false)), note: false };
    return { ...base, body, attachments: [...replyFiles.ids] };
  };
  const sender = mine.has(answered.from) ? (answered.to[0] ?? answered.from) : answered.from;

  const replyTo = (item: MailItem, everyone: boolean): void => onWrite({ title: t("mail-app-reply"), id: null, mail: onReplyTo(item, everyone), sendAt: null });
  const forward = (item: MailItem): void =>
    onWrite({
      title: t("mail-app-forward"),
      id: null,
      mail: forwarding(item, mailbox?.id ?? own?.id ?? null, subjectWith("fwd", item.subject)),
      sendAt: null,
    });
  const file = (folder: string): void => {
    if (mailbox === null) return;
    bridge.fileMail(account, all, mailbox.id, folder).catch(onFail);
    if (folder !== "inbox") onClose();
  };
  const star = (on: boolean): void => {
    bridge.starMail(account, newest.id, on).catch(onFail);
  };
  // The newest item someone else wrote: what the user wrote is always read.
  const received = items.findLast((i) => !mine.has(i.author)) ?? null;
  const markUnread = (): void => {
    if (received !== null) bridge.markMailRead(account, [received.id], false).catch(onFail);
    onClose();
  };
  const inTrash = mailbox !== null && newest.filed.some((f) => f.mailbox === mailbox.id && f.folder === "trash");
  // Delete moves it to the Trash; from the Trash, it is deleted for good (decision 0080).
  const remove = (): void => file(mailbox?.id === undefined ? "trash" : inTrash ? "deleted" : "trash");
  const label = (id: string, on: boolean): void => {
    bridge.labelMail(account, newest.id, id, on).catch(onFail);
  };
  actions.current = {
    reply: (everyone) => replyTo(answered, everyone),
    forward: () => forward(answered),
    archive: () => file("archive"),
    markUnread,
    star: () => star(!newest.starred),
    file,
    delete: () => (inTrash ? setAsking(true) : remove()),
    label,
    discuss: () => onDiscuss(newest),
  };

  return (
    <div ref={area} className="drop-area">
    <MailReader
      items={items}
      {...(titleBar === undefined ? {} : { titleBar })}
      stopped={(item) => {
        const stopped = held.get(item.id)?.stopped ?? null;
        return stopped === null ? null : { name: stopped.name, onRetry: () => bridge.retryUpload(account, stopped.id).catch(onFail) };
      }}
      mailbox={mailbox}
      folders={navigation?.folders ?? []}
      labels={navigation?.labels ?? []}
      refusal={(item) => (item.refused === null ? "" : t(refusalText((item.refused as bridge.RefusedPost).refusal)))}
      before={outside.before}
      content={outside.content}
      {...(ticket === undefined || mailbox === null
        ? {}
        : {
            ticket: (
              <TicketFields
                ticket={ticketOf(ticket, claim)}
                onStatus={(status) => bridge.setTicket(account, conversation, mailbox.id, status, null).catch(onFail)}
                onPriority={(priority) => bridge.setTicket(account, conversation, mailbox.id, null, priority).catch(onFail)}
                onClaim={(on) => bridge.claimMail(account, conversation, mailbox.id, on).catch(onFail)}
                issues={{
                  onOpen: (issue) => openLink(`coldline:${issue.id}`),
                  onUnlink: (issue) => bridge.linkTicketIssue(account, conversation, mailbox.id, issue.id, false).catch(onFail),
                  picker: {
                    choices: issueChoices,
                    linked: (ticket.issues ?? []).map((i) => i.id),
                    onSearch: findIssues,
                    onChoose: (issue) => bridge.linkTicketIssue(account, conversation, mailbox.id, issue.id, true).catch(onFail),
                  },
                }}
              />
            ),
          })}
      on={{
        onReply: replyTo,
        onForward: forward,
        onFile: file,
        onDelete: remove,
        onStar: star,
        onMarkUnread: markUnread,
        onLabel: label,
        onDecide: (item, approve) => bridge.decideMail(account, item.id, approve).catch(onFail),
        onClaim: (on) => {
          if (mailbox !== null) bridge.claimMail(account, conversation, mailbox.id, on).catch(onFail);
        },
        onDone: (done) => {
          if (mailbox !== null) bridge.mailDone(account, conversation, mailbox.id, done).catch(onFail);
        },
        onDiscuss: () => onDiscuss(newest),
        onDiscard: (item) => {
          const change = item.refused === null ? held.get(item.id)?.change : (item.refused as bridge.RefusedPost).change;
          if (change !== undefined) bridge.discard(account, change).catch(onFail);
        },
        onBack: onClose,
      }}
      reply={
        !replying
          ? null
          : {
              placeholder: ticket === undefined ? t("mail-app-reply-to", { name: person(sender).name }) : placeholder,
              ...(ticket === undefined || mailbox === null
                ? {}
                : {
                    note: noting,
                    above: <ReplyKindSwitch kind={kind} onKind={setKind} customer={person(sender).address ?? person(sender).name} mailbox={`${mailbox.address ?? ""}@`} />,
                  }),
              draft: (replyDraft?.mail.body as Record<string, unknown> | null | undefined) ?? null,
              attachments: replyFiles.views,
              dropping,
              onAttach: () => {
                bridge.attachChosen(account, t("mail-app-attach-title")).then(replyFiles.add).catch(onFail);
              },
              onPasteFiles: (pasted) => {
                attachPasted(account, pasted, t("mail-app-pasted-name")).then(replyFiles.add).catch(onFail);
              },
              onRemoveAttachment: replyFiles.remove,
              onDraft: (body) => {
                const mail = body === null ? null : composed(reply(body as Record<string, unknown>));
                steps.then(async (draft) => {
                  if (mail === null) {
                    if (draft !== null) await bridge.clearMailDraft(account, draft);
                    replyFiles.saved();
                    return null;
                  }
                  const kept = await bridge.saveMailDraft(account, draft, mail, null);
                  replyFiles.saved();
                  return kept;
                });
              },
              onSend: (body) => {
                const mail = composed(reply(body as Record<string, unknown>));
                replyFiles.clear();
                steps.then(async (draft) => {
                  await bridge.sendMail(account, draft, mail);
                  return null;
                });
              },
            }
      }
      toolbar={toolbar}
    />
    <ConfirmDelete
      count={asking ? 1 : null}
      onCancel={() => setAsking(false)}
      onDelete={() => {
        setAsking(false);
        remove();
      }}
    />
    </div>
  );
}
