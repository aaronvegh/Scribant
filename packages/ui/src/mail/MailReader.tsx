/**
 * The reading pane (spec 8.3, `focus-mail.png`): a conversation's subject, its items, and a reply
 * at the foot. The toolbar replies, archives, and opens a Chat conversation about it; its menu
 * replies to all, forwards, stars, marks unread, moves to a folder and labels. Earlier items are
 * folded under "2 earlier messages", except those unread.
 *
 * An item that asks the user to approve or decline it says so above the items, with the two
 * answers. In a role mailbox, a strip says who claimed it, and lets the user claim it, let it
 * go, or mark it done. What the user sent says who has opened it.
 *
 * In a message window of its own, the toolbar is the window's title bar, with room for the
 * window's controls on the Mac, as a compose window's is (decision 0075).
 *
 * A support ticket's fields stand in place of the claim, and its internal notes are marked as
 * never sent and read only by the mailbox's people (decision 0103).
 *
 * An item's files sit at its end (decision 0076); mail held because a file stopped uploading
 * says so. The reply at the foot takes files as Mail's compose window does: from Attach, a
 * paste, or a drop.
 */

import { ArrowLeft, Archive, Check, CornerUpLeft, Inbox, Lock, MessageSquare, MoreHorizontal, Paperclip, Trash2, X } from "lucide-react";
import { Fragment, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";
import type { JSONContent } from "@tiptap/core";

import { AttachmentList } from "../attachments/Attachments.tsx";
import type { Attachment } from "../attachments/types.ts";
import { Avatar } from "../avatar/Avatar.tsx";
import { Badge } from "../badge/Badge.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { RichText } from "../chat/RichText.tsx";
import { DeliveryNotes } from "../gateway/Gateway.tsx";
import { Composer } from "../composer/Composer.tsx";
import { hasWords, richTextChars, sendable } from "../composer/count.ts";
import { useStrings } from "../l10n/Strings.tsx";
import { Menu, MenuItem, MenuTrigger, Submenu } from "../menu/Menu.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { ConfirmDelete } from "./ConfirmDelete.tsx";
import { useStacked } from "../shell/Column.tsx";
import { useMailNarrow } from "./MailLayout.tsx";
import type { Mailbox, MailItem, MailTag } from "./types.ts";
import { useMailWords } from "./words.ts";

import "../chat/rich-text.css";
import "../support/ticket.css";
import "./mail-reader.css";

/** How long typing pauses before the reply's draft is kept. */
const KEEP_AFTER = 800;

export interface MailReaderHandlers {
  readonly onReply: (item: MailItem, all: boolean) => void;
  readonly onForward: (item: MailItem) => void;
  /** Files the conversation: `archive`, `inbox`, or a folder's id. */
  readonly onFile: (folder: string) => void;
  /** Moves it to the Trash; from the Trash, deletes it for good, once the person agrees. */
  readonly onDelete: () => void;
  readonly onStar: (on: boolean) => void;
  readonly onMarkUnread: () => void;
  readonly onLabel: (label: string, on: boolean) => void;
  readonly onDecide: (item: MailItem, approve: boolean) => void;
  /** Claims the conversation in the role mailbox, or lets it go. */
  readonly onClaim: (on: boolean) => void;
  readonly onDone: (done: boolean) => void;
  readonly onDiscuss: () => void;
  /** Drops mail Mail refused to send. */
  readonly onDiscard: (item: MailItem) => void;
  /** In a narrow column: back to the list. */
  readonly onBack?: () => void;
}

export interface MailReaderProps {
  readonly items: readonly MailItem[];
  /** The mailbox it is read in, for filing and claims. */
  readonly mailbox: Mailbox | null;
  readonly folders: readonly MailTag[];
  readonly labels: readonly MailTag[];
  readonly on: MailReaderHandlers;
  /** The reply being written, kept as a draft as the user types. */
  readonly reply: ReplyProps | null;
  /** Why Mail refused an item, in words. */
  readonly refusal?: (item: MailItem) => string;
  /** For mail held because a file it names stopped uploading: the file, and trying again. */
  readonly stopped?: (item: MailItem) => { readonly name: string; readonly onRetry: () => void } | null;
  /**
   * In a message window: the toolbar is the title bar, and with `"controls"` makes room for the
   * window's controls on the Mac, which full screen hides.
   */
  readonly titleBar?: "controls" | "plain";
  /** In place of the claim: a support ticket's fields. */
  readonly ticket?: ReactNode;
  /**
   * Whether the page draws its toolbar. Under touch on iOS its actions are to be items of the
   * system's bar, as a Chat conversation's are, and the page draws none (decision 0132).
   */
  readonly toolbar?: boolean;
  /** What comes before an item in the conversation: the gateway's banner over mail from outside. */
  readonly before?: (item: MailItem) => ReactNode;
  /** In place of an item's rich text: mail from outside as its sender wrote it, or null. */
  readonly content?: (item: MailItem) => ReactNode;
}

export interface ReplyProps {
  /** "Reply to Dana Whitfield". */
  readonly placeholder: string;
  readonly draft: Record<string, unknown> | null;
  /** Keeps the reply, or with none, drops it. It is kept again when its files change. */
  readonly onDraft: (body: JSONContent | null) => void;
  /** Sends the reply, with the files attached, which the app holds. */
  readonly onSend: (body: JSONContent) => void;
  /** The files attached, as the app holds them. */
  readonly attachments?: readonly Attachment[];
  readonly onAttach?: () => void;
  readonly onPasteFiles?: (files: readonly File[]) => void;
  readonly onRemoveAttachment?: (file: string) => void;
  /** Whether files are dragged over the conversation, to be attached to the reply. */
  readonly dropping?: boolean;
  /** Over the box: a ticket's switch between a reply and a note. */
  readonly above?: ReactNode;
  /** Whether it is a ticket's internal note, not mail. */
  readonly note?: boolean;
}

export function MailReader({ items, mailbox, folders, labels, on, reply, refusal, stopped, titleBar, toolbar = true, ticket, before, content }: MailReaderProps): ReactNode {
  const t = useStrings();
  const subjectId = useId();
  const { me } = useChat();
  const narrow = useMailNarrow();
  // In iOS's stack the system's bar goes back (decision 0127).
  const stacked = useStacked();
  const [unfolded, setUnfolded] = useState(false);
  // Deleting from the Trash is for good, so it asks first.
  const [asking, setAsking] = useState(false);
  const newest = items.at(-1);
  if (newest === undefined) return null;

  // What Reply and Forward act on: the newest item that is not a ticket's note, since a note is
  // the team's alone.
  const answered = items.findLast((i) => i.note !== true) ?? newest;
  const role = mailbox?.kind === "role";
  const filed = mailbox === null ? undefined : newest.filed.find((f) => f.mailbox === mailbox.id)?.folder;
  const starred = items.some((i) => i.starred);
  const labelled = new Set(items.flatMap((i) => i.labels));
  const awaiting = items.filter((i) => i.approval && i.author !== me && !i.decisions.some((d) => d.by === me));
  const claim = mailbox === null ? undefined : items.flatMap((i) => i.claims).find((c) => c.mailbox === mailbox.id);

  // Earlier items fold away, but not those the user has not read.
  const folded = unfolded ? [] : items.slice(0, -1).filter((i) => i.read);
  const shown = items.filter((i) => !folded.includes(i));

  return (
    <section className="cl-mail-reader-pane" aria-label={newest.subject}>
      {toolbar && (
      <div className="cl-mail-toolbar" role="toolbar" aria-label={t("mail-actions")} data-title-bar={titleBar} {...(titleBar === undefined ? {} : { "data-tauri-drag-region": true })}>
        {titleBar === "controls" && <span className="cl-mail-window-controls" data-tauri-drag-region />}
        {narrow && !stacked && on.onBack !== undefined && <Button variant="quiet" icon={ArrowLeft} aria-label={t("mail-back")} onPress={on.onBack} />}
        <Button variant="secondary" icon={CornerUpLeft} onPress={() => on.onReply(answered, false)}>
          {t("mail-reply")}
        </Button>
        {filed === undefined ? (
          <Button variant="secondary" icon={Archive} onPress={() => on.onFile("archive")} isDisabled={mailbox === null}>
            {t("mail-archive-action")}
          </Button>
        ) : (
          <Button variant="secondary" icon={Inbox} onPress={() => on.onFile("inbox")}>
            {t("mail-move-to-inbox")}
          </Button>
        )}
        <Tooltip content={t(filed === "trash" ? "mail-delete-forever-action" : "mail-delete")}>
          <Button
            variant="secondary"
            icon={Trash2}
            aria-label={t(filed === "trash" ? "mail-delete-forever-action" : "mail-delete")}
            isDisabled={mailbox === null}
            onPress={() => (filed === "trash" ? setAsking(true) : on.onDelete())}
          />
        </Tooltip>
        <ConfirmDelete count={asking ? 1 : null} onCancel={() => setAsking(false)} onDelete={on.onDelete} />
        <MenuTrigger>
          <Button variant="quiet" icon={MoreHorizontal} aria-label={t("mail-more")} />
          <Menu aria-label={t("mail-more")}>
            <MenuItem id="reply-all" onAction={() => on.onReply(answered, true)}>
              {t("mail-reply-all")}
            </MenuItem>
            <MenuItem id="forward" onAction={() => on.onForward(answered)}>
              {t("mail-forward")}
            </MenuItem>
            <MenuItem id="star" onAction={() => on.onStar(!starred)}>
              {t(starred ? "mail-unstar" : "mail-star")}
            </MenuItem>
            <MenuItem id="unread" onAction={on.onMarkUnread}>
              {t("mail-mark-unread")}
            </MenuItem>
            {mailbox !== null && folders.length > 0 && (
              <Submenu label={t("mail-move-to")}>
                  {folders.map((f) => (
                    <MenuItem key={f.id} id={`folder:${f.id}`} onAction={() => on.onFile(f.id)} isDisabled={filed === f.id}>
                      {f.name}
                    </MenuItem>
                  ))}
              </Submenu>
            )}
            {labels.length > 0 && (
              <Submenu label={t("mail-labels")}>
                  {labels.map((l) => (
                    <MenuItem key={l.id} id={`label:${l.id}`} onAction={() => on.onLabel(l.id, !labelled.has(l.id))}>
                      {labelled.has(l.id) ? t("mail-label-remove", { label: l.name }) : t("mail-label-add", { label: l.name })}
                    </MenuItem>
                  ))}
              </Submenu>
            )}
          </Menu>
        </MenuTrigger>
        <span className="cl-mail-toolbar-gap" {...(titleBar === undefined ? {} : { "data-tauri-drag-region": true })} />
        <Button variant="secondary" icon={MessageSquare} onPress={on.onDiscuss}>
          {t("mail-discuss")}
        </Button>
      </div>
      )}
      <div className="cl-mail-reader-scroll" role="group" aria-labelledby={subjectId} tabIndex={0}>
        <h2 id={subjectId} className="cl-mail-subject">{newest.subject === "" ? t("mail-no-subject") : newest.subject}</h2>
        {[...labelled].length > 0 && (
          <div className="cl-mail-labels">
            {labels
              .filter((l) => labelled.has(l.id))
              .map((l) => (
                <Badge key={l.id} tone="neutral">
                  {l.name}
                </Badge>
              ))}
          </div>
        )}
        {awaiting.map((item) => (
          <Decision key={item.id} item={item} onDecide={on.onDecide} />
        ))}
        {ticket ?? (role && <ClaimStrip claim={claim} onClaim={on.onClaim} onDone={on.onDone} />)}
        {folded.length > 0 && (
          <AriaButton className="cl-mail-folded" onPress={() => setUnfolded(true)}>
            {t("mail-earlier", { count: folded.length })}
          </AriaButton>
        )}
        {shown.map((item) => (
          <Fragment key={item.id}>
            {before?.(item)}
            <ItemView
              item={item}
              onDiscard={on.onDiscard}
              stopped={stopped?.(item) ?? null}
              content={content?.(item) ?? null}
              noteFor={mailbox?.address === null || mailbox?.address === undefined ? t("ticket-note-mailbox") : `${mailbox.address}@`}
              {...(refusal === undefined ? {} : { refusal: refusal(item) })}
            />
          </Fragment>
        ))}
      </div>
      {reply !== null && <ReplyBox key={newest.conversation} {...reply} />}
    </section>
  );
}

/** "Priya Nair asks you to approve this", with the two answers. */
function Decision({ item, onDecide }: { readonly item: MailItem; readonly onDecide: (item: MailItem, approve: boolean) => void }): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  return (
    <div className="cl-mail-banner">
      <Banner
        tone="info"
        title={t("mail-approval-asked", { who: person(item.author).name })}
        actions={
          <>
            <Button variant="secondary" icon={X} onPress={() => onDecide(item, false)}>
              {t("mail-decline")}
            </Button>
            <Button variant="primary" icon={Check} onPress={() => onDecide(item, true)}>
              {t("mail-approve")}
            </Button>
          </>
        }
      >
        {t("mail-approval-final")}
      </Banner>
    </div>
  );
}

