/**
 * A badge: a short status or count beside something (spec 9.2). "Outside" on mail from outside the
 * team, a bug's "High" or "Fixed", an unread count.
 *
 *     <Badge tone="outside">Outside</Badge>
 *     <Badge tone="accent">4</Badge>
 *
 * A badge is text, read where it stands: inside a row, it is part of the row's name. It does not
 * announce changes; a count that changes while someone works is announced by what owns it.
 */

import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import "./badge.css";

/**
 * What a badge says, by its colour. Each pairs a fill with its own text, checked by the token
 * build.
 *
 * - `neutral`: a plain status or a count: "Open", "Low", "3".
 * - `info`: work in hand: "In progress".
 * - `accent`: a count that asks for attention, filled with the accent: unread mail.
 * - `outside`: from outside the team, always amber (spec 9.7).
 * - `success`: done: "Fixed".
 * - `danger`: urgent or failed: "High", "Failed".
 */
export type BadgeTone = "neutral" | "info" | "accent" | "outside" | "success" | "danger";

export interface BadgeProps {
  readonly tone?: BadgeTone;
  /** A small icon before the text. It is decorative: the text says what the badge means. */
  readonly icon?: LucideIcon;
  readonly children: ReactNode;
}

export function Badge({ tone = "neutral", icon: Icon, children }: BadgeProps): ReactNode {
  return (
    <span className="cl-badge" data-tone={tone}>
      {Icon !== undefined && <Icon className="cl-badge-icon" aria-hidden="true" focusable="false" />}
      {children}
    </span>
  );
}
