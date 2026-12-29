/**
 * Writing mail (spec 8.3, decision 0075): the whole of a compose window, as in Mac mail. A
 * toolbar across the top, which is the window's title bar, holds the title, the formatting
 * toggle, templates, the mail's options and Send, whose menu sends it later. Under it, one line
 * each for To (with Cc and Bcc when asked for), the subject and, with more than one mailbox, who
 * it is from; then the words, filling the rest. ⌘Return sends from anywhere in it.
 *
 * What is written is kept as a draft as the person writes. Closing the window is the app's to
 * handle: the handle says whether anything is written or was changed, and keeps the draft at once.
 *
 * Files are attached as in Mac mail (decision 0076): from the toolbar's paperclip or ⇧⌘A, a
 * paste, or a drop on the window, which the app hands to the handle. An image is placed in the
 * words at the caret; other files sit in a row under the fields.
 */

import type { JSONContent } from "@tiptap/core";
import { CaseSensitive, ChevronDown, Clock, FileText, Paperclip, SlidersHorizontal } from "lucide-react";
import { useEffect, useImperativeHandle, useRef, useState, type ReactNode, type Ref } from "react";
import { Button as AriaButton, DialogTrigger, ToggleButton } from "react-aria-components";

import { AttachmentList } from "../attachments/Attachments.tsx";
import { isImage, type Attached, type Attachment } from "../attachments/types.ts";
import { Button } from "../button/Button.tsx";
import { Checkbox } from "../checkbox/Checkbox.tsx";
import { WhenDialog } from "../chat/WhenDialog.tsx";
import { useChat } from "../chat/environment.tsx";
import { sendLaterPresets, withinAYear } from "../chat/when.ts";
import { Composer, type ComposerHandle } from "../composer/Composer.tsx";
import { hasWords as wrote, richTextChars, sendable } from "../composer/count.ts";
import { DateTimeField } from "../date-time-field/DateTimeField.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { Menu, MenuItem, MenuTrigger } from "../menu/Menu.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { Popover } from "../popover/Popover.tsx";
import { Select } from "../select/Select.tsx";
import { TextField } from "../text-field/TextField.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { mailboxName } from "./MailNav.tsx";
import { MixedRecipients } from "../gateway/Gateway.tsx";
import { looksLikeAddress, RecipientField } from "./RecipientField.tsx";
import type { Composed, Mailbox, MailTemplate, Recipient } from "./types.ts";
import { useMailWords } from "./words.ts";

import "../chat/chat-composer.css";
import "./mail-compose.css";

/** How long writing pauses before the draft is kept. */
const KEEP_AFTER = 800;

/** The most a subject holds (decision 0065). */
export const SUBJECT_MOST = 300;

/** What the app may ask of the window's mail as the window closes. */
export interface MailComposeHandle {
  /** Whether it holds anything: a recipient, a subject or words. */
  readonly hasContent: () => boolean;
  /** Whether the person changed anything since the window opened. */
  readonly changed: () => boolean;
  /** Keeps the draft now, rather than after the pause. */
  readonly keepNow: () => void;
  /** Keeps nothing more: the window is closing, and its draft was kept, sent or deleted. */
  readonly stop: () => void;
  /** Places files just attached, as from a drop on the window. */
  readonly add: (files: readonly Attached[]) => void;
}

