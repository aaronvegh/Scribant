/**
 * One message in a conversation or thread (spec 8.1, 8.2), as in `focus-chat.png`: the
 * author's avatar, name and time, the body, its link previews, reactions, and its thread's
 * replies. A run of messages from one person within a few minutes shows the name once.
 * Pinned, saved and reminded messages say so; a message on its way is dimmed; one Chat
 * refused says why and may be discarded. Its files sit under the words (decision 0076); one
 * held because a file stopped uploading says so, to try again or discard it. A system notice
 * is one quiet line.
 *
 * The toolbar of actions shows on hover or focus; right-click and a long press open its menu.
 * Under iOS's shell a long press opens the system's own menu instead (decision 0133).
 */

import { Bell, Bookmark, Pin, SmilePlus } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { mergeProps, useFocusRing, useHover, useLongPress } from "react-aria";
import { Button as AriaButton } from "react-aria-components";

import { AttachmentList } from "../attachments/Attachments.tsx";
import { Avatar } from "../avatar/Avatar.tsx";
import { Button } from "../button/Button.tsx";
import { Sheet } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useHasPressMenu, usePressMenu } from "../menu/PressMenu.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { useChat } from "./environment.tsx";
import { EmojiPicker } from "./EmojiPicker.tsx";
import { MessageActions, QUICK_REACTIONS } from "./MessageActions.tsx";
import { RichText } from "./RichText.tsx";
import type { ChatMessage, MessageAbilities, MessageHandlers } from "./types.ts";
import { useWords } from "./words.ts";

import "./message.css";

export interface MessageRowProps {
  readonly message: ChatMessage;
  /** Follows a message by the same person a moment before: the name is not shown again. */
  readonly grouped?: boolean;
  /** Shown in a thread, where its own replies are not summed up. */
  readonly inThread?: boolean;
  readonly can: MessageAbilities;
  readonly on: MessageHandlers;
  /** In place of the body while the user edits it: a composer. */
  readonly editor?: ReactNode;
  /** Its link previews, under the body. */
  readonly previews?: ReactNode;
  /** Why Chat refused it, in words. */
  readonly refusal?: string;
  /** For a message held because a file it names stopped uploading: the file, and trying again. */
  readonly stopped?: { readonly name: string; readonly onRetry: () => void };
  /** The ids of the user's groups, so a mention of one stands out. */
  readonly myGroups?: readonly string[];
  readonly recentEmoji?: readonly string[];
}