/** Who claimed it in a role mailbox, and what the user can do about it. */
function ClaimStrip({
  claim,
  onClaim,
  onDone,
}: {
  readonly claim: { readonly by: string; readonly done: boolean; readonly pending: boolean } | undefined;
  readonly onClaim: (on: boolean) => void;
  readonly onDone: (done: boolean) => void;
}): ReactNode {
  const t = useStrings();
  const { me, person } = useChat();
  const mine = claim?.by === me;
  return (
    <div className="cl-mail-claim" role="status" data-pending={claim?.pending || undefined}>
      <span className="cl-mail-claim-text">
        {claim === undefined
          ? t("mail-unclaimed")
          : mine
            ? t(claim.done ? "mail-claim-mine-done" : "mail-claim-mine")
            : t(claim.done ? "mail-claim-done" : "mail-claimed-by", { who: person(claim.by).name })}
      </span>
      {claim === undefined && (
        <Button variant="secondary" onPress={() => onClaim(true)}>
          {t("mail-claim")}
        </Button>
      )}
      {mine && (
        <>
          <Button variant="secondary" onPress={() => onDone(!claim.done)}>
            {t(claim.done ? "mail-not-done" : "mail-mark-done")}
          </Button>
          <Button variant="quiet" onPress={() => onClaim(false)}>
            {t("mail-release")}
          </Button>
        </>
      )}
    </div>
  );
}

