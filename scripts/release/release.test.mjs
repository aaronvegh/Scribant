// Tests of what the release workflow builds and publishes (decision 0050).
//
//   node --test scripts/release/release.test.mjs

import assert from "node:assert/strict";
import { test } from "node:test";

import { KEEP, add, render } from "./appcast.mjs";
import * as feed from "./feed.mjs";
import { release, workspaceVersion } from "./version.mjs";
import { publicKey, signs } from "./verify-signature.mjs";
import { generateKeyPairSync, sign } from "node:crypto";
import { readFileSync } from "node:fs";

test("the workspace version is read from [workspace.package] only", () => {
  const toml = '[package]\nversion = "9.9.9"\n\n[workspace.package]\nversion = "0.3.1"\nedition = "2024"\n';
  assert.equal(workspaceVersion(toml), "0.3.1");
  assert.throws(() => workspaceVersion('[workspace.package]\nversion = "0.3"\n'));
  assert.throws(() => workspaceVersion('[package]\nversion = "1.0.0"\n'));
});

test("main publishes Nightly; tags publish Stable and Beta; anything else only builds", () => {
  const base = { run: "57", workspace: "0.3.1" };
  assert.deepEqual(release({ ...base, event: "push", ref: "refs/heads/main" }), {
    channel: "nightly",
    version: "0.3.1-nightly.57",
    build: "57",
    publish: true,
  });
  assert.deepEqual(release({ ...base, event: "push", ref: "refs/tags/v0.3.1" }), {
    channel: "stable",
    version: "0.3.1",
    build: "57",
    publish: true,
  });
  assert.deepEqual(release({ ...base, event: "push", ref: "refs/tags/v0.3.1-beta.2" }), {
    channel: "beta",
    version: "0.3.1-beta.2",
    build: "57",
    publish: true,
  });
  for (const run of [
    { event: "pull_request", ref: "refs/pull/9/merge" },
    { event: "push", ref: "refs/heads/phase-1/step-12-signing" },
    { event: "workflow_dispatch", ref: "refs/heads/main" },
  ]) {
    assert.deepEqual(release({ ...base, ...run }), {
      channel: null,
      version: "0.3.1-nightly.57",
      build: "57",
      publish: false,
    });
  }
});

test("a tag that is not the workspace's version, or not a release, is refused", () => {
  const base = { run: "57", workspace: "0.3.1", event: "push" };
  assert.throws(() => release({ ...base, ref: "refs/tags/v0.3.2" }), /raise it in Cargo.toml/);
  for (const tag of ["0.3.1", "v0.3.1-rc.1", "v0.3.1-beta.0", "v0.3.1-beta", "v0.3"]) {
    assert.throws(() => release({ ...base, ref: `refs/tags/${tag}` }), /not a release/, tag);
  }
  assert.throws(() => release({ ...base, ref: "refs/heads/main", run: "0" }));
  assert.throws(() => release({ ...base, ref: "refs/heads/main", run: "" }));
});

function made(channel, build, version) {
  return {
    channel,
    version,
    build: String(build),
    date: "2026-11-15T14:30:00Z",
    minimumSystemVersion: "26.0",
    archive: { file: `Scribant-${version}.zip`, length: 9_443_088, signature: "YKlI80Yb+/gAg==" },
    dmg: `Scribant-${version}.dmg`,
  };
}

test("the newest of each channel are kept, newest first, and the rest's files removed", () => {
  let releases = [];
  let removed = [];
  for (let build = 1; build <= 5; build++) {
    ({ releases, removed } = add(releases, made("nightly", build, `0.1.0-nightly.${build}`)));
  }
  ({ releases, removed } = add(releases, made("stable", 6, "0.1.0")));
  assert.deepEqual(
    releases.map((r) => r.build),
    ["6", "5", "4", "3"],
  );
  assert.equal(releases.filter((r) => r.channel === "nightly").length, KEEP);
  ({ releases, removed } = add(releases, made("nightly", 7, "0.1.0-nightly.7")));
  assert.deepEqual(removed, ["Scribant-0.1.0-nightly.3.zip", "Scribant-0.1.0-nightly.3.dmg"]);
  assert.ok(releases.some((r) => r.channel === "stable"), "a stable release outlives nightlies");
});

