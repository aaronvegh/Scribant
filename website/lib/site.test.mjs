import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { APP_SLUGS, firstCommand, pngSize, readApps, readDocs, readHome, readPages, readPicture, readReleases, words } from "./site.mjs";

/** A PNG's first bytes, which are all the size is read from. */
function png(width, height) {
  const bytes = Buffer.alloc(24);
  bytes.writeUInt32BE(0x89504e47, 0);
  bytes.writeUInt32BE(0x0d0a1a0a, 4);
  bytes.writeUInt32BE(13, 8);
  bytes.write("IHDR", 12, "latin1");
  bytes.writeUInt32BE(width, 16);
  bytes.writeUInt32BE(height, 20);
  return bytes;
}

function root(files) {
  const dir = mkdtempSync(join(tmpdir(), "website-site-"));
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(join(dir, path, ".."), { recursive: true });
    writeFileSync(join(dir, path), content);
  }
  return dir;
}

const site = { name: "Arrow", domain: "arrow.example", source: "https://example.org/arrow", image: "example/server", mac: "https://example.org/Arrow.dmg", testflight: "https://example.org/tf", version: "1.2.0" };

test("a picture is named for its device, and drawn at half its size", () => {
  const dir = root({
    "pictures/mac-chat.png": png(2400, 1500),
    "pictures/mac-chat-night.png": png(2400, 1500),
    "pictures/iphone-chat.png": png(1206, 2622),
    "pictures/iphone-chat-night.png": png(1200, 2622),
    "pictures/ipad-chat.png": png(1600, 1200),
    "pictures/terminal-ready.png": png(1000, 600),
    "pictures/notes.txt": "x",
  });
  assert.deepEqual(pngSize(join(dir, "pictures/mac-chat.png")), { width: 2400, height: 1500 });
  assert.deepEqual(readPicture(dir, "mac-chat.png"), { device: "mac", width: 1200, height: 750, night: "mac-chat-night.png" });
  assert.deepEqual(readPicture(dir, "terminal-ready.png"), { device: "terminal", width: 500, height: 300 });
  assert.throws(() => readPicture(dir, "iphone-chat.png"), /are not of one size/);
  assert.throws(() => readPicture(dir, "ipad-chat.png"), /pictures\/ipad-chat-night\.png does not exist/);
  assert.throws(() => readPicture(dir, "chat.png"), /named mac-, ipad-, iphone- or terminal-/);
  assert.throws(() => readPicture(dir, "mac-gone.png"), /pictures\/mac-gone\.png does not exist/);
  assert.throws(() => pngSize(join(dir, "pictures/notes.txt")), /is not a PNG/);
});

test("the documentation is the pages the list names, in its order, with the site's words in them", () => {
  const dir = root({
    "content/docs/nav.json": JSON.stringify([{ slug: "start", title: "Getting started", pages: ["installing", "apps"] }]),
    "content/docs/start/installing.md": "---\ntitle: Installing {{name}}\nlead: From {{image}}.\n---\n\nRun {{image}}:{{version}}.\n",
    "content/docs/start/apps.md": "---\ntitle: The apps\n---\n\nGet [the app]({{mac}}).\n",
  });
  const sections = readDocs(dir, site);
  assert.equal(sections.length, 1);
  assert.deepEqual(sections[0].pages.map((p) => [p.path, p.title, p.lead]), [
    ["docs/start/installing/", "Installing Arrow", "From example/server."],
    ["docs/start/apps/", "The apps", ""],
  ]);
  assert.equal(sections[0].pages[0].body, "\nRun example/server:1.2.0.\n");
  assert.deepEqual(Object.keys(words(site)).sort(), ["domain", "image", "mac", "name", "source", "testflight", "version"]);
});

test("the home page shows the first command of the page that installs", () => {
  assert.equal(firstCommand({ where: "x.md", body: "Run it.\n\n```sh\nmkdir a && cd a\ndocker run b\n```\n\n```sh\nother\n```\n" }), "mkdir a && cd a\ndocker run b");
  assert.throws(() => firstCommand({ where: "x.md", body: "No command.\n" }), /x\.md has no command/);
});

