// The appcast Sparkle reads (decision 0050), written from `releases.json`, the list of releases
// kept beside it on the updates host.
//
// One appcast serves every channel. Stable's items have no channel; Beta's and Nightly's name
// theirs, and the app allows the channels its person chose (Beta takes Stable's too, Nightly
// both). The newest three of each channel are kept; the files of the rest are removed.
//
// The appcast is written here unsigned; the release workflow signs it with Sparkle's
// sign_update, which puts the signature inside it, and the app refuses one without
// (SURequireSignedFeed).
//
//   node scripts/release/appcast.mjs <releases.json> <release.json> <base URL> <out dir>
//
// reads the list (missing on the first release), adds the release, and writes releases.json,
// appcast.xml and removed.txt (the files no longer listed, one per line) into <out dir>.

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** How many releases of each channel the appcast keeps. */
export const KEEP = 3;

const CHANNELS = ["stable", "beta", "nightly"];
const FILE = /^Scribant-\d+\.\d+\.\d+(?:-(?:beta|nightly)\.\d+)?\.(?:zip|dmg)$/;
// Releases published under an earlier name (decisions 0164, 0196) are listed under it until
// newer ones replace them; their files are still on the updates host.
const LISTED_FILE = /^[A-Z][a-z]+-\d+\.\d+\.\d+(?:-(?:beta|nightly)\.\d+)?\.(?:zip|dmg)$/;

/**
 * Throws unless `r` is a release as the workflow describes it. A `listed` one, already in the
 * list, may have a file with an earlier name; a new one may not.
 */
export function check(r, listed = false) {
  const file = listed ? LISTED_FILE : FILE;
  const ok =
    typeof r === "object" &&
    r !== null &&
    CHANNELS.includes(r.channel) &&
    typeof r.version === "string" &&
    /^\d+\.\d+\.\d+(?:-(?:beta|nightly)\.\d+)?$/.test(r.version) &&
    typeof r.build === "string" &&
    /^[1-9]\d*$/.test(r.build) &&
    typeof r.date === "string" &&
    !Number.isNaN(Date.parse(r.date)) &&
    typeof r.minimumSystemVersion === "string" &&
    /^\d+(?:\.\d+)*$/.test(r.minimumSystemVersion) &&
    typeof r.archive === "object" &&
    r.archive !== null &&
    file.test(r.archive.file) &&
    Number.isSafeInteger(r.archive.length) &&
    r.archive.length > 0 &&
    typeof r.archive.signature === "string" &&
    /^[A-Za-z0-9+/]+=*$/.test(r.archive.signature) &&
    typeof r.dmg === "string" &&
    file.test(r.dmg);
  if (!ok) {
    throw new Error(`not a release: ${JSON.stringify(r)}`);
  }
  return r;
}

/**
 * Adds `release` to `releases`, replacing one with the same build (a run made again), and keeps
 * the newest `KEEP` of each channel. Returns the list, newest first, and the files dropped.
 */
export function add(releases, release) {
  const all = [...releases.map((r) => check(r, true)).filter((r) => r.build !== release.build), check(release)];
  all.sort((a, b) => Number(b.build) - Number(a.build));
  const kept = [];
  const removed = [];
  for (const r of all) {
    if (kept.filter((k) => k.channel === r.channel).length < KEEP) {
      kept.push(r);
    } else {
      removed.push(r.archive.file, r.dmg);
    }
  }
  const stillUsed = new Set(kept.flatMap((r) => [r.archive.file, r.dmg]));
  return { releases: kept, removed: removed.filter((f) => !stillUsed.has(f)) };
}

function escape(text) {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** The appcast for `releases`, with each archive at `base` (ending in a slash). */
export function render(releases, base) {
  if (!/^https:\/\/[^\s"<>]+\/$/.test(base)) {
    throw new Error(`${base} is not an https URL ending in /`);
  }
  const items = releases.map((r) => {
    const lines = [
      "    <item>",
      `      <title>Scribant ${escape(r.version)}</title>`,
      `      <pubDate>${new Date(r.date).toUTCString()}</pubDate>`,
      ...(r.channel === "stable" ? [] : [`      <sparkle:channel>${r.channel}</sparkle:channel>`]),
      `      <sparkle:version>${r.build}</sparkle:version>`,
      `      <sparkle:shortVersionString>${escape(r.version)}</sparkle:shortVersionString>`,
      `      <sparkle:minimumSystemVersion>${r.minimumSystemVersion}</sparkle:minimumSystemVersion>`,
      `      <enclosure url="${escape(base + r.archive.file)}" length="${r.archive.length}" type="application/octet-stream" sparkle:edSignature="${escape(r.archive.signature)}"/>`,
      "    </item>",
    ];
    return lines.join("\n");
  });
  return [
    `<?xml version="1.0" encoding="utf-8"?>`,
    `<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">`,
    "  <channel>",
    "    <title>Scribant</title>",
    ...items,
    "  </channel>",
    "</rss>",
    "",
  ].join("\n");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [list, one, base, out] = process.argv.slice(2);
  if (out === undefined) {
    console.error("usage: appcast.mjs <releases.json> <release.json> <base URL> <out dir>");
    process.exit(2);
  }
  const releases = existsSync(list) ? JSON.parse(readFileSync(list, "utf8")) : [];
  if (!Array.isArray(releases)) {
    throw new Error(`${list} is not a list of releases`);
  }
  const made = add(releases, JSON.parse(readFileSync(one, "utf8")));
  writeFileSync(join(out, "releases.json"), JSON.stringify(made.releases, null, 2) + "\n");
  writeFileSync(join(out, "appcast.xml"), render(made.releases, base));
  writeFileSync(join(out, "removed.txt"), made.removed.map((f) => f + "\n").join(""));
  console.log(`${made.releases.length} releases listed; ${made.removed.length} files to remove`);
}
