/**
 * What Chat's components need from around them: who the user is, everyone's names and
 * colours, how an image's file is shown, what is done with attachments, what opening a link
 * does, and the time now. The app
 * gives it from the directory and the bridge; stories give fixed people and a fixed time, so
 * that their screenshots do not change.
 */

import { GLYPH_COLORS, type GlyphColor } from "@scribant/tokens";
import { createContext, useContext, type ReactNode } from "react";

import type { AttachmentActions } from "../attachments/types.ts";

export interface Person {
  readonly name: string;
  readonly color: GlyphColor;
  /** Whether they are outside the org: a customer writing in through the gateway. */
  readonly outside?: boolean;
  /** Someone outside's email address. */
  readonly address?: string;
}

export interface ChatEnvironment {
  /** The user's id. */
  readonly me: string;
  /** Someone by id: their current name, and their colour. */
  readonly person: (id: string) => Person;
  /** The address an image's file is shown from. */
  readonly imageUrl?: (file: string) => string;
  /** Opening, saving and drawing attachments' files; without it, they are shown only. */
  readonly files?: AttachmentActions;
  /** Opens a link: a `coldline:` one in the app, any other outside it. */
  readonly openLink: (href: string) => void;
  /** The time now. */
  readonly now: () => Date;
}

const Context = createContext<ChatEnvironment | null>(null);

export function ChatEnvironmentProvider({ value, children }: { readonly value: ChatEnvironment; readonly children: ReactNode }): ReactNode {
  return <Context.Provider value={value}>{children}</Context.Provider>;
}

export function useChat(): ChatEnvironment {
  const chat = useContext(Context);
  if (chat === null) {
    throw new Error("Chat's components need a ChatEnvironmentProvider");
  }
  return chat;
}

/** A person's colour, the same everywhere, from their id. */
export function personColor(id: string): GlyphColor {
  let hash = 0;
  for (const char of id.replaceAll("-", "")) {
    hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  }
  return GLYPH_COLORS[hash % GLYPH_COLORS.length] ?? "slate";
}
