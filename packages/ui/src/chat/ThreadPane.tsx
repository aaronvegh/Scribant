/**
 * A thread (spec 8.1, `focus-chat.png`): the message replied to, how many replies, the
 * replies, and a composer for another. A pane beside the conversation in a wide column; in a
 * narrow one it takes the column's place, with a way back. It opens at the message replied to;
 * read to its end, it stays there as replies come, and the person's own reply is always
 * brought into view.
 */

import { ArrowLeft, X } from "lucide-react";
import { useRef, type ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useAtEnd } from "./atEnd.ts";
import { useStacked } from "../shell/Column.tsx";
import { useChatNarrow } from "./ChatLayout.tsx";
import { useFound, type Found } from "./found.ts";

import "./thread-pane.css";

export interface ThreadPaneProps {
  /** The message replied to, as a `MessageRow`; none if it is gone. */
  readonly root: ReactNode;
  readonly replyCount: number;
  /** The replies, as `MessageRow`s. */
  readonly replies: ReactNode;
  /** The composer for a reply, or what stands in its place. */
  readonly composer: ReactNode;
  /** Narrow, with a way back rather than Close. By default, as the Chat layout around it is. */
  readonly narrow?: boolean;
  /** A message to land on, such as a reply opened from a search: scrolled to and marked. */
  readonly found?: Found | null;
  /** The newest reply's id, when the user wrote it: a reply just posted is scrolled to. */
  readonly ownNewest?: string;
  readonly onClose: () => void;
}

export function ThreadPane({ root, replyCount, replies, composer, narrow: narrowProp, found, ownNewest, onClose }: ThreadPaneProps): ReactNode {
  const t = useStrings();
  const body = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const end = useAtEnd(body, content, { opensAtEnd: false, own: ownNewest });
  useFound(body, found, replies);
  const inNarrowLayout = useChatNarrow();
  const narrow = narrowProp ?? inNarrowLayout;
  // In iOS's stack the system's bar names the thread and goes back (decision 0127).
  const stacked = useStacked();
  return (
    <section className="cl-thread" aria-label={t("chat-thread")} data-narrow={narrow || undefined}>
      <header className="cl-thread-header" hidden={stacked}>
        {narrow && <Button variant="quiet" icon={ArrowLeft} aria-label={t("chat-thread-back")} onPress={onClose} />}
        <h3 className="cl-thread-title">{t("chat-thread")}</h3>
        {!narrow && <Button variant="quiet" icon={X} aria-label={t("chat-thread-close")} onPress={onClose} />}
      </header>
      <div ref={body} className="cl-thread-body" onScroll={end.onScroll}>
        <div ref={content}>
          {root ?? <p className="cl-thread-gone">{t("chat-thread-gone")}</p>}
          {replyCount > 0 && <div className="cl-thread-count">{t("chat-replies", { count: replyCount })}</div>}
          {replies}
        </div>
      </div>
      <div className="cl-thread-composer">{composer}</div>
    </section>
  );
}