export function MessageRow({ message, grouped = false, inThread = false, can, on, editor, previews, refusal, stopped, myGroups, recentEmoji }: MessageRowProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useWords(now());
  const [menuOpen, setMenuOpen] = useState(false);
  // The actions toolbar is drawn only once the row is reached: pointed at, focused, or its menu
  // opened. Drawn in every row, hidden, it was most of the time a conversation took to show
  // (decision 0089). Once drawn it stays, so a dialog it opened is never taken away.
  const [reached, setReached] = useState(false);
  const reach = (): void => {
    if (!reached) setReached(true);
  };
  // Marked when focused from the keyboard only, not when clicked or given focus back.
  const { isFocusVisible, focusProps } = useFocusRing();
  // A pointer's hover, never a finger's: a tap leaves no hover behind, and an iPad's trackpad
  // marks a message as a Mac's mouse does.
  const { isHovered, hoverProps } = useHover({});
  const moreRef = useRef<HTMLButtonElement>(null);
  const { longPressProps } = useLongPress({
    accessibilityDescription: t("chat-long-press"),
    onLongPress: () => setMenuOpen(true),
  });
  // Under iOS's shell a long press is the system's, with its own menu (decision 0133): the quick
  // reactions across its top, then the same items as the ••• menu. Any other emoji is chosen in a
  // sheet, as there is no toolbar to open the picker from.
  const [picking, setPicking] = useState(false);
  const mine = (emoji: string): boolean => message.reactions.some((r) => r.emoji === emoji && r.mine);
  const press = usePressMenu({
    enabled: message.notice === null && message.refused === null && message.version !== 0,
    onArm: reach,
    strip: can.react
      ? [
          ...QUICK_REACTIONS.map((emoji) => ({
            title: t(mine(emoji) ? "chat-unreact-with" : "chat-react-with", { emoji }),
            emoji,
            chosen: mine(emoji),
            onAction: () => on.onReact(emoji, !mine(emoji)),
          })),
          { title: t("chat-add-reaction"), icon: SmilePlus, onAction: () => setPicking(true) },
        ]
      : [],
  });
  const system = useHasPressMenu();
  const author = person(message.author);
  const at = new Date(message.createdAt);
  const name = (id: string | null) => (id === null ? "" : person(id).name);

  if (message.notice !== null) {
    return (
      <div className="cl-message-notice" data-message={message.id}>
        <span className="cl-message-notice-text">
          {t("chat-notice", {
            notice: message.notice,
            who: author.name,
            subject: name(message.noticeSubject),
            text: message.noticeText ?? "",
          })}
        </span>
        <time className="cl-message-time" dateTime={message.createdAt}>
          {words.stamp(at)}
        </time>
      </div>
    );
  }

  const actionable = message.refused === null && message.version !== 0;
  return (
    <article
      className="cl-message"
      data-message={message.id}
      data-grouped={grouped || undefined}
      data-pending={(message.pending && message.refused === null) || undefined}
      data-refused={message.refused !== null || undefined}
      data-menu-open={menuOpen || undefined}
      data-focus-visible={isFocusVisible || undefined}
      data-hovered={isHovered || undefined}
      aria-label={t("chat-message-label", { who: author.name, time: words.stamp(at) })}
      // Focusable, as an article in a feed is (WAI-ARIA), so the keyboard reaches its actions.
      tabIndex={0}
      onPointerOver={reach}
      onContextMenu={(event) => {
        if (actionable) {
          event.preventDefault();
          setMenuOpen(true);
        }
      }}
      {...mergeProps(focusProps, hoverProps, { onFocus: reach }, actionable ? (system ? press.pressProps : longPressProps) : {})}
    >
      <div className="cl-message-gutter">
        {grouped ? (
          <time className="cl-message-time cl-message-gutter-time" dateTime={message.createdAt}>
            {words.clock(at)}
          </time>
        ) : (
          <Avatar name={author.name} color={author.color} decorative />
        )}
      </div>
      <div className="cl-message-main">
        {!grouped && (
          <header className="cl-message-header">
            <span className="cl-message-author">{author.name}</span>
            <time className="cl-message-time" dateTime={message.createdAt}>
              {words.stamp(at)}
            </time>
            <Marks message={message} when={words.when} />
          </header>
        )}
        {grouped && <Marks message={message} when={words.when} />}
        {editor ?? (
          <div className="cl-message-body">
            {message.body !== null && <RichText doc={message.body} {...(myGroups === undefined ? {} : { myGroups })} />}
            {message.edited && <span className="cl-message-edited">{t("chat-edited")}</span>}
          </div>
        )}
        <AttachmentList variant="message" attachments={message.attachments} />
        {previews}
        {message.reactions.length > 0 && <Reactions message={message} can={can} on={on} list={words.list} />}
        {!inThread && message.replies > 0 && (
          <div className="cl-message-thread">
            <span className="cl-message-repliers" aria-hidden="true">
              {message.repliers.slice(0, 4).map((id) => {
                const p = person(id);
                return <Avatar key={id} name={p.name} color={p.color} size="small" decorative />;
              })}
            </span>
            <AriaButton className="cl-message-replies" {...(on.onOpenThread === undefined ? { isDisabled: true } : { onPress: on.onOpenThread })}>
              <span className="cl-message-replies-count">{t("chat-replies", { count: message.replies })}</span>
              {message.threadMentions > 0 && (
                <>
                  {" "}
                  <span className="cl-message-thread-mentions">{t("chat-thread-mentions", { count: message.threadMentions })}</span>
                </>
              )}
            </AriaButton>
            {message.lastReplyAt !== null && (
              <span className="cl-message-last-reply">{t("chat-last-reply", { time: words.stamp(new Date(message.lastReplyAt)) })}</span>
            )}
          </div>
        )}
        {stopped !== undefined && message.refused === null && (
          <div className="cl-message-refused" role="status">
            <span>{t("chat-file-stopped", { name: stopped.name })}</span>
            <Button variant="quiet" onPress={stopped.onRetry}>
              {t("attachment-try-again")}
            </Button>
            <Button variant="quiet" onPress={on.onDiscard}>
              {t("chat-discard")}
            </Button>
          </div>
        )}
        {message.refused !== null && (
          <div className="cl-message-refused" role="status">
            <span>{t("chat-not-sent", { reason: refusal ?? "" })}</span>
            <Button variant="quiet" onPress={on.onDiscard}>
              {t("chat-discard")}
            </Button>
          </div>
        )}
      </div>
      {actionable && (reached || menuOpen) && (
        <MessageActions
          message={message}
          can={can}
          on={on}
          menuOpen={menuOpen}
          onMenuOpenChange={setMenuOpen}
          moreRef={moreRef}
          press={press}
          {...(recentEmoji === undefined ? {} : { recentEmoji })}
        />
      )}
      {system && can.react && (
        <Sheet title={t("chat-add-reaction")} isOpen={picking} onOpenChange={setPicking}>
          {(close) => (
            <EmojiPicker
              {...(recentEmoji === undefined ? {} : { recent: recentEmoji })}
              onPick={(emoji) => {
                close();
                on.onReact(emoji, !mine(emoji));
              }}
            />
          )}
        </Sheet>
      )}
    </article>
  );
}

