import assert from "node:assert/strict";
import { test } from "node:test";

import { docsLocation, type DocsLocation } from "./location.ts";

void test("a location Docs wrote is read back as it was, and anything else is none", () => {
  const open: DocsLocation = { place: { kind: "folder", id: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162" }, chosen: null, viewing: false, open: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405163", info: true, suggesting: true, browsing: false, trail: ["mine", "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162"] };
  assert.deepEqual(docsLocation(JSON.stringify(open)), open);
  const recent: DocsLocation = { place: { kind: "recent" }, chosen: "f", viewing: true, open: null, info: false, suggesting: false, browsing: true, trail: [] };
  assert.deepEqual(docsLocation(JSON.stringify(recent)), recent);
  for (const text of ["", "0", "{}", JSON.stringify({ ...open, place: { kind: "folder" } }), JSON.stringify({ ...open, viewing: null }), JSON.stringify({ ...open, open: 5 }), JSON.stringify({ ...open, info: undefined }), JSON.stringify({ ...open, suggesting: "yes" }), JSON.stringify({ ...open, trail: undefined }), JSON.stringify({ ...open, trail: [5] })]) {
    assert.equal(docsLocation(text), null, text);
  }
});
