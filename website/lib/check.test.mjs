import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";

import { check, ids, references, versioned } from "./check.mjs";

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

test("a page loads each file by what is in it, so that a new page never gets an old file", () => {
  const page = '<link href="../assets/site.css"><img src="../pictures/a.png" srcset="../pictures/a.png"><link href="../assets/fonts/b.woff2"><a href="../docs/">d</a><script src="../assets/lost.js"></script>';
  const before = site({ "assets/site.css": "one", "pictures/a.png": "a", "assets/fonts/b.woff2": "b", "docs/index.html": "" });
  const after = site({ "assets/site.css": "two", "pictures/a.png": "a" });
  const [css, src, srcset, ...rest] = references(versioned(page, before));
  assert.match(css, /^\.\.\/assets\/site\.css\?v=[0-9a-f]{10}$/);
  assert.equal(src, srcset);
  assert.deepEqual(rest, ["../assets/fonts/b.woff2", "../docs/", "../assets/lost.js"]);
  const next = references(versioned(page, after));
  assert.notEqual(next[0], css);
  assert.equal(next[1], src);
  // The check reads an address without its mark, and still names a file that is missing.
  writeFileSync(join(before, "docs/index.html"), versioned(page, before));
  assert.deepEqual(check(before), ['docs/index.html: "../assets/lost.js" leads nowhere']);
});
