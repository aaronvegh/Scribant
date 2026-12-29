// Checks a built site (decision 0193): every link from a page to another page, picture or
// file of the site leads somewhere, and every `#part` it names is on the page it leads to.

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
      const [path, part] = reference.split("#");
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
