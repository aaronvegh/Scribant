import assert from "node:assert/strict";
import { test } from "node:test";

import { initials } from "./initials.ts";

test("initials are the first letters of the first and last words", () => {
  assert.equal(initials("Sam Ortiz"), "SO");
  assert.equal(initials("Maya van der Berg"), "MB");
  assert.equal(initials("priya"), "P");
  assert.equal(initials("  Jonas   Weber "), "JW");
  assert.equal(initials(""), "");
});
