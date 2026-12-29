/**
 * A person, shown by their initials on a glyph colour. A photo comes with profiles; until then
 * the initials are the avatar.
 */

import { cssVar, glyphToken, type GlyphColor } from "@scribant/tokens";
import type { ReactNode } from "react";

import "./avatar.css";
import { initials } from "./initials.ts";

export interface AvatarProps {
  /** The person's name, read by assistive technology. */
  readonly name: string;
  readonly color: GlyphColor;
  readonly size?: "small" | "medium";
  /** Hide it from assistive technology when the name is already next to it. */
  readonly decorative?: boolean;
}

/**
 * The initials are drawn by CSS from `data-initials`, not written as text: the avatar is named by
 * its label, so the initials are a picture of the person and are never read, or counted as the
 * visible text of a button or option that holds the avatar.
 */
export function Avatar({ name, color, size = "medium", decorative = false }: AvatarProps): ReactNode {
  return (
    <span
      className="cl-avatar"
      data-size={size}
      data-initials={initials(name)}
      // A host may give a colour its own text, as the native window does (`--cl-glyph-*-text`).
      style={{ background: cssVar[glyphToken(color)], color: `var(--cl-glyph-${color}-text, var(--cl-glyph-text))` }}
      {...(decorative ? { "aria-hidden": true } : { role: "img", "aria-label": name })}
    />
  );
}
