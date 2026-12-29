// The feed of server releases (decisions 0189, 0191): `releases.json`, which a server reads
// to learn what is newer than itself and `./upgrade` reads to fetch it. A release is added
// when its tag's images are published, from the release's notes in docs/releases/ and its
// two images by digest. The feed is then signed with the key that signs the images.
//
// The rules here are the reader's (crates/scribant-server/src/releases.rs): a feed that breaks
// one is refused whole by every server, so it is never written.
//
//   node scripts/release/feed.mjs add <current feed or -> <version> <day> <server image>
//                                     <converter image> <out file>
//   node scripts/release/feed.mjs check          every notes file in docs/releases/ reads

import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** The feed's format, which a reader checks before the rest. */
export const FORMAT = 1;
/** The reader's limits. */
export const MAX_FEED = 256 * 1024;
export const MAX_RELEASES = 500;
export const MAX_CHANGES = 50;
export const MAX_LINE = 500;

/** Where a release's notes are read in full. */
export function notesAddress(version) {
  return `https://scribant.app/releases/${version}`;
}

function isVersion(text) {
  return typeof text === "string" && /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(text);
}

/** Orders versions as numbers: negative when `a` is older than `b`. */
export function compareVersions(a, b) {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
}

function line(what, text) {
  // eslint-disable-next-line no-control-regex
  if (typeof text !== "string" || text.length === 0 || Buffer.byteLength(text) > MAX_LINE || /[\u0000-\u001f\u007f-\u009f]/.test(text)) {
    throw new Error(`${what} must be one line of at most ${MAX_LINE} bytes`);
  }
  return text;
}

function image(what, name) {
  if (typeof name !== "string" || !/^[a-z0-9][a-z0-9._\/:-]{0,199}@sha256:[0-9a-f]{64}$/.test(name)) {
    throw new Error(`${what}: ${JSON.stringify(name)} is not an image named by its digest`);
  }
  return name;
}

/**
 * A release's notes, from docs/releases/<version>.md:
 *
 *     ---
 *     apps: 0.4.0
 *     ---
 *     # Scribant 0.4.0
 *
 *     What the release is, in a line.
 *
 *     - A change.
 *     - Another.
 *
 * `apps` is the oldest version of the Mac and iPhone apps that works with this server, and
 * may be left out with its `---` lines. The title names the version. The first paragraph is
 * the summary, and the first list the changes; what follows is for the website alone.
 *
 * @returns {{ summary: string, changes: string[], apps: string | null }}
 */
