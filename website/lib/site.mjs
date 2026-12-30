// Reads what the site is made from (decision 0193): site.json, the documentation's pages in
// content/docs, the pages that stand alone in content/pages, the pictures, and each
// release's notes in docs/releases.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { compareVersions, readNotes } from "../../scripts/release/feed.mjs";
import { curl, fill, frontMatter } from "./markdown.mjs";

/** The site's own words, with the newest release's version among them. */
export function readSite(root, releases) {
  const site = JSON.parse(readFileSync(join(root, "site.json"), "utf8"));
  for (const key of ["name", "tagline", "about", "domain", "source", "image", "mac", "form", "demo"]) {
    if (typeof site[key] !== "string" || site[key] === "") {
      throw new Error(`site.json: ${key} is missing`);
    }
  }
  return { ...site, version: releases[0]?.version };
}

/** The words a page may write as `{{key}}`. */
export function words(site) {
  return {
    name: site.name,
    domain: site.domain,
    source: site.source,
    image: site.image,
    mac: site.mac,
    testflight: site.testflight,
    version: site.version,
  };
}

/**
 * The documentation: content/docs/nav.json names the sections and their pages in order, and
 * each page is content/docs/<section>/<page>.md, with its title and lead in its front matter.
 * A page that the list does not name, or a name with no page, is a mistake.
 */
export function readDocs(root, site) {
  const dir = join(root, "content", "docs");
  const nav = JSON.parse(readFileSync(join(dir, "nav.json"), "utf8"));
  const named = new Set();
  const sections = nav.map((section) => {
    const pages = section.pages.map((slug) => {
      const file = join(dir, section.slug, `${slug}.md`);
      const where = `content/docs/${section.slug}/${slug}.md`;
      let source;
      try {
        source = readFileSync(file, "utf8");
      } catch {
        throw new Error(`nav.json names ${where}, which does not exist`);
      }
      named.add(`${section.slug}/${slug}.md`);
      const { data, body } = frontMatter(fill(source, words(site), where), where);
      if (!data.title) {
        throw new Error(`${where}: its front matter has no title`);
      }
      return { slug, where, path: `docs/${section.slug}/${slug}/`, title: curl(data.title), lead: curl(data.lead ?? ""), body };
    });
    return { slug: section.slug, title: section.title, pages };
  });
  for (const section of readdirSync(dir, { withFileTypes: true })) {
    if (!section.isDirectory()) {
      continue;
    }
    for (const file of readdirSync(join(dir, section.name))) {
      if (file.endsWith(".md") && !named.has(`${section.name}/${file}`)) {
        throw new Error(`content/docs/${section.name}/${file} is not named in nav.json`);
      }
    }
  }
  return sections;
}

/**
 * The pages that stand alone, such as Privacy: content/pages/<page>.md, each with its title
 * and lead in its front matter, at /<page>/.
 */
export function readPages(root, site) {
  const dir = join(root, "content", "pages");
  return readdirSync(dir)
    .filter((file) => file.endsWith(".md"))
    .sort()
    .map((file) => {
      const where = `content/pages/${file}`;
      const { data, body } = frontMatter(fill(readFileSync(join(dir, file), "utf8"), words(site), where), where);
      if (!data.title) {
        throw new Error(`${where}: its front matter has no title`);
      }
      return { slug: file.slice(0, -3), where, path: `${file.slice(0, -3)}/`, title: curl(data.title), lead: curl(data.lead ?? ""), body };
    });
}

/** The apps' own pages, in the order the site shows them, each content/apps/<app>.md. */
export const APP_SLUGS = ["chat", "mail", "docs", "issues", "home", "admin"];

/**
 * An app's page, at /apps/<app>/: its headline and lead in its front matter, then what it does
 * best, each with a paragraph and a list (##), and last a part whose title begins with "Also",
 * which holds everything else in a line or two each (###).
 */
