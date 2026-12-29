/**
 * How the bar's tabs fit a narrow window (spec 9.6; decision 0020): nothing is ever cut off
 * part-way, and which tabs show names follows a rule the eye can see. When the tabs at full width
 * do not fit, they give way in this order:
 *
 * 1. every tab whose app is not on screen shows only its glyph, all at once, so a name means
 *    "on screen";
 * 2. then every app on screen other than the focused one, all at once;
 * 3. then tabs move into the » menu from the right: apps not on screen first, then apps on
 *    screen. The focused app's tab always stays in the bar.
 */

export interface TabSize {
  readonly id: string;
  /** Width with its name, in CSS pixels. */
  readonly full: number;
  /** Width as a glyph alone. */
  readonly glyph: number;
  readonly open: boolean;
  /** On screen, joined to the workspace. */
  readonly joined: boolean;
  readonly focused: boolean;
}

export type TabFit = "full" | "glyph" | "overflow";

/**
 * The form of each tab, for a row `available` pixels wide with `gap` between tabs. `overflow` is
 * the width of the » button, needed once any tab moves into the menu.
 */
export function fitTabs(tabs: readonly TabSize[], available: number, gap: number, overflow: number): Map<string, TabFit> {
  const fit = new Map<string, TabFit>(tabs.map((tab) => [tab.id, "full"]));
  const width = (): number => {
    let total = 0;
    let shown = 0;
    let hidden = false;
    for (const tab of tabs) {
      const form = fit.get(tab.id);
      if (form === "overflow") {
        hidden = true;
        continue;
      }
      total += form === "glyph" ? tab.glyph : tab.full;
      shown += 1;
    }
    if (hidden) {
      total += overflow;
      shown += 1;
    }
    return total + gap * Math.max(0, shown - 1);
  };

  const fromRight = [...tabs].reverse();
  const offScreen = fromRight.filter((tab) => !tab.joined);
  const onScreen = fromRight.filter((tab) => tab.joined && !tab.focused);

  // A whole group becomes glyphs at once; tabs move into the menu one at a time.
  for (const group of [offScreen, onScreen]) {
    if (width() <= available) {
      return fit;
    }
    for (const tab of group) {
      fit.set(tab.id, "glyph");
    }
  }
  for (const tab of [...offScreen, ...onScreen]) {
    if (width() <= available) {
      return fit;
    }
    fit.set(tab.id, "overflow");
  }
  return fit;
}
