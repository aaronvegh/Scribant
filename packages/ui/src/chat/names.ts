/** What a conversation is called. */

import type { Translate } from "../l10n/Strings.tsx";
import type { Person } from "./environment.tsx";
import type { ChatConversation } from "./types.ts";

/** A direct conversation's people by name, or the channel's name: "platform-dev", "Lena, Maya". */
export function conversationName(c: ChatConversation, person: (id: string) => Person, t: Translate): string {
  if (c.kind !== "direct") {
    return c.name ?? "";
  }
  if (c.participants.length === 0) {
    return t("chat-just-you");
  }
  if (c.participants.length === 1) {
    return person(c.participants[0] ?? "").name;
  }
  // Several people: first names, as the mockup lists them.
  return c.participants.map((id) => person(id).name.split(/\s+/)[0] ?? "").join(", ");
}

/** How it is titled and addressed: "#platform-dev", or the people's names. */
export function conversationTitle(c: ChatConversation, person: (id: string) => Person, t: Translate): string {
  const name = conversationName(c, person, t);
  return c.kind === "direct" ? name : `#${name}`;
}
