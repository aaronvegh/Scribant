#!/usr/bin/env node
// Builds the public website into website/dist (Phase 4 step 11, decision 0193).
//
//   node website/build.mjs              build and check the site, with its search
//   node website/build.mjs --no-search  the same without the search's index, which is quick
//   node website/build.mjs --publish    as it is published: refuses while site.json lacks
//                                       something a published page needs
//
// The pages are Markdown in website/content, the releases' notes are docs/releases, and the
// look is website/assets/site.css with the brand's colours from website/lib/brand.mjs. The Help
// page's form posts to the service that site.json names (decision 0194), and the Try page asks
// another for a demo (0198). The build stops,
// saying why, for a link that leads nowhere, a picture that is missing or that no page
// shows, a page the list of pages does not name, or the product's name written in a page (it
// is in site.json alone, decision 0175).

import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { BRAND, DAY, NIGHT } from "./lib/brand.mjs";

import { check, versioned } from "./lib/check.mjs";
import { fill, render } from "./lib/markdown.mjs";
import { firstCommand, readApps, readDocs, readHome, readPages, readPicture, readReleases, readSite, words } from "./lib/site.mjs";
import * as templates from "./lib/templates.mjs";

const root = dirname(fileURLToPath(import.meta.url));
const repository = join(root, "..");
const dist = join(root, "dist");
const flags = new Set(process.argv.slice(2));
for (const flag of flags) {
  if (!["--no-search", "--publish"].includes(flag)) {
    console.error("usage: build.mjs [--no-search] [--publish]");
    process.exit(2);
  }
}

/**
 * The brand's colours and typefaces, as the stylesheet's variables: the page by night is for a
 * reader whose system is dark, unless they chose day, and for one who chose night.
 */
function brand() {
  const lines = (values) => Object.entries(values).map(([name, value]) => `  ${name}: ${value};`).join("\n");
  const always = Object.fromEntries(Object.entries(BRAND).map(([name, value]) => [`--${name}`, value]));
  return `:root {\n${lines(always)}\n${lines(DAY)}\n}\n
@media (prefers-color-scheme: dark) {\n:root:not([data-theme="day"]) {\n${lines(NIGHT)}\n}\n}\n
:root[data-theme="night"] {\n${lines(NIGHT)}\n}\n`;
}

/** The typefaces the site sets text in, from the tokens' own files, with their licences. */
function fonts() {
  const from = join(repository, "packages", "tokens", "fonts");
  const families = ["inter", "newsreader", "jetbrains-mono"];
  const css = readFileSync(join(from, "fonts.css"), "utf8");
  const faces = css
    .split(/(?=\/\* [a-z-]+ \*\/\n@font-face)/)
    .filter((block) => families.some((family) => block.startsWith(`/* ${family}-`)))
    // The site sets no italic text in the mono face; every other face is used.
    .filter((block) => !block.startsWith("/* jetbrains-mono-") || !block.includes("italic"))
    .map((block) => block.replaceAll("url('./", "url('fonts/").replace("font-display: block", "font-display: swap"));
  if (faces.length === 0) {
    throw new Error("the tokens' fonts.css is not laid out as the site's build reads it");
  }
  for (const family of families) {
    cpSync(join(from, family), join(dist, "assets", "fonts", family), { recursive: true });
  }
  return faces.join("");
}

/** How a page at `path` writes the address of something at `target`, both from the root. */
function from(path) {
  const up = "../".repeat(path.split("/").length - 1);
  return (target) => (up + target === "" ? "./" : up + target);
}

/** The mark of each file that pages load, once it is known. */
const marks = new Map();

function write(path, html) {
  const file = join(dist, path.endsWith("/") || path === "" ? `${path}index.html` : path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, versioned(html, dist, marks));
}

/** The pictures that some page shows. */
const shown = new Set();

/** A picture, with its address by day and by night written from the page. */
function pictured(name, to) {
  const found = readPicture(root, name);
  shown.add(name);
  if (found.night) {
    shown.add(found.night);
  }
  return { ...found, src: to(`pictures/${name}`), night: found.night && to(`pictures/${found.night}`) };
}