export function readNotes(text, version) {
  if (!isVersion(version)) {
    throw new Error(`${JSON.stringify(version)} is not a version as 1.2.3`);
  }
  let body = text.replaceAll("\r\n", "\n");
  let apps = null;
  const front = body.match(/^---\n([\s\S]*?)\n---\n/);
  if (front !== null) {
    for (const entry of front[1].split("\n").filter((l) => l.trim() !== "")) {
      const match = entry.match(/^apps:\s*(\S+)\s*$/);
      if (match === null || !isVersion(match[1])) {
        throw new Error(`${version}'s notes: ${JSON.stringify(entry)} is not \`apps: 1.2.3\``);
      }
      apps = match[1];
    }
    body = body.slice(front[0].length);
  }
  if (apps !== null && compareVersions(apps, version) > 0) {
    throw new Error(`${version}'s notes ask for apps at ${apps}, which is newer than the release`);
  }
  const blocks = body
    .split(/\n\s*\n/)
    .map((block) => block.trim())
    .filter((block) => block !== "");
  const title = blocks.shift() ?? "";
  if (!/^# \S/.test(title) || title.includes("\n") || !title.endsWith(` ${version}`)) {
    throw new Error(`${version}'s notes must begin with a title that ends with the version, as "# Scribant ${version}"`);
  }
  const first = blocks.shift() ?? "";
  if (first === "" || /^[-#*]/.test(first)) {
    throw new Error(`${version}'s notes need a line saying what the release is, after the title`);
  }
  const summary = line(`${version}'s summary`, first.replaceAll(/\s*\n\s*/g, " "));
  const list = blocks.find((block) => block.startsWith("- "));
  if (list === undefined) {
    throw new Error(`${version}'s notes list no changes: lines that begin with "- "`);
  }
  const changes = list
    .split(/\n(?=- )/)
    .map((item) => line(`a change of ${version}`, item.slice(2).replaceAll(/\s*\n\s*/g, " ").trim()));
  if (changes.length > MAX_CHANGES) {
    throw new Error(`${version}'s notes list more than ${MAX_CHANGES} changes`);
  }
  return { summary, changes, apps };
}

/** An image's name without its digest. */
function imageName(name) {
  return name.slice(0, name.indexOf("@"));
}

/** Checks one release as the reader will, and returns it with its fields in the feed's order. */
export function checked(release) {
  if (typeof release !== "object" || release === null || !isVersion(release.version)) {
    throw new Error("a release has no version as 1.2.3");
  }
  const version = release.version;
  if (typeof release.published !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(release.published)) {
    throw new Error(`${version}'s day, ${JSON.stringify(release.published)}, is not a day as 2026-12-23`);
  }
  if (!Array.isArray(release.changes) || release.changes.length > MAX_CHANGES) {
    throw new Error(`${version} must list at most ${MAX_CHANGES} changes`);
  }
  const out = {
    version,
    published: release.published,
    summary: line(`${version}'s summary`, release.summary),
    changes: release.changes.map((change) => line(`a change of ${version}`, change)),
  };
  if (release.notes !== undefined && release.notes !== null) {
    line(`${version}'s notes`, release.notes);
    if (!release.notes.startsWith("https://") || /\s/.test(release.notes)) {
      throw new Error(`${version}'s notes must be an https:// address`);
    }
    out.notes = release.notes;
  }
  if (release.apps !== undefined && release.apps !== null) {
    if (!isVersion(release.apps) || compareVersions(release.apps, version) > 0) {
      throw new Error(`${version}'s apps, ${JSON.stringify(release.apps)}, is not a version up to its own`);
    }
    out.apps = release.apps;
  }
  out.server = image(`${version}'s server`, release.server);
  out.converter = image(`${version}'s converter`, release.converter);
  return out;
}

/**
 * The feed with `release` in it: `current` as it was parsed, or `null` before the first
 * release. A version listed already is replaced, so a run made again changes nothing else.
 * The newest come first, and the oldest go once there are more than a reader takes. A release
 * whose server image has another name than this one's goes too: the images were renamed since,
 * those of the name before are no longer kept, and no server upgrades to them.
 * @returns {{ format: number, releases: object[] }}
 */
export function add(current, release) {
  if (current !== null && (typeof current !== "object" || current.format !== FORMAT || !Array.isArray(current.releases))) {
    throw new Error(`the feed that is there is not one of format ${FORMAT}`);
  }
  const added = checked(release);
  const kept = (current?.releases ?? []).map(checked).filter((r) => r.version !== added.version && imageName(r.server) === imageName(added.server));
  const releases = [added, ...kept].sort((a, b) => compareVersions(b.version, a.version)).slice(0, MAX_RELEASES);
  return { format: FORMAT, releases };
}

/** The feed as it is published: the bytes that are signed. */
export function render(feed) {
  const text = JSON.stringify(feed, null, 2) + "\n";
  if (Buffer.byteLength(text) > MAX_FEED) {
    throw new Error(`the feed is larger than the ${MAX_FEED} bytes a server reads`);
  }
  return text;
}

/** A release for the feed, from its notes and what was published. */
export function fromNotes(notes, { version, published, server, converter }) {
  const read = readNotes(notes, version);
  return checked({
    version,
    published,
    summary: read.summary,
    changes: read.changes,
    notes: notesAddress(version),
    apps: read.apps,
    server,
    converter,
  });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = new URL("../../", import.meta.url);
  const notesOf = (version) => readFileSync(new URL(`docs/releases/${version}.md`, root), "utf8");
  const [command, ...args] = process.argv.slice(2);
  if (command === "check" && args.length === 0) {
    const files = readdirSync(new URL("docs/releases/", root)).filter((name) => name.endsWith(".md") && name !== "README.md");
    for (const name of files) {
      readNotes(notesOf(name.slice(0, -3)), name.slice(0, -3));
    }
    console.log(`${files.length} release notes read.`);
  } else if (command === "add" && args.length === 6) {
    const [currentPath, version, published, server, converter, out] = args;
    const current = currentPath === "-" ? null : JSON.parse(readFileSync(currentPath, "utf8"));
    const feed = add(current, fromNotes(notesOf(version), { version, published, server, converter }));
    writeFileSync(out, render(feed));
    console.log(`${out}: ${feed.releases.length} releases, the newest ${feed.releases[0].version}.`);
  } else {
    console.error("usage: feed.mjs add <current feed or -> <version> <day> <server image> <converter image> <out file>\n       feed.mjs check");
    process.exit(2);
  }
}
