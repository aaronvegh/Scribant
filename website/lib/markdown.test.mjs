import assert from "node:assert/strict";
import { test } from "node:test";

import { curl, escape, fill, frontMatter, render, slug } from "./markdown.mjs";
import { picture } from "./templates.mjs";

const plain = {
  picture: (name) => ({ src: `../pictures/${name}`, width: 400, height: 300, device: "mac" }),
  figure: picture,
  link: (href) => (href.startsWith("/") ? `..${href}` : href),
};

test("the site's words go where a page names them, and an unknown one is a mistake", () => {
  assert.equal(fill("Installing {{name}} from {{image}}:latest", { name: "Arrow", image: "example/server" }), "Installing Arrow from example/server:latest");
  assert.throws(() => fill("{{nmae}}", { name: "Arrow" }, "a.md"), /a\.md: \{\{nmae\}\} is not one of the site's words/);
  // A word the site has not been given yet is a mistake too, not an empty place.
  assert.throws(() => fill("{{testflight}}", { testflight: null }), /testflight/);
  // What is not a word of ours is left: a template of another tool's, in a command.
  assert.equal(fill("docker inspect --format '{{index .Config.Labels}}'", {}), "docker inspect --format '{{index .Config.Labels}}'");
});

test("a heading's id is its words, lower case, joined with hyphens", () => {
  assert.equal(slug("2. Join as the first Owner"), "2-join-as-the-first-owner");
  assert.equal(slug("What Scribant is"), "what-scribant-is");
  assert.equal(slug("Without Docker’s socket"), "without-docker-s-socket");
});

test("front matter is read, and what follows it is the page", () => {
  const { data, body } = frontMatter("---\ntitle: Upgrading\nlead: One command: it asks first.\n---\n\n## How\n");
  assert.deepEqual(data, { title: "Upgrading", lead: "One command: it asks first." });
  assert.equal(body, "\n## How\n");
  assert.deepEqual(frontMatter("No front matter.\n"), { data: {}, body: "No front matter.\n" });
  assert.throws(() => frontMatter("---\ntitle\n---\n", "a.md"), /a\.md: the front matter line "title"/);
});

test("headings have ids, and the second-level ones are listed for the page", () => {
  const { html, headings } = render("## Before you start\n\ntext\n\n### A part\n\n## Before you start\n", plain);
  assert.match(html, /<h2 id="before-you-start">Before you start<\/h2>/);
  assert.match(html, /<h3 id="a-part">A part<\/h3>/);
  // The same words twice on a page: the second is numbered, so each can be linked to.
  assert.match(html, /<h2 id="before-you-start-2">/);
  assert.deepEqual(headings, [
    { id: "before-you-start", text: "Before you start" },
    { id: "before-you-start-2", text: "Before you start" },
  ]);
});

test("a quotation that begins with a kind is a note of that kind", () => {
  const { html } = render("> [!WARNING]\n> **Store the passphrase.** Nobody can recover it.\n", plain);
  assert.match(html, /<aside class="site-callout" data-tone="warning">/);
  assert.match(html, /<strong>Store the passphrase\.<\/strong> Nobody can recover it\./);
  assert.doesNotMatch(html, /\[!WARNING\]/);
  assert.match(render("> [!TIP]\n> Give two people the role.\n", plain).html, /data-tone="good"/);
  assert.match(render("> Only a quotation.\n", plain).html, /<blockquote>/);
  assert.throws(() => render("> [!DANGER]\n> No.\n", plain), /not a kind of note/);
});

test("a picture alone in its paragraph is a figure, with its size and its caption", () => {
  const { html } = render('![The installer, finished.](terminal-ready.png "The installer, finished")\n', plain);
  assert.match(html, /<figure class="site-figure" data-device="mac"><img src="\.\.\/pictures\/terminal-ready\.png" width="400" height="300" alt="The installer, finished\." loading="lazy" decoding="async"><figcaption>The installer, finished<\/figcaption><\/figure>/);
  // A picture of an app is there by day and by night, with a phone's in its place on a narrow window.
  const shot = { src: "a.png", night: "a-night.png", width: 4, height: 3, alt: "A & B" };
  const both = picture(shot, { src: "p.png", night: "p-night.png", width: 1, height: 2 });
  assert.match(both, /<picture class="only-day"><source [^>]*srcset="p\.png"[^>]*><img src="a\.png"[^>]*alt="A &amp; B"/);
  assert.match(both, /<picture class="only-night"><source [^>]*srcset="p-night\.png"[^>]*><img src="a-night\.png"/);
  assert.throws(() => render("Words and ![a picture](mac-a.png) together.\n", plain), /alone in its own paragraph/);
});

test("links are written from the page, code is left as typed, and marks are curled", () => {
  const { html } = render("See [Upgrading](/docs/running/upgrading/#how) and [the feed](https://example.org/x). The server's \"own\" key.\n\n```sh\necho \"it's <here>\"\n```\n\nRun `echo \"it's\"`.\n", plain);
  assert.match(html, /<a href="\.\.\/docs\/running\/upgrading\/#how">Upgrading<\/a>/);
  assert.match(html, /<a href="https:\/\/example\.org\/x">the feed<\/a>/);
  assert.match(html, /The server’s “own” key\./);
  assert.match(html, /<pre class="site-code" tabindex="0"><code>echo &quot;it's &lt;here&gt;&quot;<\/code><\/pre>/);
  assert.match(html, /<code>echo &quot;it&#39;s&quot;<\/code>/);
});

test("a table scrolls by itself", () => {
  const { html } = render("| Name | What it is |\n| --- | --- |\n| `config/` | The settings |\n", plain);
  assert.match(html, /<div class="site-table" tabindex="0" role="group" aria-label="Table"><table><thead><tr><th>Name<\/th><th>What it is<\/th><\/tr><\/thead>/);
  assert.match(html, /<td><code>config\/<\/code><\/td><td>The settings<\/td>/);
});

test("marks are curled as a printer sets them", () => {
  assert.equal(curl("the server's \"own\" key, and its devices' keys"), "the server’s “own” key, and its devices’ keys");
  assert.equal(curl('("Unbroken")'), "(“Unbroken”)");
  assert.equal(escape('<a href="x">&'), "&lt;a href=&quot;x&quot;&gt;&amp;");
});
