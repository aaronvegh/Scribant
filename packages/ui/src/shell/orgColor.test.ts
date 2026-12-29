import assert from "node:assert/strict";
import { test } from "node:test";

import { GLYPH_COLORS } from "@scribant/tokens";

import { orgColor } from "./orgColor.ts";

test("an org's colour follows its key's fingerprint", () => {
  const fingerprint = "3fa85f6457174562b3fc2c963f66afa6a1b2c3d4e5f60718293a4b5c6d7e8f90";
  assert.equal(orgColor(fingerprint), orgColor(fingerprint));
  assert.equal(orgColor("00000000"), GLYPH_COLORS[0]);
  assert.equal(orgColor("00000003"), GLYPH_COLORS[3]);
  assert.equal(orgColor("0000000a"), GLYPH_COLORS[10 % GLYPH_COLORS.length]);
});

test("every colour is reachable, and a malformed fingerprint still has one", () => {
  const seen = new Set(Array.from({ length: GLYPH_COLORS.length }, (_, i) => orgColor(i.toString(16).padStart(8, "0"))));
  assert.equal(seen.size, GLYPH_COLORS.length);
  assert.equal(orgColor(""), GLYPH_COLORS[0]);
  assert.equal(orgColor("zz"), GLYPH_COLORS[0]);
});
