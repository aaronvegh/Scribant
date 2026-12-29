/**
 * Chat's composer (spec 8.2, decision 0056): the shared composer, with Enter to send, whose
 * draft is kept as the person types and follows them to their other devices. Send has a menu
 * for sending later, at a preset or a chosen time. A scheduled draft stays in the composer
 * with a strip above it saying when it sends: editing it keeps the time, Send sends it now,
 * and the strip changes the time or cancels it, keeping the words.
 *
 * Files attached sit in a row above the words, with their progress (decision 0076): from the
 * Attach button, a paste, or a drop from Finder, which the app hands it. A message may be only
 * files. The draft keeps them, so they follow the person as the words do.
 */

import type { JSONContent } from "@tiptap/core";
import { ChevronDown, Clock, Paperclip, Plus } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";

import { AttachmentList } from "../attachments/Attachments.tsx";
import type { Attachment } from "../attachments/types.ts";
import { Checkbox } from "../checkbox/Checkbox.tsx";
import { Composer, type MentionCandidate } from "../composer/Composer.tsx";
import { hasWords, richTextChars, sendable } from "../composer/count.ts";
import { useIdiom } from "../idiom/useIdiom.ts";
import { useStrings } from "../l10n/Strings.tsx";
import { Menu, MenuItem, MenuSeparator, MenuTrigger } from "../menu/Menu.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { useChat } from "./environment.tsx";
import type { ChatDraft } from "./types.ts";
import { sendLaterPresets } from "./when.ts";
import { WhenDialog } from "./WhenDialog.tsx";
import { useWords } from "./words.ts";

import "./chat-composer.css";

/** How long typing pauses before the draft is kept. */
const KEEP_AFTER = 800;

export interface ChatComposerProps {
  /** "Message #platform-dev", or "Reply…". */
  readonly placeholder: string;
  /** The draft held when the composer opened. */
  readonly draft: ChatDraft | null;
  /**
   * Keeps the draft, or with none, drops it. It is kept again whenever the files attached
   * change; the app adds them.
   */
  readonly onDraft: (body: JSONContent | null) => void;
  /** Sends the words, with the files attached, which the app holds. */
  readonly onSend: (body: JSONContent, alsoInChannel: boolean) => void;
  /** Schedules the words to send at `at`. */
  readonly onSchedule: (body: JSONContent, at: Date) => void;
  /** The files attached, as the app holds them; with none, no Attach button. */
  readonly attachments?: readonly Attachment[];
  /** Shows the system's panel to choose files to attach. */
  readonly onAttach?: () => void;
  /**
   * Under touch on iOS, shows the system's photo picker, and the camera, to attach what they
   * give; with them, the "+" offers each beside the files (decision 0142).
   */
  readonly onAttachPhotos?: () => void;
  readonly onTakePhoto?: () => void;
  /** Attaches files pasted into the words. */
  readonly onPasteFiles?: (files: readonly File[]) => void;
  readonly onRemoveAttachment?: (file: string) => void;
  /** Whether files are dragged over it, or over its conversation. */
  readonly dropping?: boolean;
  readonly mentions?: (query: string) => readonly MentionCandidate[];
  readonly imageUrl?: (file: string) => string;
  /** Buttons at the start of the bottom row, such as Attach. */
  readonly actions?: ReactNode;
  /** In a thread, the channel a reply may also be sent to: "#platform-dev". */
  readonly alsoTo?: string;
  /** Called as the person types, so that others see they are; the app limits how often it says. */
  readonly onTyping?: () => void;
  readonly isDisabled?: boolean;
}

function empty(doc: JSONContent): boolean {
  return !hasWords(doc);
}

/** An empty document, for a draft or message of files alone. */
const NO_WORDS: JSONContent = { type: "doc", content: [{ type: "paragraph" }] };