function ItemView({
  item,
  refusal,
  stopped,
  onDiscard,
  content,
  noteFor,
}: {
  readonly item: MailItem;
  readonly content: ReactNode;
  /** For a ticket's note, the mailbox whose people alone read it: "support@". */
  readonly noteFor: string;
  readonly refusal?: string;
  readonly stopped: { readonly name: string; readonly onRetry: () => void } | null;
  readonly onDiscard: (item: MailItem) => void;
}): ReactNode {
  const t = useStrings();
  const { me, person, now } = useChat();
  const words = useMailWords(now());
  const from = person(item.from);
  const names = (ids: readonly string[]) => words.list(ids.map((id) => person(id).name));
  const at = new Date(item.at);
  const addressed = [
    item.to.length > 0 ? t("mail-to", { who: names(item.to) }) : null,
    item.cc.length > 0 ? t("mail-cc", { who: names(item.cc) }) : null,
    item.bcc.length > 0 ? t("mail-bcc", { who: names(item.bcc) }) : null,
  ].filter((line): line is string => line !== null);
  const sentByOther = person(item.author).name !== from.name;
  // A ticket's internal note: by its author, marked as never sent, and for the mailbox's people.
  const note = item.note === true;
  const who = note ? person(item.author) : from;
  return (
    <article
      className={note ? "cl-mail-item cl-ticket-note" : "cl-mail-item"}
      data-pending={(item.pending && item.refused === null) || undefined}
      aria-label={note ? t("ticket-note-item", { who: who.name, time: words.stamp(at) }) : t("mail-item-label", { who: from.name, time: words.stamp(at) })}
    >
      {item.author === me && (item.delivery?.length ?? 0) > 0 && <DeliveryNotes delivery={item.delivery ?? []} address={(contact) => person(contact).address ?? person(contact).name} />}
      <header className="cl-mail-item-header">
        <Avatar name={who.name} color={who.color} decorative />
        <div className="cl-mail-item-who">
          <span className="cl-mail-item-from">
            {who.name}
            {note && (
              <Badge tone="neutral" icon={Lock}>
                {t("ticket-note-label")}
              </Badge>
            )}
            {!note && from.outside === true && <Badge tone="outside">{t("mail-outside")}</Badge>}
            {!note && sentByOther && <span className="cl-mail-item-by">{t("mail-sent-by", { who: person(item.author).name })}</span>}
          </span>
          <span className="cl-mail-item-to">{note ? t("ticket-note-who", { mailbox: noteFor }) : addressed.join(", ")}</span>
        </div>
        <time className="cl-mail-item-time" dateTime={item.at}>
          {words.stamp(at)}
        </time>
      </header>
      <ItemMarks item={item} date={words.date} />
      <div className="cl-mail-item-body">{content !== null ? content : item.body !== null && <RichText doc={item.body} />}</div>
      <AttachmentList variant="message" attachments={item.attachments} />
      {item.decisions.length > 0 && (
        <ul className="cl-mail-item-notes">
          {item.decisions.map((d) => (
            <li key={d.by}>{t(d.decision === "approved" ? "mail-approved-by" : "mail-declined-by", { who: d.by === me ? t("mail-you") : person(d.by).name })}</li>
          ))}
        </ul>
      )}
      {item.author === me && item.receipts.length > 0 && (
        <p className="cl-mail-item-receipts">{t("mail-read-by", { who: names(item.receipts.map((r) => r.reader)) })}</p>
      )}
      {stopped !== null && item.refused === null && (
        <div className="cl-mail-item-refused" role="status">
          <span>{t("mail-file-stopped", { name: stopped.name })}</span>
          <Button variant="quiet" onPress={stopped.onRetry}>
            {t("attachment-try-again")}
          </Button>
          <Button variant="quiet" onPress={() => onDiscard(item)}>
            {t("mail-discard")}
          </Button>
        </div>
      )}
      {item.refused !== null && (
        <div className="cl-mail-item-refused" role="status">
          <span>{refusal === undefined ? t("mail-not-sent") : t("mail-not-sent-because", { reason: refusal })}</span>
          <Button variant="quiet" onPress={() => onDiscard(item)}>
            {t("mail-discard")}
          </Button>
        </div>
      )}
    </article>
  );
}

