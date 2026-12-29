/**
 * The top of a conversation (`focus-chat.png`): its name and space, its topic, how many
 * people are in it, and buttons to star it and open its details. In a narrow column the
 * column's title already names it, so only the topic and buttons show.
 */

import { ChevronLeft, Info, Star, Users } from "lucide-react";
import type { ReactNode } from "react";
import { Button as AriaButton, ToggleButton } from "react-aria-components";

import { Button } from "../button/Button.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useStacked } from "../shell/Column.tsx";
import { useChatNarrow } from "./ChatLayout.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { useChat } from "./environment.tsx";
import { conversationTitle } from "./names.ts";
import type { ChatConversation } from "./types.ts";

import "./conversation-header.css";

export interface ConversationHeaderProps {
  readonly conversation: ChatConversation;
  /** How many people are in it, if known. */
  readonly people?: number;
  /** Narrow, leaving the title to the column. By default, as the Chat layout around it is. */
  readonly narrow?: boolean;
  /** On the iPhone, where this is the screen's bar: goes back to the conversations. The bar then
   * has the name, and leaves the topic to the details. */
  readonly onBack?: () => void;
  readonly onStar: (on: boolean) => void;
  readonly onDetails: () => void;
}

export function ConversationHeader({ conversation: c, people, narrow: narrowProp, onBack, onStar, onDetails }: ConversationHeaderProps): ReactNode {
  const t = useStrings();
  const inNarrowLayout = useChatNarrow();
  const narrow = narrowProp ?? inNarrowLayout;
  const { person } = useChat();
  // In iOS's stack the system's bar goes back (decision 0127).
  const stacked = useStacked();
  const back = stacked ? undefined : onBack;
  // There its title, who is in it, its star and its details are the system's bar (decision 0130).
  if (stacked) return null;
  return (
    <header className="cl-conversation-header" data-narrow={narrow || undefined} data-bar={back !== undefined || undefined}>
      {back !== undefined && <Button variant="quiet" icon={ChevronLeft} aria-label={t("stack-back")} onPress={back} />}
      <div className="cl-conversation-heading">
        {(!narrow || back !== undefined) && (
          <div className="cl-conversation-title-row">
            <h3 className="cl-conversation-title">{conversationTitle(c, person, t)}</h3>
            {c.spaceName !== null && <span className="cl-conversation-space">{c.spaceName}</span>}
            {c.archived && <span className="cl-conversation-archived">{t("chat-archived")}</span>}
          </div>
        )}
        {c.topic !== null && back === undefined && <p className="cl-conversation-topic">{c.topic}</p>}
      </div>
      <div className="cl-conversation-buttons">
        {people !== undefined && (
          <Tooltip content={t("chat-people", { count: people })}>
            <AriaButton className="cl-conversation-button" aria-label={t("chat-people", { count: people })} onPress={onDetails}>
              <Users className="cl-conversation-icon" aria-hidden="true" focusable="false" />
              <span>{people}</span>
            </AriaButton>
          </Tooltip>
        )}
        <Tooltip content={t(c.starred ? "chat-unstar" : "chat-star")}>
          <ToggleButton className="cl-conversation-button" aria-label={t("chat-starred")} isSelected={c.starred} onChange={onStar}>
            <Star className="cl-conversation-icon" aria-hidden="true" focusable="false" />
          </ToggleButton>
        </Tooltip>
        <Tooltip content={t("chat-details")}>
          <AriaButton className="cl-conversation-button" aria-label={t("chat-details")} onPress={onDetails}>
            <Info className="cl-conversation-icon" aria-hidden="true" focusable="false" />
          </AriaButton>
        </Tooltip>
      </div>
    </header>
  );
}
