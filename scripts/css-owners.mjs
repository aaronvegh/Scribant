#!/usr/bin/env node
// Checks that each class a stylesheet styles from is owned by that one stylesheet. The app
// bundles every stylesheet into one page, so two components using one class name style each
// other: the Search column once styled `.cl-search` as its grid, and so every search field in
// Chat and Mail, which carry the class `cl-search`, became one. A story loads only its own
// stylesheets, so the stories cannot see it; this check can.
//
// A class "starts" a selector when it is the selector's first part, as `.cl-search` does in
// `.cl-search .cl-input`. Another stylesheet may still use it later in a selector, to place
// that component inside its own, as `.cl-compose-row > .cl-field` does.
//
//   node scripts/css-owners.mjs              check
//   node scripts/css-owners.mjs --self-test  check the check

import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname;
const DIRS = ["packages/ui/src", "apps/client/src"];

/** Classes meant to be styled from several stylesheets, and why. */
const SHARED = new Map([
  ["cl-floating", "the base every floating surface builds on: overlay, popover and tooltip"],
  ["cl-rich-text", "the app turns text selection off, as a Mac app does, and back on for what people write"],
]);

function stylesheets(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === "node_modules" ? [] : stylesheets(path);
    return entry.name.endsWith(".css") ? [path] : [];
  });
}

/** The classes that start a selector in `css`. */
export function startingClasses(css) {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const found = new Set();
  for (const block of text.matchAll(/([^{}]*)\{/g)) {
    for (const selector of block[1].split(",")) {
      const match = /^\s*\.([A-Za-z0-9_-]+)/.exec(selector);
      if (match?.[1] !== undefined) found.add(match[1]);
    }
  }
  return found;
}

/** The classes started in more than one of `sheets`, a map of name to CSS, with where. */
export function clashes(sheets) {
  const owners = new Map();
  for (const [name, css] of sheets) {
    for (const c of startingClasses(css)) owners.set(c, [...(owners.get(c) ?? []), name]);
  }
  return [...owners].filter(([c, where]) => where.length > 1 && !SHARED.has(c));
}

if (process.argv.includes("--self-test")) {
  const found = clashes(
    new Map([
      ["search.css", "/* the column */ .cl-search { display: grid; } .cl-search-hit { }"],
      ["search-field.css", ".cl-search[data-empty] .cl-search-clear, .cl-search .cl-input { }"],
      ["compose.css", ".cl-compose-row > .cl-search { flex: 1; } @media (x) { .cl-compose-row { } }"],
      ["floating.css", ".cl-floating { }"],
      ["popover.css", ".cl-floating[data-placement] { }"],
    ]),
  );
  const expected = [["cl-search", ["search.css", "search-field.css"]], ["cl-compose-row", ["compose.css"]]].filter(([, w]) => w.length > 1);
  if (JSON.stringify(found) !== JSON.stringify(expected)) {
    console.error("self-test failed:", JSON.stringify(found));
    process.exit(1);
  }
  console.log("css-owners self-test passed");
  process.exit(0);
}

const sheets = new Map(DIRS.flatMap((dir) => stylesheets(join(ROOT, dir))).map((path) => [relative(ROOT, path), readFileSync(path, "utf8")]));
const found = clashes(sheets);
for (const [c, where] of found) console.error(`.${c} is styled from ${where.join(" and ")}: give each component its own class`);
if (found.length > 0) process.exit(1);
console.log(`${DIRS.join(", ")}: each class is styled from one stylesheet`);