test("a run made again replaces its release rather than adding another", () => {
  const first = add([], made("beta", 8, "0.2.0-beta.1")).releases;
  const again = add(first, { ...made("beta", 8, "0.2.0-beta.1"), date: "2026-11-16T09:00:00Z" });
  assert.equal(again.releases.length, 1);
  assert.equal(again.releases[0].date, "2026-11-16T09:00:00Z");
  assert.deepEqual(again.removed, []);
});

test("a release that is not well formed is refused, whether new or listed", () => {
  const bad = [
    { ...made("canary", 1, "0.1.0") },
    { ...made("stable", "01", "0.1.0") },
    { ...made("stable", 1, "0.1.0"), archive: { file: "../x.zip", length: 1, signature: "AA==" } },
    { ...made("stable", 1, "0.1.0"), archive: { file: "Scribant-0.1.0.zip", length: 1, signature: '"/><x' } },
    { ...made("stable", 1, "0.1.0"), dmg: "evil.dmg" },
    { ...made("stable", 1, "0.1.0"), date: "yesterday" },
  ];
  for (const r of bad) {
    assert.throws(() => add([], r), /not a release/);
    assert.throws(() => add([r], made("stable", 2, "0.1.1")), /not a release/);
  }
});

test("releases listed under an earlier name keep it until replaced, and new ones may not use it", () => {
  const old = (build) => {
    const r = made("nightly", build, `0.2.0-nightly.${build}`);
    const rename = (f) => f.replace(/^Scribant-/, build % 2 ? "Earlier-" : "Other-");
    return { ...r, archive: { ...r.archive, file: rename(r.archive.file) }, dmg: rename(r.dmg) };
  };
  let listed = [old(1), old(2), old(3)];
  for (const build of [4, 5, 6]) {
    const { releases, removed } = add(listed, made("nightly", build, `0.2.0-nightly.${build}`));
    assert.deepEqual(removed, [old(build - 3).archive.file, old(build - 3).dmg]);
    listed = releases;
  }
  assert.ok(listed.every((r) => r.archive.file.startsWith("Scribant-")));
  assert.throws(() => add([], old(7)), /not a release/);
  assert.throws(() => add([], old(8)), /not a release/);
});

test("the appcast names each channel but Stable's, with the build Sparkle compares", () => {
  const { releases } = add(add([], made("stable", 6, "0.1.0")).releases, made("nightly", 7, "0.1.0-nightly.7"));
  const xml = render(releases, "https://updates.example.com/scribant/");
  assert.match(xml, /^<\?xml version="1.0" encoding="utf-8"\?>/);
  const items = xml.split("<item>").slice(1);
  assert.equal(items.length, 2);
  assert.match(items[0], /<sparkle:channel>nightly<\/sparkle:channel>/);
  assert.match(items[0], /<sparkle:version>7<\/sparkle:version>/);
  assert.doesNotMatch(items[1], /sparkle:channel/);
  assert.match(
    items[1],
    /<enclosure url="https:\/\/updates.example.com\/scribant\/Scribant-0.1.0.zip" length="9443088" type="application\/octet-stream" sparkle:edSignature="YKlI80Yb\+\/gAg=="\/>/,
  );
  assert.match(items[1], /<pubDate>Sun, 15 Nov 2026 14:30:00 GMT<\/pubDate>/);
  assert.throws(() => render(releases, "http://updates.example.com/scribant/"));
  assert.throws(() => render(releases, "https://updates.example.com/scribant"));
});

