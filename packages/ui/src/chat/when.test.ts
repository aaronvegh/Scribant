import assert from "node:assert/strict";
import { test } from "node:test";

import { dayKey, dayName, daysFrom, reminderPresets, sendLaterPresets, withinAYear } from "./when.ts";

// Wednesday 18 November 2026, 14:06, local time.
const wednesday = new Date(2026, 10, 18, 14, 6);

test("send later offers tomorrow and Monday at nine", () => {
  const [tomorrow, monday] = sendLaterPresets(wednesday);
  assert.deepEqual(tomorrow, { id: "tomorrow", at: new Date(2026, 10, 19, 9) });
  assert.deepEqual(monday, { id: "monday", at: new Date(2026, 10, 23, 9) });
});

test("on a Sunday, Monday is tomorrow, and offered once", () => {
  const sunday = new Date(2026, 10, 22, 20, 0);
  assert.deepEqual(sendLaterPresets(sunday), [{ id: "tomorrow", at: new Date(2026, 10, 23, 9) }]);
});

test("on a Monday, Monday means next week", () => {
  const monday = new Date(2026, 10, 23, 8, 0);
  assert.equal(sendLaterPresets(monday)[1]?.at.getTime(), new Date(2026, 10, 30, 9).getTime());
});

test("reminders count from now, and roll over the month", () => {
  const late = new Date(2026, 10, 30, 23, 50);
  const presets = reminderPresets(late);
  assert.deepEqual(
    presets.map((p) => p.id),
    ["in20", "in60", "tomorrow", "nextWeek"],
  );
  assert.equal(presets[0]?.at.getTime(), new Date(2026, 11, 1, 0, 10).getTime());
  assert.equal(presets[2]?.at.getTime(), new Date(2026, 11, 1, 9).getTime());
});

test("days are named from today", () => {
  assert.equal(dayName(wednesday, new Date(2026, 10, 18, 0, 1)), "today");
  assert.equal(dayName(wednesday, new Date(2026, 10, 19, 23, 59)), "tomorrow");
  assert.equal(dayName(wednesday, new Date(2026, 10, 17, 9)), "yesterday");
  assert.equal(dayName(wednesday, new Date(2026, 10, 25)), "other");
  assert.equal(daysFrom(wednesday, new Date(2027, 0, 1)), 44);
  assert.equal(dayKey(new Date(2026, 0, 5, 23)), "2026-1-5");
});

test("a time is allowed up to a year ahead, never in the past", () => {
  assert.ok(withinAYear(wednesday, new Date(2027, 10, 18)));
  assert.ok(!withinAYear(wednesday, new Date(2027, 11, 25)));
  assert.ok(!withinAYear(wednesday, new Date(2026, 10, 18, 14, 0)));
});