/** Pinned, saved, and when the user is to be reminded. */
function Marks({ message, when }: { readonly message: ChatMessage; readonly when: (at: Date) => string }): ReactNode {
  const t = useStrings();
  if (!message.pinned && !message.saved && message.reminder === null) {
    return null;
  }
  return (
    <span className="cl-message-marks">
      {message.pinned && (
        <span className="cl-message-mark">
          <Pin className="cl-message-mark-icon" aria-hidden="true" focusable="false" />
          {t("chat-pinned")}
        </span>
      )}
      {message.saved && (
        <span className="cl-message-mark">
          <Bookmark className="cl-message-mark-icon" aria-hidden="true" focusable="false" />
          {t("chat-saved")}
        </span>
      )}
      {message.reminder !== null && (
        <span className="cl-message-mark">
          <Bell className="cl-message-mark-icon" aria-hidden="true" focusable="false" />
          {t("chat-reminder-at", { when: when(new Date(message.reminder)) })}
        </span>
      )}
    </span>
  );
}

function Reactions({
  message,
  can,
  on,
  list,
}: {
  readonly message: ChatMessage;
  readonly can: MessageAbilities;
  readonly on: MessageHandlers;
  readonly list: (names: readonly string[]) => string;
}): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  return (
    <div className="cl-message-reactions">
      {message.reactions.map((r) => {
        const who = list(r.people.map((id) => person(id).name));
        return (
          <Tooltip key={r.emoji} content={t("chat-reacted", { who, emoji: r.emoji })}>
            <AriaButton
              className="cl-reaction"
              aria-pressed={r.mine}
              aria-label={t("chat-reaction-label", { emoji: r.emoji, count: r.people.length })}
              isDisabled={!can.react}
              onPress={() => on.onReact(r.emoji, !r.mine)}
            >
              <span className="cl-reaction-emoji">{r.emoji}</span>
              <span className="cl-reaction-count">{r.people.length}</span>
            </AriaButton>
          </Tooltip>
        );
      })}
    </div>
  );
}
