/**
 * The two pages of two columns, speaking to each other (decision 0128).
 *
 * In two columns the main page draws the list and the detail column's page draws what is
 * chosen. Both are the app's own page, at one origin, and they speak over a `BroadcastChannel`:
 * the main page says where the app in front is, and the detail page follows; what the person
 * does in the detail column, the main page follows in turn. Each app writes where it is as a
 * location, which its `go` takes it to again (`AppLevels`).
 *
 * The detail page also hands the main page what only the main page does: opening something in
 * whichever app shows it, and starting a conversation about mail.
 */

import type { JsonValue } from "@scribant/bridge";

/** What one page tells the other. */
export type ColumnMessage =
  /** The detail page has started, or changed org: it asks where the app is. */
  | { readonly kind: "hello" }
  /** The main page: the app in front, and where it is. The detail page shows it. */
  | { readonly kind: "show"; readonly account: string; readonly app: string; readonly location: string }
  /** The detail page: the person moved within what it shows. The main page follows. */
  | { readonly kind: "follow"; readonly account: string; readonly app: string; readonly location: string }
  /** The detail page: open this in the app that shows it, or over Search's results if found there. */
  | { readonly kind: "open"; readonly account: string; readonly object: string; readonly fromSearch: boolean }
  /** The detail page: start a conversation with these people about mail. */
  | { readonly kind: "discuss"; readonly account: string; readonly people: readonly string[]; readonly body: JsonValue };

/** The channel's name. */
const CHANNEL = "coldline.columns";
/** The longest location carried: an app's place and what is chosen in it. */
const MOST = 64 * 1024;

const text = (value: unknown, most = 512): value is string => typeof value === "string" && value.length <= most;

/** A message the other page sent, or `null` if it is not one. Both pages are ours, but what
 * crosses between them is read as carefully as anything else that arrives. */
export function columnMessage(value: unknown): ColumnMessage | null {
  if (typeof value !== "object" || value === null) return null;
  const m = value as Record<string, unknown>;
  switch (m.kind) {
    case "hello":
      return { kind: "hello" };
    case "show":
    case "follow":
      return text(m.account) && text(m.app) && text(m.location, MOST) ? { kind: m.kind, account: m.account, app: m.app, location: m.location } : null;
    case "open":
      return text(m.account) && text(m.object) ? { kind: "open", account: m.account, object: m.object, fromSearch: m.fromSearch === true } : null;
    case "discuss": {
      const people = m.people;
      if (!text(m.account) || !Array.isArray(people) || people.length > 100 || !people.every((p) => text(p))) return null;
      return { kind: "discuss", account: m.account, people: people as string[], body: (m.body ?? null) as JsonValue };
    }
    default:
      return null;
  }
}

/** One page's end of the channel. */
export interface ColumnLink {
  readonly post: (message: ColumnMessage) => void;
  /** Calls `handler` with each message the other page sends. Returns what stops it. */
  readonly listen: (handler: (message: ColumnMessage) => void) => () => void;
}

let link: ColumnLink | null = null;

/** This page's end of the channel: one for the page. */
export function columnLink(): ColumnLink {
  if (link !== null) return link;
  const channel = new BroadcastChannel(CHANNEL);
  const handlers = new Set<(message: ColumnMessage) => void>();
  channel.onmessage = (event: MessageEvent<unknown>) => {
    const message = columnMessage(event.data);
    if (message !== null) handlers.forEach((handler) => handler(message));
  };
  link = {
    post: (message) => channel.postMessage(message),
    listen: (handler) => {
      handlers.add(handler);
      return () => {
        handlers.delete(handler);
      };
    },
  };
  return link;
}

