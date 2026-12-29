import assert from "node:assert/strict";
import { test } from "node:test";

import { DEFAULT_APPEARANCE, parseCached } from "./appearance.ts";

test("the cached appearance is read only when it has the core's shape", () => {
  const compact = { ...DEFAULT_APPEARANCE, density: "compact", accent: "violet" };
  assert.deepEqual(parseCached(JSON.stringify(compact)), compact);
  assert.deepEqual(parseCached(JSON.stringify({ ...compact, extra: 1 })), compact);
  for (const bad of [null, "", "{", "null", "[]", JSON.stringify({ ...compact, density: "tiny" }), JSON.stringify({ ...compact, accent: 3 }), JSON.stringify({ ...compact, mode: "dusk" }), JSON.stringify({ followSystem: true, theme: "fjord", light: "fjord", dark: "night-shift", density: "compact", accent: null })]) {
    assert.equal(parseCached(bad), null, String(bad));
  }
});