export function readApps(root, site) {
  const dir = join(root, "content", "apps");
  const stray = readdirSync(dir).find((file) => !APP_SLUGS.includes(file.replace(/\.md$/, "")));
  if (stray !== undefined) {
    throw new Error(`content/apps/${stray} is not one of the apps: ${APP_SLUGS.join(", ")}`);
  }
  return APP_SLUGS.map((slug) => {
    const where = `content/apps/${slug}.md`;
    const { data, body } = frontMatter(fill(readFileSync(join(dir, `${slug}.md`), "utf8"), words(site), where), where);
    for (const key of ["title", "headline", "lead"]) {
      if (!data[key]) {
        throw new Error(`${where}: its front matter has no ${key}`);
      }
    }
    const features = [];
    let also;
    for (const line of body.split("\n").map((text) => text.trim()).filter((text) => text !== "")) {
      const [, marks, text] = /^(##|###|-) (.+)$/.exec(line) ?? [undefined, "", line];
      const item = also ? also.items.at(-1) : features.at(-1);
      if (marks === "##" && !also && text.startsWith("Also ")) {
        also = { title: curl(text), items: [] };
      } else if (marks === "##" && !also) {
        features.push({ title: curl(text), text: "", points: [] });
      } else if (marks === "###" && also) {
        also.items.push({ title: curl(text), text: "" });
      } else if (marks === "-" && !also && item?.text) {
        item.points.push(curl(text));
      } else if (marks === "" && !text.startsWith("#") && item?.text === "") {
        item.text = curl(text);
      } else {
        throw new Error(`${where}: "${line.slice(0, 40)}" has no place on the page`);
      }
    }
    const empty = [...features, ...(also?.items ?? [])].find((item) => item.text === "");
    if (empty) {
      throw new Error(`${where}: "${empty.title}" has no text under it`);
    }
    if (features.length === 0 || !also?.items.length) {
      throw new Error(`${where} needs what the app does best (##), then a part that begins "Also" with its items (###)`);
    }
    return { slug, where, path: `apps/${slug}/`, title: curl(data.title), headline: curl(data.headline), lead: curl(data.lead), features, also };
  });
}

/**
 * The home page's words, from content/home.md: the headline with two paragraphs, then four
 * parts, each with a title and its items. The page's layout has a place for each, so their
 * number is fixed: six apps, three reasons, three things to come and three steps.
 */
export function readHome(root, site) {
  const where = "content/home.md";
  const blocks = fill(readFileSync(join(root, "content", "home.md"), "utf8"), words(site), where)
    .replaceAll("\r\n", "\n")
    .split(/\n\s*\n|\n(?=#)|(?<=^#.*)\n/m)
    .map((block) => block.trim().replace(/\s*\n\s*/g, " "))
    .filter((block) => block !== "");
  const lead = [];
  const parts = [];
  let title;
  for (const block of blocks) {
    const [, marks, text] = /^(#{1,3}) (.+)$/.exec(block) ?? [];
    const part = parts.at(-1);
    const item = part?.items.at(-1);
    if (marks === "#" && title === undefined) {
      title = curl(text);
    } else if (marks === "##") {
      parts.push({ title: curl(text), items: [] });
    } else if (marks === "###" && part) {
      part.items.push({ title: curl(text), text: "" });
    } else if (marks === undefined && !block.startsWith("#") && title !== undefined && !part) {
      lead.push(curl(block));
    } else if (marks === undefined && !block.startsWith("#") && item && item.text === "") {
      item.text = curl(block);
    } else {
      throw new Error(`${where}: "${block.slice(0, 40)}" has no place on the page`);
    }
  }
  if (title === undefined || lead.length !== 2) {
    throw new Error(`${where} begins with a headline (#) and two paragraphs`);
  }
  const counts = parts.map((part) => part.items.length).join(", ");
  if (counts !== "6, 3, 3, 3") {
    throw new Error(`${where} has four parts (##) with 6, 3, 3 and 3 items (###), not ${counts || "none"}`);
  }
  const empty = parts.flatMap((part) => part.items).find((item) => item.text === "");
  if (empty) {
    throw new Error(`${where}: "${empty.title}" has no text under it`);
  }
  return { title, lead: lead[0], small: lead[1], apps: parts[0], reasons: parts[1], coming: parts[2], steps: parts[3] };
}

/** Every release's notes, the newest first, checked as the feed's script checks them. */
export function readReleases(notesDir) {
  return readdirSync(notesDir)
    .filter((file) => /^\d+\.\d+\.\d+\.md$/.test(file))
    .map((file) => {
      const version = file.slice(0, -3);
      const text = readFileSync(join(notesDir, file), "utf8").replaceAll("\r\n", "\n");
      const notes = readNotes(text, version);
      const body = text.replace(/^---\n[\s\S]*?\n---\n/, "");
      const title = /^# (.+)$/m.exec(body)[1];
      return { version, title, summary: notes.summary, apps: notes.apps, path: `releases/${version}/`, body: body.replace(/^# .+\n/, "") };
    })
    .sort((a, b) => compareVersions(b.version, a.version));
}

/** The first command on a page of the documentation, as the home page shows the installer's. */
export function firstCommand(page) {
  const command = /^```sh\n([\s\S]*?)\n```$/m.exec(page.body)?.[1];
  if (command === undefined) {
    throw new Error(`${page.where} has no command (a block of sh)`);
  }
  return command;
}

/** A PNG's width and height, from its header. */
export function pngSize(file) {
  const bytes = readFileSync(file);
  if (bytes.length < 24 || bytes.readUInt32BE(0) !== 0x89504e47 || bytes.toString("latin1", 12, 16) !== "IHDR") {
    throw new Error(`${file} is not a PNG`);
  }
  return { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) };
}

/**
 * A picture of the apps, from pictures/: named for the device it was taken on (`mac-`,
 * `ipad-` or `iphone-`), which decides how wide it is drawn. Each is kept at twice the size
 * it is drawn at. The apps are pictured by day and by night, as `NAME.png` and
 * `NAME-night.png`, both of one size; `night` is the second one's name.
 */
export function readPicture(root, name) {
  const device = /^(mac|ipad|iphone|terminal)-[a-z0-9-]+\.png$/.exec(name)?.[1];
  if (device === undefined) {
    throw new Error(`${name}: a picture is named mac-, ipad-, iphone- or terminal-, then what it shows, and is a .png`);
  }
  let size;
  try {
    size = pngSize(join(root, "pictures", name));
  } catch {
    throw new Error(`pictures/${name} does not exist, or is not a PNG`);
  }
  const picture = { device, width: Math.round(size.width / 2), height: Math.round(size.height / 2) };
  if (device === "terminal") {
    return picture;
  }
  const night = name.replace(/\.png$/, "-night.png");
  let other;
  try {
    other = pngSize(join(root, "pictures", night));
  } catch {
    throw new Error(`pictures/${night} does not exist, or is not a PNG: the apps are pictured by day and by night`);
  }
  if (other.width !== size.width || other.height !== size.height) {
    throw new Error(`pictures/${night} and pictures/${name} are not of one size`);
  }
  return { ...picture, night };
}
