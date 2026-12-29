/**
 * Chat's story data, in the spirit of `focus-chat.png`: invented people and messages, at a
 * fixed time, so that screenshots never change. Times are made in local time, so they read the
 * same in any time zone. Stories only.
 */

import type { Decorator } from "@storybook/react-vite";
import { fn } from "storybook/test";

import { storyUrl } from "../attachments/fixtures.ts";
import { ChatEnvironmentProvider, personColor, type ChatEnvironment } from "./environment.tsx";
import type { ChatConversation, ChatList, ChatMessage, MessageAbilities, MessageHandlers } from "./types.ts";

export const SAM = "0196a1e0-0000-7000-8000-000000000001";
export const JONAS = "0196a1e0-0000-7000-8000-000000000002";
export const MAYA = "0196a1e0-0000-7000-8000-000000000003";
export const PRIYA = "0196a1e0-0000-7000-8000-000000000004";
export const LENA = "0196a1e0-0000-7000-8000-000000000005";

export const people = [
  { id: SAM, name: "Sam Ortiz" },
  { id: JONAS, name: "Jonas Weber" },
  { id: MAYA, name: "Maya Chen" },
  { id: PRIYA, name: "Priya Nair" },
  { id: LENA, name: "Lena Marsh" },
];

/** Wednesday 18 November 2026, 14:06. */
export const NOW = new Date(2026, 10, 18, 14, 6);

/** Today at `hour`:`minute`, `days` from today. */
export function at(hour: number, minute: number, days = 0): string {
  return new Date(2026, 10, 18 + days, hour, minute).toISOString();
}

export const environment: ChatEnvironment = {
  me: SAM,
  person: (id) => ({ name: people.find((p) => p.id === id)?.name ?? "Someone", color: personColor(id) }),
  imageUrl: storyUrl,
  files: { url: storyUrl, open: fn(), save: fn(), retry: fn() },
  openLink: fn(),
  now: () => NOW,
};

export const withChat: Decorator = (Story) => (
  <ChatEnvironmentProvider value={environment}>
    <Story />
  </ChatEnvironmentProvider>
);

export function text(...paragraphs: readonly (string | readonly object[])[]): Record<string, unknown> {
  return {
    type: "doc",
    content: paragraphs.map((p) => ({ type: "paragraph", content: typeof p === "string" ? [{ type: "text", text: p }] : p })),
  };
}

export function mention(id: string, label: string): object {
  return { type: "mention", attrs: { kind: "user", id, label } };
}

let next = 0;
export function message(fields: Partial<ChatMessage> & Pick<ChatMessage, "author" | "createdAt">): ChatMessage {
  next += 1;
  return {
    id: `0196a1e0-1000-7000-8000-${String(next).padStart(12, "0")}`,
    version: 1,
    edited: false,
    body: text("Hello"),
    attachments: [],
    alsoInChannel: false,
    notice: null,
    noticeSubject: null,
    noticeText: null,
    replies: 0,
    lastReplyAt: null,
    repliers: [],
    threadMentions: 0,
    reactions: [],
    pinned: false,
    pending: false,
    refused: null,
    reminder: null,
    saved: false,
    ...fields,
  };
}

export const everything: MessageAbilities = { react: true, reply: true, edit: true, delete: true, pin: true };
export const readOnly: MessageAbilities = { react: false, reply: false, edit: false, delete: false, pin: false };

export function handlers(): MessageHandlers {
  return {
    onReact: fn(),
    onOpenThread: fn(),
    onEdit: fn(),
    onDelete: fn(),
    onPin: fn(),
    onSave: fn(),
    onRemind: fn(),
    onCopyLink: fn(),
    onMarkUnread: fn(),
    onDiscard: fn(),
  };
}

export const conversation = [
  message({ author: LENA, createdAt: at(17, 40, -1), body: text("Infra cost report is in Docs, numbers look fine for Q4.") }),
  message({
    author: JONAS,
    createdAt: at(9, 2),
    body: text([{ type: "text", text: "Pushed the fix for the cursor gap. " }, mention(SAM, "Sam"), { type: "text", text: " ready for your review. Should also close the stall after wake." }]),
    replies: 4,
    lastReplyAt: at(9, 31),
    repliers: [SAM, MAYA, PRIYA],
    reactions: [
      { emoji: "👀", people: [SAM, MAYA], mine: true },
      { emoji: "🎉", people: [PRIYA], mine: false },
    ],
  }),
  message({ author: JONAS, createdAt: at(9, 4), body: text("Checks are passing.") }),
  message({ author: MAYA, createdAt: at(9, 10), body: text("Plan updated: freeze moves to Monday if this lands."), pinned: true }),
  message({ author: PRIYA, createdAt: at(9, 40), body: text("Design review moved to 14:00. Agenda is in the plan."), saved: true, reminder: at(16, 0) }),
];

function channel(id: string, name: string, fields: Partial<ChatConversation> = {}): ChatConversation {
  return {
    id,
    kind: "open",
    name,
    topic: null,
    space: null,
    spaceName: null,
    participants: [],
    joined: true,
    starred: false,
    archived: false,
    unread: 0,
    mentions: 0,
    readThrough: null,
    lastMessageAt: null,
    pending: false,
    ...fields,
  };
}

export const platformDev = channel("c1", "platform-dev", {
  starred: true,
  unread: 2,
  mentions: 1,
  spaceName: "Platform",
  topic: "Sync, storage and the release train. Freeze: Monday.",
});

export const list: ChatList = {
  starred: [platformDev, channel("c2", "release-0-3", { starred: true, unread: 5 })],
  spaces: [
    {
      id: "s1",
      name: "Platform",
      channels: [channel("c3", "sync-engine", { unread: 1 }), channel("c4", "infra"), channel("c5", "support", { unread: 3, kind: "private" })],
    },
    { id: "s2", name: "Website", channels: [channel("c6", "launch-copy"), channel("c7", "design-review")] },
    { id: "s3", name: "Company", channels: [channel("c8", "announcements", { kind: "announcement" }), channel("c9", "random")] },
  ],
  direct: [
    channel("d1", "", { kind: "direct", participants: [JONAS], unread: 1, mentions: 1 }),
    channel("d2", "", { kind: "direct", participants: [MAYA] }),
    channel("d3", "", { kind: "direct", participants: [PRIYA] }),
    channel("d4", "", { kind: "direct", participants: [LENA, MAYA, JONAS] }),
  ],
  others: [channel("o1", "hiring", { joined: false, spaceName: "Company" })],
};
