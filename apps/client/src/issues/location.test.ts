import assert from "node:assert/strict";
import { test } from "node:test";

import { issuesLocation, type IssuesLocation } from "./location.ts";

void test("a location Issues wrote is read back as it was, and anything else is none", () => {
  const issue: IssuesLocation = { list: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162", place: "view:open", chosen: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405163", browsing: false };
  assert.deepEqual(issuesLocation(JSON.stringify(issue)), issue);
  assert.deepEqual(issuesLocation(JSON.stringify({ ...issue, chosen: null, browsing: true })), { ...issue, chosen: null, browsing: true });
  for (const text of ["", "[]", "{}", JSON.stringify({ ...issue, list: null }), JSON.stringify({ ...issue, browsing: 1 }), JSON.stringify({ ...issue, place: "x".repeat(257) })]) {
    assert.equal(issuesLocation(text), null, text);
  }
});