export interface MailComposeProps {
  /** "New Message", "Reply", "Forward": the title until the mail has a subject, which then is. */
  readonly title: string;
  /** Told the title as it changes, for the window's own. */
  readonly onTitle?: (title: string) => void;
  /** The mail as the window opens: its draft. */
  readonly initial: Composed;
  /** When the draft was to be sent, if it was scheduled. */
  readonly sendAt: string | null;
  /** The mailboxes the user may send from; the first is the default. */
  readonly mailboxes: readonly Mailbox[];
  readonly candidates: readonly Recipient[];
  readonly templates: readonly MailTemplate[];
  /** Keeps the draft, scheduled for `sendAt` or not. */
  readonly onDraft: (mail: Composed, sendAt: Date | null) => void;
  /** Sends it now; the window then closes. */
  readonly onSend: (mail: Composed) => void;
  /** It was scheduled; the window then closes. */
  readonly onScheduled: () => void;
  /** On the Mac, whether the toolbar makes room for the window's controls. */
  readonly windowControls?: boolean;
  /**
   * Whether the toolbar shows the title. In a sheet of the system's on iOS the sheet's bar shows
   * it instead, from `onTitle` (decision 0129).
   */
  readonly titled?: boolean;
  /** The files `ids` names, as they are shown, with their progress. */
  readonly files?: (ids: readonly string[]) => readonly Attachment[];
  /** Shows the system's panel to choose files, and attaches them. */
  readonly onAttach?: () => Promise<readonly Attached[]>;
  /** Attaches files pasted into the words. */
  readonly onPasteFiles?: (files: readonly File[]) => Promise<readonly Attached[]>;
  /** A file taken out, once the draft no longer names it, for its upload to stop. */
  readonly onRemoved?: (file: string) => void;
  /** Whether files are dragged over the window. */
  readonly dropping?: boolean;
  readonly ref?: Ref<MailComposeHandle>;
}

function hasWords(body: JSONContent | Record<string, unknown> | null): boolean {
  return wrote(body as JSONContent | null);
}

