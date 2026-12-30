// Checks a built site (decision 0193): every link from a page to another page, picture or
// file of the site leads somewhere, and every `#part` it names is on the page it leads to.

import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, posix, relative } from "node:path";

function htmlFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    // The search's own files are not ours to check.
    if (entry.isDirectory()) {
      return entry.name === "pagefind" ? [] : htmlFiles(path);
    }
    return entry.name.endsWith(".html") ? [path] : [];
  });
}

/**
 * The page with a mark of what is in each stylesheet, script and picture it loads after the
 * file's address, as `site.css?v=3f2a9c01d4`. A browser keeps such files for days without asking
 * again: with the mark, a page from a new release never gets a file kept from an old one. The
 * typefaces have none, since the stylesheet names them too and they do not change.
 */
export function versioned(html, dist, marks = new Map()) {
  return html.replace(/(\s(?:href|src|srcset)=")((?:\.\.\/)*\/?)((?:assets|pictures)\/[^"/?#]+)(")/g, (_, before, up, file, after) => {
    if (!marks.has(file)) {
      const path = join(dist, file);
      // A file that is missing is left for the check to name.
      marks.set(file, existsSync(path) ? `?v=${createHash("sha256").update(readFileSync(path)).digest("hex").slice(0, 10)}` : "");
    }
    return `${before}${up}${file}${marks.get(file)}${after}`;
  });
}

/** The ids a page has. */
export function ids(html) {
  return new Set([...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1]));
}

/** What a page links to and loads: every href, src and srcset (each names one file). */
export function references(html) {
  return [...html.matchAll(/\s(?:href|src|srcset)="([^"]*)"/g)].map((m) => m[1].replaceAll("&amp;", "&"));
}

/**
 * The mistakes in the site built in `dist`, each as a line of words; none if it is whole.
 * Addresses of other sites are not followed.
 */
export function check(dist) {
  const mistakes = [];
  const pages = new Map(htmlFiles(dist).map((file) => [file, readFileSync(file, "utf8")]));
  for (const [file, html] of pages) {
    const from = relative(dist, file);
    // The page for a wrong address is served at any depth, so it names everything from the root.
    const rooted = from === "404.html";
    for (const reference of references(html)) {
      if (/^(https?:|mailto:|data:)/.test(reference)) {
        continue;
      }
      const [address, part] = reference.split("#");
      const [path] = address.split("?");
      if (path.startsWith("/") !== rooted && path !== "") {
        mistakes.push(`${from}: "${reference}" is written ${rooted ? "from the page" : "from the root"}, and must be ${rooted ? "from the root" : "from the page"}`);
        continue;
      }
      let target = path === "" ? file : join(rooted ? dist : dirname(file), posix.normalize(path));
      if (existsSync(target) && statSync(target).isDirectory()) {
        target = join(target, "index.html");
      }
      if (relative(dist, target).startsWith("..")) {
        mistakes.push(`${from}: "${reference}" leads out of the site`);
        continue;
      }
      // The search's files are made after the check.
      if (relative(dist, target).startsWith("pagefind")) {
        continue;
      }
      if (!existsSync(target)) {
        mistakes.push(`${from}: "${reference}" leads nowhere`);
        continue;
      }
      if (part !== undefined && part !== "") {
        const there = pages.get(target);
        if (there === undefined || !ids(there).has(part)) {
          mistakes.push(`${from}: "${reference}" names a part the page does not have`);
        }
      }
    }
  }
  return mistakes;
}
