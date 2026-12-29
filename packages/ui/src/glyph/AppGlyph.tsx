/**
 * An app's glyph: its icon on its colour, the same in every theme so that the app stays
 * recognisable when the theme changes (spec 9.7). Decorative: whatever shows it also names the app.
 */

import { cssVar, glyphToken, type GlyphColor } from "@scribant/tokens";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import "./glyph.css";

export interface AppGlyphProps {
  readonly icon: LucideIcon;
  readonly color: GlyphColor;
  /** `small` in the app bar, `medium` in column headers, `large` in lists of apps. */
  readonly size?: "small" | "medium" | "large";
}

export function AppGlyph({ icon: Icon, color, size = "medium" }: AppGlyphProps): ReactNode {
  return (
    <span className="cl-glyph" data-size={size} style={{ background: cssVar[glyphToken(color)] }} aria-hidden="true">
      <Icon className="cl-glyph-icon" focusable="false" />
    </span>
  );
}