export function ChatComposer({
  placeholder,
  draft,
  onDraft,
  onSend,
  onSchedule,
  mentions,
  imageUrl,
  actions,
  alsoTo,
  onTyping,
  isDisabled = false,
  attachments = [],
  onAttach,
  onAttachPhotos,
  onTakePhoto,
  onPasteFiles,
  onRemoveAttachment,
  dropping = false,
}: ChatComposerProps): ReactNode {
  const t = useStrings();
  const touch = useIdiom() === "touch";
  const { now } = useChat();
  const words = useWords(now());
  const [doc, setDoc] = useState<JSONContent | null>(draft?.body ?? null);
  const [also, setAlso] = useState(false);
  const [choosing, setChoosing] = useState<"schedule" | "change" | null>(null);
  const sendAt = draft?.sendAt === null || draft?.sendAt === undefined ? null : new Date(draft.sendAt);
  const files = attachments.length;
  const latest = useRef({ sendAt, onDraft, onSchedule, files, doc });
  latest.current = { sendAt, onDraft, onSchedule, files, doc };
  const waiting = useRef<{ timer: number; doc: JSONContent } | null>(null);

  // Keeps the words: a scheduled draft keeps its time.
  const keep = (next: JSONContent) => {
    const { sendAt: at, onDraft: draftIt, onSchedule: schedule, files: attached } = latest.current;
    if (empty(next) && attached === 0) {
      draftIt(null);
    } else if (at !== null) {
      schedule(sendable(next), at);
    } else {
      draftIt(sendable(next));
    }
  };
  const flush = () => {
    const pending = waiting.current;
    if (pending !== null) {
      window.clearTimeout(pending.timer);
      waiting.current = null;
      keep(pending.doc);
    }
  };
  // What was typed is kept when the composer goes, as when the person moves to another place.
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
    keep(latest.current.doc ?? NO_WORDS);
  }, [fileKey]);

  const presets = sendLaterPresets(now());
  const nothing = (doc === null || empty(doc)) && files === 0;
  const body = (): JSONContent => (doc === null ? NO_WORDS : sendable(doc));

  /** Sending later: at a preset, or at a time chosen. */
  const later = [
    ...presets.map((preset) => (
      <MenuItem
        key={preset.id}
        id={preset.id}
        onAction={() => {
          if (!nothing) onSchedule(body(), preset.at);
        }}
      >
        {t(preset.id === "monday" ? "chat-send-monday-at" : "chat-send-tomorrow-at", { time: words.time(preset.at) })}
      </MenuItem>
    )),
    <MenuItem key="custom" id="custom" onAction={() => setChoosing("schedule")}>
      {t("chat-send-custom")}
    </MenuItem>,
  ];

  return (
    <div className="cl-chat-composer">
      {sendAt !== null && (
        <div className="cl-schedule-strip" role="status">
          <Clock className="cl-schedule-icon" aria-hidden="true" focusable="false" />
          <span className="cl-schedule-text">{t("chat-sends-at", { when: words.when(sendAt) })}</span>
          <AriaButton className="cl-schedule-button" onPress={() => setChoosing("change")}>
            {t("chat-schedule-change")}
          </AriaButton>
          <AriaButton
            className="cl-schedule-button"
            onPress={() => {
              if (!nothing) onDraft(body());
            }}
          >
            {t("chat-schedule-cancel")}
          </AriaButton>
        </div>
      )}
      <Composer
        placeholder={placeholder}
        sendKey="enter"
        {...(draft === null ? {} : { initialContent: draft.body })}
        {...(mentions === undefined ? {} : { mentions })}
        {...(imageUrl === undefined ? {} : { imageUrl })}
        actions={
          touch ? (
            // Under touch, as iOS's Messages: one round "+" before the words, with attaching
            // and sending later, and the round arrow after them (decision 0132).
            <>
              <MenuTrigger>
                <AriaButton className="cl-format-button cl-composer-more" aria-label={t("chat-composer-more")} isDisabled={isDisabled}>
                  <Plus aria-hidden="true" focusable="false" className="cl-format-icon" />
                </AriaButton>
                <Menu aria-label={t("chat-composer-more")} disabledKeys={nothing ? [...presets.map((p) => p.id), "custom"] : []}>
                  {[
                    // As iOS's own: the photo library, the camera, then Files (decision 0142).
                    ...(onAttachPhotos === undefined
                      ? []
                      : [
                          <MenuItem key="photos" id="photos" onAction={onAttachPhotos}>
                            {t("attachment-photo-library")}
                          </MenuItem>,
                        ]),
                    ...(onTakePhoto === undefined
                      ? []
                      : [
                          <MenuItem key="camera" id="camera" onAction={onTakePhoto}>
                            {t("attachment-take-photo")}
                          </MenuItem>,
                        ]),
                    ...(onAttach === undefined
                      ? []
                      : [
                          <MenuItem key="attach" id="attach" onAction={onAttach}>
                            {onAttachPhotos === undefined ? t("attachment-attach") : t("attachment-choose-file")}
                          </MenuItem>,
                          <MenuSeparator key="attaching" />,
                        ]),
                    ...later,
                  ]}
                </Menu>
              </MenuTrigger>
              {actions}
            </>
          ) : (
            <>
              {onAttach !== undefined && (
                <Tooltip content={t("attachment-attach")}>
                  <AriaButton className="cl-format-button" aria-label={t("attachment-attach")} isDisabled={isDisabled} onPress={onAttach}>
                    <Paperclip aria-hidden="true" focusable="false" className="cl-format-icon" />
                  </AriaButton>
                </Tooltip>
              )}
              {actions}
            </>
          )
        }
        above={<AttachmentList variant="composer" attachments={attachments} {...(onRemoveAttachment === undefined ? {} : { onRemove: onRemoveAttachment })} />}
        {...(onPasteFiles === undefined ? {} : { onPasteFiles })}
        dropping={dropping}
        {...(files > 0 ? { canSend: true } : {})}
        {...(sendAt === null ? {} : { sendLabel: t("chat-send-now") })}
        isDisabled={isDisabled}
        onChange={(next) => {
          setDoc(next);
          onTyping?.();
          if (waiting.current !== null) window.clearTimeout(waiting.current.timer);
          waiting.current = { doc: next, timer: window.setTimeout(flush, KEEP_AFTER) };
        }}
        onSend={(body) => {
          if (waiting.current !== null) {
            window.clearTimeout(waiting.current.timer);
            waiting.current = null;
          }
          setDoc(null);
          onSend(body, also);
          setAlso(false);
        }}
        {...(touch
          ? {}
          : {
              sendMenu: (
                <MenuTrigger>
                  <AriaButton className="cl-button cl-send-menu" data-variant="primary" aria-label={t("chat-send-options")} isDisabled={isDisabled || nothing}>
                    <ChevronDown className="cl-button-icon" aria-hidden="true" focusable="false" />
                  </AriaButton>
                  <Menu aria-label={t("chat-send-options")}>{later}</Menu>
                </MenuTrigger>
              ),
            })}
      />
      {alsoTo !== undefined && (
        <div className="cl-chat-composer-also">
          <Checkbox isSelected={also} onChange={setAlso}>
            {t("chat-also-send-to", { channel: alsoTo })}
          </Checkbox>
        </div>
      )}
      <WhenDialog
        title={t("chat-send-later")}
        confirm={t("chat-schedule-confirm")}
        isOpen={choosing !== null}
        onOpenChange={(open) => {
          if (!open) setChoosing(null);
        }}
        initial={sendAt ?? presets[0]?.at ?? now()}
        now={now()}
        onChoose={(at) => {
          if (!nothing) onSchedule(body(), at);
        }}
      />
    </div>
  );
}
