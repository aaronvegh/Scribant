import assert from "node:assert/strict";
import { test } from "node:test";

import { fitTabs, type TabSize } from "./tabFit.ts";

// Home (pinned), Chat (joined), Mail (pinned), Docs (joined, focused), Projects (pinned),
// Calls (open, off screen). Each 100 wide with its name, 30 as a glyph; gap 4; » is 30.
const tab = (id: string, open: boolean, joined: boolean, focused = false): TabSize => ({ id, full: 100, glyph: 30, open, joined, focused });
const TABS = [
  tab("home", false, false),
  tab("chat", true, true),
  tab("mail", false, false),
  tab("docs", true, true, true),
  tab("projects", false, false),
  tab("calls", true, false),
];
const forms = (available: number): string =>
  [...fitTabs(TABS, available, 4, 30).values()].map((form) => form[0]).join("");

// All at full width: 6 × 100 + 5 gaps of 4 = 620. Each tab turned into a glyph saves 70.

test("everything at full width when it fits", () => {
  assert.equal(forms(620), "ffffff");
});

test("every tab not on screen becomes a glyph at once, so a name means on screen", () => {
  // Home, Mail, Projects and Calls together: 620 − 4 × 70 = 340.
  assert.equal(forms(619), "gfgfgg");
  assert.equal(forms(340), "gfgfgg");
});

test("then every app on screen but the focused one", () => {
  assert.equal(forms(339), "gggfgg"); // Chat: 270
  assert.equal(forms(270), "gggfgg");
});

test("then tabs move into the menu from the right, apps off screen first, and the focused tab stays", () => {
  // Calls into the menu: 30 × 4 + 100 + 30 + 5 gaps = 270, still too wide; Projects too: 236.
  assert.equal(forms(269), "gggfoo");
  // Every app off screen, then Chat: Docs and » = 100 + 4 + 30 = 134.
  assert.equal(forms(140), "ooofoo");
  const none = fitTabs(TABS, 0, 4, 30);
  assert.deepEqual(
    [...none.entries()].filter(([, form]) => form !== "overflow"),
    [["docs", "full"]],
  );
});