/** Important, a response asked for by a time, an automatic reply, forwarded. */
function ItemMarks({ item, date }: { readonly item: MailItem; readonly date: (at: Date) => string }): ReactNode {
  const t = useStrings();
  const marks: ReactNode[] = [];
  if (item.importance === "high") marks.push(<Badge key="high" tone="accent">{t("mail-important")}</Badge>);
  if (item.importance === "low") marks.push(<Badge key="low" tone="neutral">{t("mail-low-importance")}</Badge>);
  if (item.respondBy !== null) marks.push(<Badge key="respond" tone="neutral">{t("mail-respond-by", { date: date(new Date(item.respondBy)) })}</Badge>);
  if (item.auto === "away") marks.push(<Badge key="auto" tone="neutral">{t("mail-auto-away")}</Badge>);
  if (item.auto === "forwarded") marks.push(<Badge key="auto" tone="neutral">{t("mail-auto-forwarded")}</Badge>);
  else if (item.forwarded !== null) marks.push(<Badge key="fwd" tone="neutral">{t("mail-forwarded")}</Badge>);
  return marks.length === 0 ? null : <div className="cl-mail-item-marks">{marks}</div>;
}

/** The reply at the foot, kept as a draft as the user types; ⌘Enter sends. */
function ReplyBox({ placeholder, draft, onDraft, onSend, attachments = [], onAttach, onPasteFiles, onRemoveAttachment, dropping = false, above, note = false }: ReplyProps): ReactNode {
  const t = useStrings();
  const { imageUrl } = useChat();
  const waiting = useRef<{ timer: number; doc: JSONContent } | null>(null);
  const files = attachments.length;
  const latest = useRef({ onDraft, files, doc: draft as JSONContent | null });
  latest.current = { ...latest.current, onDraft, files };
  const keep = (doc: JSONContent | null) => {
    const words = doc !== null && hasWords(doc);
    latest.current.onDraft(words ? sendable(doc) : latest.current.files > 0 ? { type: "doc", content: [{ type: "paragraph" }] } : null);
  };
  const flush = () => {
    const pending = waiting.current;
    if (pending !== null) {
      window.clearTimeout(pending.timer);
      waiting.current = null;
      keep(pending.doc);
    }
  };
  // What was typed is kept when the reply goes, as when the person opens other mail.
  useEffect(() => flush, []);
  // The files attached changed: the draft is kept with them at once.
  const fileKey = attachments.map((a) => a.id).join(",");
  const keptFiles = useRef(fileKey);
  useEffect(() => {
    if (keptFiles.current === fileKey) return;
    keptFiles.current = fileKey;
    if (waiting.current !== null) {
      window.clearTimeout(waiting.current.timer);
      waiting.current = null;
    }
    keep(latest.current.doc);
  }, [fileKey]);
  return (
    <div className="cl-mail-reply">
      {above}
      <Composer
        placeholder={placeholder}
        sendKey="modEnter"
        {...(note ? { tone: "note" as const } : {})}
        {...(draft === null ? {} : { initialContent: draft })}
        {...(imageUrl === undefined ? {} : { imageUrl })}
        above={<AttachmentList variant="composer" attachments={attachments} {...(onRemoveAttachment === undefined ? {} : { onRemove: onRemoveAttachment })} />}
        {...(onAttach === undefined
          ? {}
          : {
              actions: (
                <Tooltip content={t("attachment-attach")}>
                  <AriaButton className="cl-format-button" aria-label={t("attachment-attach")} onPress={onAttach}>
                    <Paperclip aria-hidden="true" focusable="false" className="cl-format-icon" />
                  </AriaButton>
                </Tooltip>
              ),
            })}
        {...(onPasteFiles === undefined ? {} : { onPasteFiles })}
        dropping={dropping}
        {...(files > 0 ? { canSend: true } : {})}
        onChange={(doc) => {
          latest.current.doc = doc;
          if (waiting.current !== null) window.clearTimeout(waiting.current.timer);
          waiting.current = { doc, timer: window.setTimeout(flush, KEEP_AFTER) };
        }}
        onSend={(body) => {
          if (waiting.current !== null) {
            window.clearTimeout(waiting.current.timer);
            waiting.current = null;
          }
          onSend(body);
        }}
      />
    </div>
  );
}