export function MailCompose({
  title: untitled,
  onTitle,
  initial,
  sendAt: initialSendAt,
  mailboxes,
  candidates,
  templates,
  onDraft,
  onSend,
  onScheduled,
  windowControls = true,
  titled = true,
  files,
  onAttach,
  onPasteFiles,
  onRemoved,
  dropping = false,
  ref,
}: MailComposeProps): ReactNode {
  const t = useStrings();
  const { now, person, imageUrl } = useChat();
  const words = useMailWords(now());
  // A reply to someone outside answers their contact, who is no candidate: named by the
  // environment, which asks for contacts it does not know yet.
  const contact = (id: string): Recipient | undefined => {
    const who = person(id);
    return who.outside === true ? { id, name: who.name, kind: "person", outside: true } : undefined;
  };
  const [mail, setMail] = useState<Composed>(initial);
  const [sendAt, setSendAt] = useState<Date | null>(initialSendAt === null ? null : new Date(initialSendAt));
  const [copies, setCopies] = useState(initial.cc.length > 0 || initial.bcc.length > 0);
  const [formatting, setFormatting] = useState(false);
  const [choosing, setChoosing] = useState(false);
  // A template replaces the words; the editor is made again to show them.
  const [bodyKey, setBodyKey] = useState(0);
  const changed = useRef(false);
  const composer = useRef<ComposerHandle>(null);
  const latest = useRef({ mail, sendAt, onDraft });
  latest.current = { mail, sendAt, onDraft };
  const timer = useRef<number | null>(null);
  // Once the mail is sent or scheduled, nothing more is kept: the words clearing after a send
  // would otherwise keep what was sent as a new draft as the window closes.
  const finished = useRef(false);

  const keepNow = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    if (finished.current) return;
    latest.current.onDraft(latest.current.mail, latest.current.sendAt);
  };
  const keepSoon = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    if (finished.current) return;
    timer.current = window.setTimeout(keepNow, KEEP_AFTER);
  };
  const change = (next: Partial<Composed>) => {
    setMail((m) => ({ ...m, ...next }));
    changed.current = true;
    keepSoon();
  };
  // What was written is kept if the window goes some other way.
  useEffect(
    () => () => {
      if (timer.current !== null) keepNow();
    },
    [],
  );

  /** Images into the words at the caret, as Mac mail places them; other files in the row. */
  const add = (attached: readonly Attached[]) => {
    const others: string[] = [];
    for (const file of attached) {
      if (isImage(file.mediaType) && composer.current !== null) composer.current.insertImage(file.id, file.name);
      else others.push(file.id);
    }
    if (others.length > 0) {
      const now = latest.current.mail.attachments;
      change({ attachments: [...now, ...others.filter((id) => !now.includes(id))] });
    }
  };
  const remove = (file: string) => {
    const next = { ...latest.current.mail, attachments: latest.current.mail.attachments.filter((id) => id !== file) };
    latest.current.mail = next;
    setMail(next);
    changed.current = true;
    keepNow();
    onRemoved?.(file);
  };
  const attachFrom = (attaching: Promise<readonly Attached[]> | undefined) => {
    attaching?.then(add).catch((error: unknown) => console.debug("attaching files", error));
  };

  useImperativeHandle(ref, () => ({
    hasContent: () => {
      const m = latest.current.mail;
      return m.to.length + m.cc.length + m.bcc.length > 0 || m.subject.trim() !== "" || hasWords(m.body) || m.attachments.length > 0;
    },
    changed: () => changed.current,
    keepNow,
    stop: () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
      timer.current = null;
      finished.current = true;
    },
    add,
  }));

  const title = mail.subject.trim() === "" ? untitled : mail.subject.trim();
  const latestOnTitle = useRef(onTitle);
  latestOnTitle.current = onTitle;
  useEffect(() => latestOnTitle.current?.(title), [title]);

  const from = mail.from ?? mailboxes[0]?.id ?? null;
  const addressed = mail.to.length + mail.cc.length + mail.bcc.length > 0;
  const ready = addressed && (mail.subject.trim() !== "" || hasWords(mail.body) || mail.attachments.length > 0);
  // Mail to people inside the team and outside it at once is warned of (spec 8.3).
  const everyone = [...mail.to, ...mail.cc, ...mail.bcc].map((id) => candidates.find((c) => c.id === id) ?? (looksLikeAddress(id) ? { id, name: id, kind: "person" as const, outside: true } : undefined));
  const outside = everyone.filter((c) => c?.outside === true).map((c) => c?.name ?? "");
  const mixed = outside.length > 0 && outside.length < everyone.length;
  const respondBy = mail.respondBy === null ? null : new Date(mail.respondBy);
  const presets = sendLaterPresets(now());
  const optionsSet = mail.importance !== null || mail.respondBy !== null || mail.approval;

  const send = (body: JSONContent | null) => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    if (!ready) return false;
    finished.current = true;
    onSend({ ...mail, from, body: body === null ? null : sendable(body) });
    return true;
  };
  const schedule = (at: Date) => {
    if (!ready) return;
    setSendAt(at);
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    onDraft({ ...mail, from }, at);
    finished.current = true;
    onScheduled();
  };

  return (
    // ⌘Return sends from anywhere in the window: the words' composer sends by itself, and its
    // handled key does not come on here.
    <div
      className="cl-compose"
      data-dropping={dropping || undefined}
      onKeyDown={(event) => {
        if (event.key === "Enter" && event.metaKey && !event.shiftKey && !event.altKey && !event.ctrlKey && !event.defaultPrevented) {
          event.preventDefault();
          send((mail.body as JSONContent | null) ?? null);
        }
        // ⇧⌘A attaches, as in Apple Mail.
        if (event.key.toLowerCase() === "a" && event.metaKey && event.shiftKey && !event.altKey && !event.ctrlKey && onAttach !== undefined) {
          event.preventDefault();
          attachFrom(onAttach());
        }
      }}
    >
      <header className="cl-compose-toolbar" data-tauri-drag-region>
        {windowControls && <span className="cl-compose-window-controls" data-tauri-drag-region />}
        {titled && (
          <h1 className="cl-compose-title" data-tauri-drag-region>
            {title}
          </h1>
        )}
        <div className="cl-compose-tools">
          <Tooltip content={t(formatting ? "composer-hide-formatting" : "composer-show-formatting")}>
            <ToggleButton className="cl-compose-tool" aria-label={t("composer-formatting")} isSelected={formatting} onChange={setFormatting}>
              <CaseSensitive aria-hidden="true" focusable="false" className="cl-compose-tool-icon" />
            </ToggleButton>
          </Tooltip>
          {onAttach !== undefined && (
            <Tooltip content={t("attachment-attach-shortcut")}>
              <AriaButton className="cl-compose-tool" aria-label={t("attachment-attach")} onPress={() => attachFrom(onAttach())}>
                <Paperclip aria-hidden="true" focusable="false" className="cl-compose-tool-icon" />
              </AriaButton>
            </Tooltip>
          )}
          {templates.length > 0 && (
            <MenuTrigger>
              <AriaButton className="cl-compose-tool" aria-label={t("mail-use-template")}>
                <FileText aria-hidden="true" focusable="false" className="cl-compose-tool-icon" />
              </AriaButton>
              <Menu aria-label={t("mail-use-template")}>
                {templates.map((tpl) => (
                  <MenuItem
                    key={tpl.id}
                    id={tpl.id}
                    onAction={() => {
                      change({ ...(tpl.subject === null ? {} : { subject: tpl.subject }), ...(tpl.body === null ? {} : { body: tpl.body }) });
                      setBodyKey((k) => k + 1);
                    }}
                  >
                    {tpl.name}
                  </MenuItem>
                ))}
              </Menu>
            </MenuTrigger>
          )}
          <DialogTrigger>
            <AriaButton className="cl-compose-tool" aria-label={t("mail-options")} data-set={optionsSet || undefined}>
              <SlidersHorizontal aria-hidden="true" focusable="false" className="cl-compose-tool-icon" />
            </AriaButton>
            <Popover title={t("mail-options")} placement="bottom end">
              <div className="cl-compose-options">
                <Select
                  label={t("mail-importance")}
                  selectedKey={mail.importance ?? "normal"}
                  onSelectionChange={(key) => change({ importance: key === null || key === "normal" ? null : String(key) })}
                >
                  <Option id="high">{t("mail-importance-high")}</Option>
                  <Option id="normal">{t("mail-importance-normal")}</Option>
                  <Option id="low">{t("mail-importance-low")}</Option>
                </Select>
                <div className="cl-compose-options-row">
                  <DateTimeField
                    label={t("mail-respond-by-label")}
                    value={respondBy}
                    onChange={(at) => change({ respondBy: at === null ? null : at.toISOString() })}
                    min={now()}
                    isInvalid={respondBy !== null && !withinAYear(now(), respondBy)}
                    errorMessage={t("when-within-a-year")}
                  />
                  {respondBy !== null && (
                    <Button variant="quiet" onPress={() => change({ respondBy: null })}>
                      {t("mail-respond-by-clear")}
                    </Button>
                  )}
                </div>
                <Checkbox isSelected={mail.approval} onChange={(approval) => change({ approval })}>
                  {t("mail-ask-approval")}
                </Checkbox>
              </div>
            </Popover>
          </DialogTrigger>
          <div className="cl-compose-send">
            <Button variant="primary" isDisabled={!ready} onPress={() => send((mail.body as JSONContent | null) ?? null)}>
              {t(sendAt === null ? "mail-send" : "mail-send-now")}
            </Button>
            <MenuTrigger>
              <AriaButton className="cl-button cl-send-menu" data-variant="primary" aria-label={t("mail-send-options")} isDisabled={!ready}>
                <ChevronDown className="cl-button-icon" aria-hidden="true" focusable="false" />
              </AriaButton>
              <Menu aria-label={t("mail-send-options")}>
                {presets.map((preset) => (
                  <MenuItem key={preset.id} id={preset.id} onAction={() => schedule(preset.at)}>
                    {t(preset.id === "monday" ? "chat-send-monday-at" : "chat-send-tomorrow-at", { time: words.time(preset.at) })}
                  </MenuItem>
                ))}
                <MenuItem id="custom" onAction={() => setChoosing(true)}>
                  {t("chat-send-custom")}
                </MenuItem>
              </Menu>
            </MenuTrigger>
          </div>
        </div>
      </header>

      {sendAt !== null && (
        <div className="cl-schedule-strip cl-compose-strip" role="status">
          <Clock className="cl-schedule-icon" aria-hidden="true" focusable="false" />
          <span className="cl-schedule-text">{t("mail-sends-at", { when: words.when(sendAt) })}</span>
          <AriaButton className="cl-schedule-button" onPress={() => setChoosing(true)}>
            {t("chat-schedule-change")}
          </AriaButton>
          <AriaButton
            className="cl-schedule-button"
            onPress={() => {
              setSendAt(null);
              onDraft({ ...mail, from }, null);
            }}
          >
            {t("chat-schedule-cancel")}
          </AriaButton>
        </div>
      )}

      <div className="cl-compose-fields">
        <RecipientField
          addresses
          variant="row"
          label={t("mail-field-to")}
          value={mail.to}
          onChange={(to) => change({ to })}
          candidates={candidates}
          known={contact}
          autoFocus={mail.to.length === 0}
          end={
            !copies && (
              <Button variant="quiet" onPress={() => setCopies(true)}>
                {t("mail-add-copies")}
              </Button>
            )
          }
        />
        {copies && (
          <>
            <RecipientField addresses variant="row" label={t("mail-field-cc")} value={mail.cc} onChange={(cc) => change({ cc })} candidates={candidates} known={contact} />
            <RecipientField addresses variant="row" label={t("mail-field-bcc")} value={mail.bcc} onChange={(bcc) => change({ bcc })} candidates={candidates} known={contact} />
          </>
        )}
        <div className="cl-compose-row">
          <span className="cl-recipient-row-label" aria-hidden="true">
            {t("mail-row-label", { field: t("mail-field-subject") })}
          </span>
          <TextField label={t("mail-field-subject")} hideLabel value={mail.subject} maxLength={SUBJECT_MOST} onChange={(subject) => change({ subject })} />
        </div>
        {mailboxes.length > 1 && (
          <div className="cl-compose-row">
            <span className="cl-recipient-row-label" aria-hidden="true">
              {t("mail-row-label", { field: t("mail-from") })}
            </span>
            <Select label={t("mail-from")} hideLabel selectedKey={from} onSelectionChange={(key) => key !== null && change({ from: String(key) })}>
              {mailboxes.map((m) => (
                <Option key={m.id} id={m.id}>
                  {mailboxName(m, person)}
                </Option>
              ))}
            </Select>
          </div>
        )}
        {mail.attachments.length > 0 && files !== undefined && (
          <div className="cl-compose-row cl-compose-files">
            <AttachmentList variant="composer" attachments={files(mail.attachments)} onRemove={remove} />
          </div>
        )}
      </div>

      {mixed && <MixedRecipients outside={outside} />}

      <Composer
        ref={composer}
        key={bodyKey}
        {...(imageUrl === undefined ? {} : { imageUrl })}
        variant="document"
        formatting={formatting}
        placeholder={t("mail-body-placeholder")}
        sendKey="modEnter"
        canSend={ready}
        {...(mail.body === null ? {} : { initialContent: mail.body as JSONContent })}
        onChange={(doc) => change({ body: hasWords(doc) ? sendable(doc) : null })}
        onSend={(doc) => send(doc)}
        {...(onPasteFiles === undefined ? {} : { onPasteFiles: (pasted: readonly File[]) => attachFrom(onPasteFiles(pasted)) })}
      />

      <WhenDialog
        title={t("mail-send-later")}
        confirm={t("chat-schedule-confirm")}
        isOpen={choosing}
        onOpenChange={setChoosing}
        initial={sendAt ?? presets[0]?.at ?? now()}
        now={now()}
        onChoose={schedule}
      />
    </div>
  );
}
