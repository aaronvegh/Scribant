/**
 * Keyboard shortcuts, written once in the `aria-keyshortcuts` form ("Meta+Shift+D") and shown as
 * Apple platforms show them (⇧⌘D). Apple platforms come first (spec 9.3); other platforms will
 * show "Ctrl+Shift+D" when they arrive.
 */

/** Modifiers in the order macOS draws them. */
const MODIFIERS: ReadonlyArray<readonly [string, string]> = [
  ["Control", "⌃"],
  ["Alt", "⌥"],
  ["Shift", "⇧"],
  ["Meta", "⌘"],
];

/** Keys with a symbol of their own on Apple platforms. */
const KEYS: Readonly<Record<string, string>> = {
  Enter: "↩",
  Backspace: "⌫",
  Delete: "⌦",
  Escape: "⎋",
  Tab: "⇥",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  PageUp: "⇞",
  PageDown: "⇟",
  Home: "↖",
  End: "↘",
  Space: "Space",
};

export class ShortcutError extends Error {}

/**
 * A shortcut as Apple platforms draw it: modifiers in macOS order, then the key. Throws a
 * `ShortcutError` for a shortcut that is not one key with optional modifiers, so a typo fails in
 * the stories rather than showing something wrong.
 */
export function formatShortcut(shortcut: string): string {
  const parts = shortcut.split("+");
  const key = parts.at(-1) ?? "";
  const modifiers = parts.slice(0, -1);
  const unknown = modifiers.filter((modifier) => !MODIFIERS.some(([name]) => name === modifier));
  if (key === "" || unknown.length > 0 || new Set(modifiers).size !== modifiers.length) {
    throw new ShortcutError(`not a shortcut in the aria-keyshortcuts form: "${shortcut}"`);
  }
  const symbols = MODIFIERS.filter(([name]) => modifiers.includes(name)).map(([, symbol]) => symbol);
  return symbols.join("") + (KEYS[key] ?? key.toUpperCase());
}