/** A page's Markdown as HTML, its links and pictures written from the page. */
function markdown(body, to, where) {
  try {
    return render(body, {
      picture: (name) => pictured(name, to),
      figure: (shot) => templates.picture(shot),
      link(href) {
        // A link to the site is written from its root, as /docs/…; anything else is left.
        if (!href.startsWith("/")) {
          if (!/^(https?:|mailto:|#)/.test(href)) {
            throw new Error(`the link "${href}" must begin with / (a page of the site), # (a part of this page), https: or mailto:`);
          }
          return href;
        }
        const [path, part] = href.slice(1).split("#");
        return to(path) + (part ? `#${part}` : "");
      },
    });
  } catch (error) {
    throw new Error(`${where}: ${error.message}`, { cause: error });
  }
}

/** The product's name, written in a page: it belongs in site.json alone. */
function namedIn(site, text) {
  const plain = (word) => word.normalize("NFKD").replace(/[̀-ͯ]/g, "");
  // The name as a word of its own, with its accents or without, and not the lower-case code
  // name that commands, images and addresses carry.
  const name = new RegExp(`(?<![\\w.@/-])(${site.name}|${plain(site.name)})(?![\\w@/-]|\\.\\w)`);
  return name.test(text);
}

function main() {
  const releases = readReleases(join(repository, "docs", "releases"));
  const site = readSite(root, releases);
  if (flags.has("--publish") && !site.testflight) {
    throw new Error("site.json has no testflight link: the page that tells people how to get the iPhone app needs it before the site is published");
  }
  // Until the link is known, a build that is not published points at TestFlight's own page.
  site.testflight ??= "https://testflight.apple.com/";

  for (const file of ["site.css"]) {
    if (namedIn(site, readFileSync(join(root, "assets", file), "utf8"))) {
      throw new Error(`assets/${file} writes the product's name: it belongs in site.json alone`);
    }
  }
  const folders = readdirSync(join(root, "content", "docs"), { withFileTypes: true })
    .filter((section) => section.isDirectory())
    .map((section) => `docs/${section.name}`);
  for (const folder of [...folders, "apps", "pages"]) {
    for (const file of readdirSync(join(root, "content", folder))) {
      if (namedIn(site, readFileSync(join(root, "content", folder, file), "utf8"))) {
        throw new Error(`content/${folder}/${file} writes the product's name: write {{name}}, so that it is in site.json alone`);
      }
    }
  }

  if (namedIn(site, readFileSync(join(root, "content", "home.md"), "utf8"))) {
    throw new Error("content/home.md writes the product's name: write {{name}}, so that it is in site.json alone");
  }

  const sections = readDocs(root, site);
  rmSync(dist, { recursive: true, force: true });
  mkdirSync(join(dist, "assets"), { recursive: true });

  // What every page loads.
  writeFileSync(join(dist, "assets", "site.css"), fonts() + brand() + readFileSync(join(root, "assets", "site.css"), "utf8"));
  for (const file of ["icon.svg", "theme.js", "site.js", "home.js", "help.js", "try.js"]) {
    cpSync(join(root, "assets", file), join(dist, "assets", file));
  }
  for (const file of ["wordmark-dark.svg"]) {
    cpSync(join(repository, "docs", "brand", file), join(dist, "assets", file));
  }
  // The pictures alone, without the steps that take them.
  cpSync(join(root, "pictures"), join(dist, "pictures"), { recursive: true, filter: (source) => !/\.(md|steps)$/.test(source) });

  const page = (path, parts) => templates.page({ site, sections, to: from(path), path, ...parts });

  // The home page.
  const at = from("");
  const installing = sections.flatMap((section) => section.pages).find((entry) => entry.path === "docs/getting-started/installing/");
  write(
    "",
    page("", {
      title: "",
      description: site.tagline,
      scripts: ["assets/home.js"],
      body: templates.home({
        site,
        to: at,
        words: readHome(root, site),
        tour: templates.TOUR.map(({ wide, narrow, alt }) => ({ wide: { ...pictured(wide, at), alt }, narrow: pictured(narrow, at) })),
        apps: templates.APPS.map(({ picture, alt }) => ({ ...pictured(picture, at), alt })),
        command: firstCommand(installing),
      }),
    }),
  );

  // Each app's own page.
  const apps = readApps(root, site);
  for (const entry of apps) {
    const { wide, narrow, alt, shots } = templates.APP_PAGES[entry.slug];
    if (shots.length !== entry.features.length) {
      throw new Error(`${entry.where} says ${entry.features.length} things that the app does best, and lib/templates.mjs has ${shots.length} pictures for them`);
    }
    const to = from(entry.path);
    write(
      entry.path,
      page(entry.path, {
        title: entry.title,
        description: entry.lead,
        current: "apps",
        scripts: ["assets/home.js"],
        body: templates.app({
          site,
          to,
          entry,
          apps,
          wide: { ...pictured(wide, to), alt },
          narrow: pictured(narrow, to),
          shots: shots.map((shot) => ({ ...pictured(shot.picture, to), alt: shot.alt })),
        }),
      }),
    );
  }

  // The documentation.
  const scripts = ["assets/site.js"];
  const all = sections.flatMap((section) => section.pages.map((entry) => ({ section, entry })));
  write("docs/", page("docs/", { title: "Documentation", description: `How to install, run, administer and use ${site.name}.`, current: "docs", scripts, body: templates.docsIndex({ site, sections, to: from("docs/") }) }));
  all.forEach(({ section, entry }, index) => {
    const to = from(entry.path);
    const { html, headings } = markdown(entry.body, to, entry.where);
    write(
      entry.path,
      page(entry.path, {
        title: entry.title,
        description: entry.lead || entry.title,
        current: "docs",
        scripts,
        body: templates.doc({ sections, to, section, entry, html, headings, previous: all[index - 1]?.entry, next: all[index + 1]?.entry }),
      }),
    );
  });

  // The releases. Their notes name the product as they were published with it.
  write("releases/", page("releases/", { title: "Releases", description: `Each version of ${site.name}, and what changed in it.`, current: "releases", body: templates.releasesIndex({ site, to: from("releases/"), releases }) }));
  for (const entry of releases) {
    const to = from(entry.path);
    const { html } = markdown(fill(entry.body, words(site), `docs/releases/${entry.version}.md`), to, `docs/releases/${entry.version}.md`);
    write(entry.path, page(entry.path, { title: entry.title, description: entry.summary, current: "releases", body: templates.release({ to, entry, html }) }));
  }

  // The Help page, with its form, and the pages that stand alone.
  write("help/", page("help/", { title: "Help", description: `Ask a question about installing, running or using ${site.name}.`, current: "help", scripts: [...scripts, "assets/help.js"], body: templates.help({ site, to: from("help/") }) }));
  // The Try page, where someone starts a demo (decision 0198).
  const trying = from("try/");
  write("try/", page("try/", { title: `Try ${site.name}`, description: `Get a ${site.name} server of your own for a day, with a made-up team in it.`, current: "try", scripts: ["assets/try.js"], body: templates.demo({ site, to: trying, shot: { ...pictured("ipad-home.png", trying), alt: "Home in the demo, with what needs you today" } }) }));
  const pages = readPages(root, site);
  for (const entry of pages) {
    const to = from(entry.path);
    const { html } = markdown(entry.body, to, entry.where);
    write(entry.path, page(entry.path, { title: entry.title, description: entry.lead || entry.title, body: templates.plain({ entry, html }) }));
  }

  // The page for a wrong address, which the server gives at any depth.
  const rooted = (target) => `/${target}`;
  write("404.html", templates.page({ site, sections, to: rooted, path: "404.html", title: "This page does not exist", description: "The address is wrong, or the page moved.", body: templates.missing({ to: rooted }) }));

  const paths = ["", ...apps.map((entry) => entry.path), "docs/", ...all.map(({ entry }) => entry.path), "releases/", ...releases.map((r) => r.path), "help/", "try/", ...pages.map((p) => p.path)];
  writeFileSync(join(dist, "sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${paths.map((p) => `  <url><loc>https://${site.domain}/${p}</loc></url>`).join("\n")}\n</urlset>\n`);
  writeFileSync(join(dist, "robots.txt"), `User-agent: *\nAllow: /\nSitemap: https://${site.domain}/sitemap.xml\n`);

  // A picture that no page shows is an old one left behind.
  const unused = readdirSync(join(root, "pictures")).filter((file) => file.endsWith(".png") && !shown.has(file));
  if (unused.length > 0) {
    throw new Error(`no page shows ${unused.join(", ")}: use each picture in website/pictures, or delete it`);
  }

  const mistakes = check(dist);
  if (mistakes.length > 0) {
    throw new Error(`the site has ${mistakes.length} mistake(s):\n  ${mistakes.join("\n  ")}`);
  }

  if (!flags.has("--no-search")) {
    // The search's index and its script, made from the pages' own words; nothing is sent
    // anywhere when someone searches.
    execFileSync(join(root, "node_modules", ".bin", "pagefind"), ["--site", dist, "--quiet"], { stdio: "inherit" });
  }
  console.log(`Built ${paths.length} pages in website/dist${flags.has("--no-search") ? ", without the search" : ""}.`);
}

try {
  main();
} catch (error) {
  console.error(`website: ${error.message}`);
  process.exit(1);
}
