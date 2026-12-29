import assert from "node:assert/strict";
import { test } from "node:test";

import { searchEmoji, tooNew } from "./emoji.ts";

test("emoji newer than every supported system draws are left out", () => {
  const skip = tooNew({ "15.1": ["1F642-200D-2194-FE0F"], "16": ["1FAE9"], "17": ["1F6D8"], "18": ["1FA8A", "1FA8E"] });
  assert.deepEqual([...skip].toSorted(), ["1F6D8", "1FA8A", "1FA8E"]);
});

test("search matches every word, in a name or at the start of a tag", () => {
  const groups = [
    {
      group: 1,
      emoji: [
        { emoji: "👍", label: "thumbs up", tags: ["+1", "hand", "like"] },
        { emoji: "👎", label: "thumbs down", tags: ["-1", "hand"] },
        { emoji: "👋", label: "waving hand", tags: ["hello", "wave"] },
      ],
    },
  ];
  assert.deepEqual(searchEmoji(groups, "Thumbs UP").map((e) => e.emoji), ["👍"]);
  assert.deepEqual(searchEmoji(groups, "hand").map((e) => e.emoji), ["👍", "👎", "👋"]);
  assert.deepEqual(searchEmoji(groups, "lik").map((e) => e.emoji), ["👍"]);
  assert.deepEqual(searchEmoji(groups, "  "), []);
});
