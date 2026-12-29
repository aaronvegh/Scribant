import assert from "node:assert/strict";
import { test } from "node:test";

import { chatLocation, type ChatLocation } from "./location.ts";

void test("a location Chat wrote is read back as it was, and anything else is none", () => {
  const thread: ChatLocation = { selected: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162", opened: true, thread: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405163" };
  assert.deepEqual(chatLocation(JSON.stringify(thread)), thread);
  assert.deepEqual(chatLocation(JSON.stringify({ selected: null, opened: false, thread: null })), { selected: null, opened: false, thread: null });
  for (const text of ["", "1", "{}", JSON.stringify({ ...thread, opened: "yes" }), JSON.stringify({ ...thread, selected: 7 }), JSON.stringify({ ...thread, thread: "x".repeat(129) })]) {
    assert.equal(chatLocation(text), null, text);
  }
});
