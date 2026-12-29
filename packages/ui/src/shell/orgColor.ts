import { GLYPH_COLORS, type GlyphColor } from "@scribant/tokens";

/**
 * An org's colour (spec 9.4, decision 0044): picked from the glyph colours by the fingerprint of
 * the org's signing key, so it is the same on every device of every member, with nothing to set.
 * Two orgs can share a colour; their names and badges still tell them apart.
 */
export function orgColor(fingerprint: string): GlyphColor {
  const lead = Number.parseInt(fingerprint.slice(0, 8), 16);
  const index = Number.isNaN(lead) ? 0 : lead % GLYPH_COLORS.length;
  return GLYPH_COLORS[index] ?? "slate";
}
