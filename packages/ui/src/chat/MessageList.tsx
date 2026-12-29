/**
 * A conversation's messages, oldest at the top (spec 8.2): by day, under a heading for each,
 * with a line where the unread ones begin. A run of messages from one person within five
 * minutes shows their name once. It opens at the newest, stays there while the person is at the
 * end, whatever arrives or changes size, and reads older ones back as they scroll up to them.
 * The person's own message, just posted, is always brought into view. A message opened from
 * elsewhere is scrolled to and marked.
 */

import { Fragment, useEffect, useLayoutEffect, useRef, type ReactNode } from "react";

import { useStrings } from "../l10n/Strings.tsx";
import { Spinner } from "../progress/Progress.tsx";
import { useAtEnd } from "./atEnd.ts";
import { useChat } from "./environment.tsx";
import { useFound, type Found } from "./found.ts";
import type { ChatMessage } from "./types.ts";
import { dayKey } from "./when.ts";
import { useWords } from "./words.ts";

import "./message-list.css";

/** How long after a person's message their next one is shown under the same name. */
const RUN = 5 * 60_000;

export interface MessageListProps {
  /** Its name for assistive technology: "Messages in #platform-dev". */
  readonly label: string;
  readonly messages: readonly ChatMessage[];
  /** Whether the oldest message is held: then `start` shows above it. */
  readonly atStart: boolean;
  /** What the top of the conversation says: "This is the start of #platform-dev". */
  readonly start: ReactNode;
  /** Reads older messages back; while it runs, `loadingOlder`. */
  readonly onLoadOlder?: () => void;
  readonly loadingOlder?: boolean;
  /** The message the user has read through: the unread line follows it. */
  readonly readThrough?: string | null;
  /** A message to land on, such as a search result opened here: scrolled to and marked. */
  readonly found?: Found | null;
  readonly renderMessage: (message: ChatMessage, grouped: boolean) => ReactNode;
}

/** Whether `message` follows `before` closely enough to show under the same name. */
export function groupedWith(before: ChatMessage | undefined, message: ChatMessage): boolean {
  if (before === undefined || before.notice !== null || message.notice !== null || before.author !== message.author) {
    return false;
  }
  const gap = new Date(message.createdAt).getTime() - new Date(before.createdAt).getTime();
  return gap >= 0 && gap < RUN && dayKey(new Date(before.createdAt)) === dayKey(new Date(message.createdAt));
}

export function MessageList({ label, messages, atStart, start, onLoadOlder, loadingOlder = false, readThrough, found, renderMessage }: MessageListProps): ReactNode {
  const t = useStrings();
  const { me, now } = useChat();
  const words = useWords(now());
  const scroller = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const top = useRef<HTMLDivElement>(null);
  const last = messages.at(-1);
  const lastId = last?.id;
  const firstId = messages[0]?.id;
  const end = useAtEnd(scroller, content, { opensAtEnd: true, own: last !== undefined && last.author === me && last.notice === null ? last.id : undefined });
  // Keeps the view where it was when older messages arrive above it.
  const before = useRef<{ first: string | undefined; height: number }>({ first: firstId, height: 0 });

  useLayoutEffect(() => {
    const element = scroller.current;
    if (element === null) return;
    const kept = before.current;
    if (end.isAtEnd()) {
      end.toEnd();
    } else if (kept.first !== undefined && firstId !== kept.first) {
      element.scrollTop += element.scrollHeight - kept.height;
    }
    before.current = { first: firstId, height: element.scrollHeight };
  }, [firstId, lastId, messages.length, end]);

  useEffect(() => {
    const element = top.current;
    if (element === null || onLoadOlder === undefined || atStart) return;
    const seen = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting) && !loadingOlder) onLoadOlder();
    });
    seen.observe(element);
    return () => seen.disconnect();
  }, [onLoadOlder, atStart, loadingOlder]);

  useFound(scroller, found, messages);

  // The unread line goes before the first message after the read mark that someone else wrote.
  const readAt = readThrough === undefined || readThrough === null ? -1 : messages.findIndex((m) => m.id === readThrough);
  const firstUnread = readAt < 0 ? -1 : messages.findIndex((m, i) => i > readAt && m.author !== me && m.notice === null);

  return (
    <div ref={scroller} className="cl-message-list" onScroll={end.onScroll}>
      {/* One element holds everything scrolled, so its height is watched to stay at the end. */}
      <div ref={content}>
      {atStart ? (
        <div className="cl-message-list-start">{start}</div>
      ) : (
        <div ref={top} className="cl-message-list-older">
          {loadingOlder && <Spinner aria-label={t("chat-loading-older")} />}
        </div>
      )}
      {/* A feed holds only articles (WAI-ARIA), so the day and unread lines are plain text in it. */}
      <div role="feed" aria-label={label} aria-busy={loadingOlder}>
        {messages.map((message, i) => {
          const previous = messages[i - 1];
          const at = new Date(message.createdAt);
          const newDay = previous === undefined || dayKey(new Date(previous.createdAt)) !== dayKey(at);
          return (
            <Fragment key={message.id}>
              {newDay && (
                <div className="cl-message-list-day">
                  <span>{words.day(at)}</span>
                </div>
              )}
              {i === firstUnread && (
                <div className="cl-message-list-unread">
                  <span>{t("chat-new-messages")}</span>
                </div>
              )}
              {renderMessage(message, !newDay && i !== firstUnread && groupedWith(previous, message))}
            </Fragment>
          );
        })}
      </div>
      </div>
    </div>
  );
}