test("a page that stands alone is at its own name, with the site's words in it", () => {
  const dir = root({
    "content/pages/privacy.md": "---\ntitle: Privacy\nlead: What {{name}} sends.\n---\n\nNothing leaves {{domain}}.\n",
    "content/pages/about.md": "---\ntitle: About\n---\n\nWords.\n",
    "content/pages/notes.txt": "not a page",
  });
  assert.deepEqual(readPages(dir, site).map((p) => [p.path, p.title, p.lead, p.body]), [
    ["about/", "About", "", "\nWords.\n"],
    ["privacy/", "Privacy", "What Arrow sends.", "\nNothing leaves arrow.example.\n"],
  ]);
  assert.throws(() => readPages(root({ "content/pages/x.md": "No title.\n" }), site), /content\/pages\/x\.md: its front matter has no title/);
  assert.throws(() => readPages(root({ "content/pages/x.md": "---\ntitle: X\n---\n{{nothing}}\n" }), site), /\{\{nothing\}\} is not one of the site's words/);
});

test("the home page's words are read from one file, and a part missing or too many is a mistake", () => {
  const item = (n) => `### Item ${n}\n\nText ${n}.\n\n`;
  const text = (four) => `# It's {{name}}\n\nOne\nlead.\n\nSmall.\n\n## Apps\n\n${item(1)}${item(2)}${item(3)}${four}${item(11)}${item(12)}## Why\n${item(5)}${item(6)}${item(7)}## Next\n${item(13)}${item(14)}${item(15)}## Start\n${item(8)}${item(9)}${item(10)}`;
  const read = (home) => readHome(root({ "content/home.md": home }), site);
  const home = read(text(item(4)));
  assert.deepEqual([home.title, home.lead, home.small], ["It’s Arrow", "One lead.", "Small."]);
  assert.deepEqual(home.apps.items[3], { title: "Item 4", text: "Text 4." });
  assert.deepEqual([home.reasons.title, home.coming.title, home.steps.items.length], ["Why", "Next", 3]);
  assert.throws(() => read(text("")), /6, 3, 3 and 3 items \(###\), not 5, 3, 3, 3/);
  assert.throws(() => read(text("### Item 4\n\n")), /"Item 4" has no text under it/);
  assert.throws(() => read(text(`${item(4)}Another.\n\n`)), /"Another\." has no place on the page/);
});

test("a page the list does not name, a name with no page, and a page with no title are mistakes", () => {
  const nav = JSON.stringify([{ slug: "start", title: "Getting started", pages: ["installing"] }]);
  assert.throws(() => readDocs(root({ "content/docs/nav.json": nav }), site), /nav\.json names content\/docs\/start\/installing\.md, which does not exist/);
  assert.throws(
    () => readDocs(root({ "content/docs/nav.json": nav, "content/docs/start/installing.md": "---\ntitle: A\n---\n", "content/docs/start/extra.md": "---\ntitle: B\n---\n" }), site),
    /content\/docs\/start\/extra\.md is not named in nav\.json/,
  );
  assert.throws(() => readDocs(root({ "content/docs/nav.json": nav, "content/docs/start/installing.md": "No title.\n" }), site), /its front matter has no title/);
});

test("the releases are read from their notes, the newest first", () => {
  const dir = root({
    "0.4.0.md": "# Arrow 0.4.0\n\nThe first release.\n\n- It installs.\n",
    "0.10.0.md": "---\napps: 0.9.0\n---\n# Arrow 0.10.0\n\nFaster search.\n\n- Search is faster.\n\n## Upgrading\n\nRun `./upgrade`.\n",
    "README.md": "# Releases\n",
  });
  const releases = readReleases(dir);
  assert.deepEqual(releases.map((r) => [r.version, r.title, r.summary, r.apps, r.path]), [
    ["0.10.0", "Arrow 0.10.0", "Faster search.", "0.9.0", "releases/0.10.0/"],
    ["0.4.0", "Arrow 0.4.0", "The first release.", null, "releases/0.4.0/"],
  ]);
  // The page has the notes without their title, which the page sets itself.
  assert.equal(releases[0].body, "\nFaster search.\n\n- Search is faster.\n\n## Upgrading\n\nRun `./upgrade`.\n");
});

test("an app's page is a headline, what it does best and everything else", () => {
  const page = (title) => `---\ntitle: ${title}\nheadline: It's {{name}}'s\nlead: A lead.\n---\n\n## One\n\nWords.\n\n- A point\n- Another\n\n## Two\n\nMore words.\n\n## Also in ${title}\n\n### Small\n\nA line.\n`;
  const pages = Object.fromEntries(APP_SLUGS.map((slug) => [`content/apps/${slug}.md`, page(slug)]));
  const apps = readApps(root(pages), site);
  assert.deepEqual(apps.map((app) => app.path), APP_SLUGS.map((slug) => `apps/${slug}/`));
  assert.equal(apps[0].headline, "It’s Arrow’s");
  assert.deepEqual(apps[0].features, [
    { title: "One", text: "Words.", points: ["A point", "Another"] },
    { title: "Two", text: "More words.", points: [] },
  ]);
  assert.deepEqual(apps[0].also, { title: "Also in chat", items: [{ title: "Small", text: "A line." }] });

  const changed = (from, to) => () => readApps(root({ ...pages, "content/apps/mail.md": page("mail").replace(from, to) }), site);
  assert.throws(changed("headline:", "headlines:"), /mail\.md: its front matter has no headline/);
  assert.throws(changed("More words.\n", ""), /"Two" has no text under it/);
  assert.throws(changed("A line.", "A line.\n\nAnother line."), /"Another line\." has no place on the page/);
  assert.throws(changed("## Also in mail\n\n### Small\n\nA line.\n", ""), /then a part that begins "Also"/);
  assert.throws(() => readApps(root({ ...pages, "content/apps/calls.md": page("calls") }), site), /calls\.md is not one of the apps/);
});
