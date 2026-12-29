import assert from "node:assert/strict";
import { test } from "node:test";

import { mailLocation, type MailLocation } from "./location.ts";

const inbox: MailLocation = {
  place: { kind: "mailbox", mailbox: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162", folder: { kind: "inbox" } },
  quarantine: false,
  browsing: false,
  selection: ["0193a7c2-5b1e-7c3a-9f00-1d2e3f405163"],
} as MailLocation;

void test("a location Mail wrote is read back as it was", () => {
  assert.deepEqual(mailLocation(JSON.stringify(inbox)), inbox);
  const nowhere: MailLocation = { place: null, quarantine: true, browsing: true, selection: [] };
  assert.deepEqual(mailLocation(JSON.stringify(nowhere)), nowhere);
});

void test("anything else is no location", () => {
  for (const text of ["", "null", "[]", "{", JSON.stringify({ ...inbox, place: { kind: "elsewhere" } }), JSON.stringify({ ...inbox, quarantine: "no" }), JSON.stringify({ ...inbox, selection: [1] }), JSON.stringify({ ...inbox, selection: Array.from({ length: 501 }, () => "x") })]) {
    assert.equal(mailLocation(text), null, text);
  }
});