/** An Updates.plist carrying `key`'s public half, as raw base64. */
function plistFor(key) {
  const raw = key.export({ format: "der", type: "spki" }).subarray(-32).toString("base64");
  return `<dict>\n\t<key>SUPublicEDKey</key>\n\t<string>${raw}</string>\n</dict>`;
}

test("an archive verifies only under the key it was signed with", () => {
  const release = generateKeyPairSync("ed25519");
  const other = generateKeyPairSync("ed25519");
  const archive = Buffer.from("Scribant.app, zipped");
  const signature = sign(null, archive, release.privateKey).toString("base64");
  assert.ok(signs(archive, signature, plistFor(release.publicKey)));
  assert.ok(!signs(archive, signature, plistFor(other.publicKey)), "another key");
  assert.ok(!signs(Buffer.from("something else"), signature, plistFor(release.publicKey)), "other bytes");
});

test("the repository's Updates.plist carries a real public key", () => {
  const plist = readFileSync(new URL("../../apps/mac/Release/Updates.plist", import.meta.url), "utf8");
  assert.doesNotThrow(() => publicKey(plist));
  assert.throws(() => publicKey("<key>SUPublicEDKey</key><string>SPARKLE_PUBLIC_KEY</string>"));
  assert.throws(() => publicKey("<key>SUPublicEDKey</key><string>AAAA</string>"));
});

// The feed of server releases (decisions 0189, 0191).

const SERVER = `ghcr.io/aaronvegh/scribant-server@sha256:${"a".repeat(64)}`;
const CONVERTER = `ghcr.io/aaronvegh/scribant-converter@sha256:${"b".repeat(64)}`;
const NOTES = readFileSync(new URL("testdata/0.4.0.md", import.meta.url), "utf8");
const published = (version, day = "2026-12-24") => ({ version, published: day, server: SERVER, converter: CONVERTER });

test("a release's notes give the feed its summary, its changes and the apps it needs", () => {
  const read = feed.readNotes(NOTES, "0.4.0");
  assert.equal(read.summary, "A server that is set up, upgraded and backed up with one command each.");
  assert.deepEqual(read.changes, [
    "`scribant install` sets a server up and enrols its first Owner.",
    "`./upgrade` backs up, checks the backup, and starts the new release.",
    "Backups are taken on a schedule, and each is checked.",
  ]);
  assert.equal(read.apps, "0.3.0");
  // Without the lines at the top, any app the protocol accepts will do.
  assert.equal(feed.readNotes("# Scribant 1.0.0\n\nThe first.\n\n- It is here.\n", "1.0.0").apps, null);
});

test("notes that would not make a release are refused, and say why", () => {
  const notes = (text) => () => feed.readNotes(text, "0.4.0");
  assert.throws(notes("# Scribant 0.5.0\n\nAnother's.\n\n- A change.\n"), /title that ends with the version/);
  assert.throws(notes("# Scribant 0.4.0\n\n- A change.\n"), /saying what the release is/);
  assert.throws(notes("# Scribant 0.4.0\n\nA summary.\n"), /list no changes/);
  assert.throws(notes("---\napps: soon\n---\n# Scribant 0.4.0\n\nA summary.\n\n- A change.\n"), /apps: 1\.2\.3/);
  assert.throws(notes("---\napps: 0.5.0\n---\n# Scribant 0.4.0\n\nA summary.\n\n- A change.\n"), /newer than the release/);
  assert.throws(notes(`# Scribant 0.4.0\n\n${"long ".repeat(120)}\n\n- A change.\n`), /at most 500 bytes/);
  assert.throws(notes("# Scribant 0.4.0\n\nA summary.\n\n- A change \u001b[31min red.\n"), /one line/);
  assert.throws(() => feed.readNotes(NOTES, "0.4"), /not a version/);
});

