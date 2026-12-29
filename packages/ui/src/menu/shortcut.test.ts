import assert from "node:assert/strict";
import { test } from "node:test";

import { formatShortcut, ShortcutError } from "./shortcut.ts";

test("draws modifiers in macOS order, whatever order they are written in", () => {
  assert.equal(formatShortcut("Meta+D"), "⌘D");
  assert.equal(formatShortcut("Meta+Shift+D"), "⇧⌘D");
  assert.equal(formatShortcut("Shift+Meta+d"), "⇧⌘D");
  assert.equal(formatShortcut("Control+Alt+Shift+Meta+K"), "⌃⌥⇧⌘K");
});

test("draws named keys as their symbols", () => {
  assert.equal(formatShortcut("Meta+Backspace"), "⌘⌫");
  assert.equal(formatShortcut("Meta+Enter"), "⌘↩");
  assert.equal(formatShortcut("Alt+ArrowUp"), "⌥↑");
  assert.equal(formatShortcut("Escape"), "⎋");
  assert.equal(formatShortcut("F5"), "F5");
});

test("refuses what is not one key with modifiers", () => {
  for (const bad of ["", "Meta+", "Cmd+D", "Meta+Meta+D"]) {
    assert.throws(() => formatShortcut(bad), ShortcutError, bad);
  }
});
