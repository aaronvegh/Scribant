import assert from "node:assert/strict";
import { test } from "node:test";

import type { AppLevel, AppLevels } from "@scribant/ui";

import { fileOver, settled, viewingLocation, type Shown } from "./viewingLevels.ts";

const AT = JSON.stringify({ selected: "c1", opened: true, thread: null });
const ELSEWHERE = JSON.stringify({ selected: "c2", opened: true, thread: null });

/** Chat's levels, with what going back and `go` were asked. */
function chat(location = AT): { levels: AppLevels; backs: [number, boolean][]; gone: string[] } {
  const backs: [number, boolean][] = [];
  const gone: string[] = [];
  return {
    levels: {
      levels: [
        { id: "places", title: "Chat", content: null },
        { id: "list.c1", title: "Design", content: null, task: true },
      ],
      back: (depth, keeps) => backs.push([depth, keeps]),
      location,
      go: (to) => gone.push(to),
    },
    backs,
    gone,
  };
}

const level = (file: string): AppLevel => ({ id: `file.${file}`, title: "plan.pdf", content: null, task: true });
const shown = (over: Partial<Shown> = {}): Shown => ({ app: "chat", file: "f1", at: AT, arrived: true, ...over });

test("a file is a level pushed over where it was opened, and in the location (decision 0151)", () => {
  const { levels } = chat();
  const over = fileOver(levels, "chat", shown(), () => {}, level);
  assert.deepEqual(
    over.levels.map((l) => l.id),
    ["places", "list.c1", "file.f1"],
  );
  assert.deepEqual(viewingLocation(over.location ?? ""), { viewing: "f1", at: AT });
});

test("a file is shown only over its own app, where it was opened", () => {
  const { levels } = chat(ELSEWHERE);
  assert.equal(fileOver(levels, "chat", shown(), () => {}, level).levels.length, 2);
  assert.equal(fileOver(chat().levels, "mail", shown(), () => {}, level).levels.length, 2);
  assert.equal(fileOver(chat().levels, "chat", null, () => {}, level).location, AT);
});

test("going back from the file closes it and leaves the app where it was", () => {
  const { levels, backs } = chat();
  const set: (Shown | null)[] = [];
  const over = fileOver(levels, "chat", shown(), (s) => set.push(s), level);
  over.back(2, false);
  assert.deepEqual(set, [null]);
  assert.deepEqual(backs, []);
  over.back(1, false);
  assert.deepEqual(backs, [[1, false]]);
});

test("going back in the list's column keeps the file beside it", () => {
  const { levels, backs } = chat();
  const set: (Shown | null)[] = [];
  fileOver(levels, "chat", shown(), (s) => set.push(s), level).back(1, true);
  assert.deepEqual(set, []);
  assert.deepEqual(backs, [[1, true]]);
});

test("the other page's location shows the file once the app is there", () => {
  const { levels, gone } = chat(ELSEWHERE);
  const set: (Shown | null)[] = [];
  fileOver(levels, "chat", null, (s) => set.push(s), level).go?.(JSON.stringify({ viewing: "f1", at: AT }));
  assert.deepEqual(gone, [AT]);
  assert.deepEqual(set, [{ app: "chat", file: "f1", at: AT, arrived: false }]);
  // Not there yet, it waits; there, it is shown; gone elsewhere since, it closes.
  const waiting = shown({ arrived: false });
  assert.equal(settled(waiting, ELSEWHERE), waiting);
  assert.deepEqual(settled(waiting, AT), shown());
  assert.equal(settled(shown(), ELSEWHERE), null);
  const there = shown();
  assert.equal(settled(there, AT), there);
});

test("a location of the app's own closes the file", () => {
  const { levels, gone } = chat();
  const set: (Shown | null)[] = [];
  fileOver(levels, "chat", shown(), (s) => set.push(s), level).go?.(ELSEWHERE);
  assert.deepEqual(set, [null]);
  assert.deepEqual(gone, [ELSEWHERE]);
});

test("only a location written with a file is read as one", () => {
  assert.equal(viewingLocation(AT), null);
  assert.equal(viewingLocation("not json"), null);
  assert.equal(viewingLocation(JSON.stringify({ viewing: "f1", at: AT, more: 1 })), null);
  assert.equal(viewingLocation(JSON.stringify(["f1", AT])), null);
  assert.equal(viewingLocation(JSON.stringify({ viewing: 1, at: AT })), null);
});
