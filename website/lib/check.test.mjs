import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";

import { check, ids, references } from "./check.mjs";

function site(files) {
  const dist = mkdtempSync(join(tmpdir(), "website-check-"));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(dist, path)), { recursive: true });
    writeFileSync(join(dist, path), text);
  }
  return dist;
}

test("a page's ids, and what it links to and loads, are read", () => {
  const html = '<h2 id="how">How</h2><a href="../x/#how">x</a><img src="a.png"><a href="?a=1&amp;b=2">q</a>';
  assert.deepEqual([...ids(html)], ["how"]);
  assert.deepEqual(references(html), ["../x/#how", "a.png", "?a=1&b=2"]);
});

test("a whole site has no mistakes", () => {
  const dist = site({
    "index.html": '<a href="docs/a/">a</a><a href="https://example.org/nowhere">out</a><link href="assets/site.css">',
    "assets/site.css": "",
    "docs/a/index.html": '<h2 id="how">How</h2><a href="#how">here</a><a href="../../">home</a><a href="../b/#part">b</a><img src="../../pictures/mac-a.png">',
    "docs/b/index.html": '<h2 id="part">Part</h2><script src="../../pagefind/pagefind.js"></script>',
    "pictures/mac-a.png": "",
    "404.html": '<a href="/docs/a/">a</a><link href="/assets/site.css">',
  });
  assert.deepEqual(check(dist), []);
});

test("each link that leads nowhere is said, with the page it is on", () => {
  const dist = site({
    "index.html": '<a href="docs/gone/">gone</a><a href="docs/a/#nothing">part</a><a href="/docs/a/">rooted</a><a href="../outside.html">out</a>',
    "docs/a/index.html": '<h2 id="how">How</h2><a href="#missing">here</a><img src="../../pictures/mac-gone.png">',
    "404.html": '<a href="docs/a/">a</a>',
  });
  assert.deepEqual(check(dist).sort(), [
    '404.html: "docs/a/" is written from the page, and must be from the root',
    'docs/a/index.html: "#missing" names a part the page does not have',
    'docs/a/index.html: "../../pictures/mac-gone.png" leads nowhere',
    'index.html: "../outside.html" leads out of the site',
    'index.html: "/docs/a/" is written from the root, and must be from the page',
    'index.html: "docs/a/#nothing" names a part the page does not have',
    'index.html: "docs/gone/" leads nowhere',
  ].sort());
});