test("the feed lists the newest first, and a release made again replaces itself", () => {
  const first = feed.add(null, feed.fromNotes(NOTES, published("0.4.0")));
  assert.deepEqual(first.releases[0], {
    version: "0.4.0",
    published: "2026-12-24",
    summary: "A server that is set up, upgraded and backed up with one command each.",
    changes: [
      "`scribant install` sets a server up and enrols its first Owner.",
      "`./upgrade` backs up, checks the backup, and starts the new release.",
      "Backups are taken on a schedule, and each is checked.",
    ],
    notes: "https://scribant.app/releases/0.4.0",
    apps: "0.3.0",
    server: SERVER,
    converter: CONVERTER,
  });
  const later = { ...published("0.10.0", "2027-02-01"), summary: "Later.", changes: ["A change."] };
  const patch = { ...published("0.4.1", "2027-01-05"), summary: "A fix.", changes: [] };
  const three = feed.add(feed.add(first, later), patch);
  assert.deepEqual(three.releases.map((r) => r.version), ["0.10.0", "0.4.1", "0.4.0"], "by number, not by letter");
  const again = feed.add(three, { ...patch, summary: "The same fix, published again." });
  assert.deepEqual(again.releases.map((r) => r.version), ["0.10.0", "0.4.1", "0.4.0"]);
  assert.equal(again.releases[1].summary, "The same fix, published again.");
  // What is signed is the same bytes for the same feed.
  assert.equal(feed.render(again), feed.render(JSON.parse(feed.render(again))));
});

test("a release whose images had another name leaves the feed", () => {
  const entry = (version, name) => ({
    ...published(version),
    server: `example.org/${name}-server@sha256:${"a".repeat(64)}`,
    summary: "A release.",
    changes: [],
  });
  const before = feed.add(feed.add(null, entry("0.4.0", "before")), entry("0.4.1", "before"));
  const renamed = feed.add(before, entry("0.5.0", "after"));
  assert.deepEqual(renamed.releases.map((r) => r.version), ["0.5.0"]);
  assert.deepEqual(feed.add(renamed, entry("0.5.1", "after")).releases.map((r) => r.version), ["0.5.1", "0.5.0"]);
});

test("a feed a server would refuse is never written", () => {
  const good = { ...published("1.0.0"), summary: "Good.", changes: [] };
  assert.throws(() => feed.add(null, { ...good, server: "ghcr.io/aaronvegh/scribant-server:main" }), /named by its digest/);
  assert.throws(() => feed.add(null, { ...good, converter: `x@sha256:${"a".repeat(64)}; rm -rf /` }), /named by its digest/);
  assert.throws(() => feed.add(null, { ...good, published: "24 December" }), /not a day/);
  assert.throws(() => feed.add(null, { ...good, notes: "http://scribant.app/releases/1.0.0" }), /https:\/\/ address/);
  assert.throws(() => feed.add(null, { ...good, version: "1.0" }), /no version/);
  assert.throws(() => feed.add({ format: 2, releases: [] }, good), /not one of format 1/);
  // One bad release already listed stops the feed being written again around it.
  assert.throws(() => feed.add({ format: 1, releases: [{ ...good, version: "0.9.0", summary: "" }] }, good), /summary/);
  // More than a reader takes: the oldest go.
  let many = null;
  for (let patch = 0; patch <= feed.MAX_RELEASES; patch += 1) {
    many = feed.add(many, { ...good, version: `1.0.${patch}` });
  }
  assert.equal(many.releases.length, feed.MAX_RELEASES);
  assert.equal(many.releases.at(-1).version, "1.0.1");
});

test("the feed this writes is the one the server's own test reads", () => {
  const made = feed.add(
    feed.add(null, feed.fromNotes(NOTES, published("0.4.0"))),
    { ...published("0.4.1", "2027-01-05"), summary: "A fix.", changes: ["Backups to a bucket are tidied."], notes: feed.notesAddress("0.4.1") },
  );
  assert.equal(feed.render(made), readFileSync(new URL("testdata/releases.json", import.meta.url), "utf8"));
});
