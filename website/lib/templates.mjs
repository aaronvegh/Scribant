// The site's pages: the header and footer every page has, the home page, a page of the
// documentation, a release's notes, and the Help page with its form. The documentation and
// the Help page are laid out as the mockups Aaron approved on 2026-12-04 drew them.
//
// Every address is written from the page it is on (`to`), so the built site works at any
// address, and from a folder on a disk.

import { icon } from "./icons.mjs";
import { escape } from "./markdown.mjs";

/**
 * A picture of the apps, by day and by night: the stylesheet shows the one for the page's
 * colours, and the browser loads only that one. On a narrow window `phone`, if there is one,
 * is shown in its place. One at the head of a page is loaded at once (`eager`).
 */
export function picture(shot, phone, loading = "lazy") {
  const one = (night) => {
    const src = (s) => escape(night ? s.night : s.src);
    const narrow = phone ? `<source media="(max-width: 760px)" srcset="${src(phone)}" width="${phone.width}" height="${phone.height}">` : "";
    return `<picture class="${night ? "only-night" : "only-day"}">${narrow}<img src="${src(shot)}" width="${shot.width}" height="${shot.height}" alt="${escape(shot.alt)}" loading="${loading}" decoding="async"></picture>`;
  };
  return shot.night ? one(false) + one(true) : `<img src="${escape(shot.src)}" width="${shot.width}" height="${shot.height}" alt="${escape(shot.alt)}" loading="${loading}" decoding="async">`;
}

function header(site, to, current) {
  const link = (key, href, label) => `<a class="site-nav-link" href="${to(href)}"${current === key ? ' aria-current="page"' : ""}>${label}</a>`;
  return `<header class="site-header">
  <div class="site-header-row">
  <a class="site-brand" href="${to("")}" aria-label="${escape(site.name)}, home"><img class="site-wordmark" src="${to("assets/wordmark-dark.svg")}" alt="${escape(site.name)}" height="34"></a>
  <nav class="site-nav" aria-label="Site">
    ${link("apps", "#apps", "Apps")}
    ${link("docs", "docs/", "Documentation")}
    ${link("releases", "releases/", "Releases")}
    ${link("help", "help/", "Help")}
    <a class="site-nav-link" href="${escape(site.source)}">Source</a>
    <button class="site-round" type="button" data-theme-button aria-pressed="false" aria-label="Night mode" title="Night mode" hidden>${icon("moon", "site-inline-icon site-moon")}${icon("sun", "site-inline-icon site-sun")}</button>
    <span class="site-nav-buttons">
      <a class="site-button" data-variant="light" href="${to("try/")}"${current === "try" ? ' aria-current="page"' : ""}>Try it</a>
      <a class="site-button" data-variant="light" href="${to("docs/getting-started/installing/")}">Install</a>
    </span>
  </nav>
  </div>
</header>`;
}

/** The apps' pages, as the footer lists them. */
const APP_LINKS = [
  { path: "apps/chat/", title: "Chat" },
  { path: "apps/mail/", title: "Mail" },
  { path: "apps/docs/", title: "Docs" },
  { path: "apps/issues/", title: "Issues" },
  { path: "apps/home/", title: "Home and Search" },
  { path: "apps/admin/", title: "Admin" },
];

function footer(site, to, sections) {
  const docs = sections.map((s) => `<li><a href="${to(s.pages[0].path)}">${escape(s.title)}</a></li>`).join("\n      ");
  return `<footer class="site-footer">
  <div class="site-footer-columns">
    <div class="site-footer-about">
      <img class="site-wordmark-small" src="${to("assets/wordmark-dark.svg")}" alt="${escape(site.name)}" height="26">
      <p>${escape(site.about)}</p>
    </div>
    <ul class="site-footer-links" aria-label="Apps">
      <li class="site-footer-heading">Apps</li>
      ${APP_LINKS.map(({ path, title }) => `<li><a href="${to(path)}">${title}</a></li>`).join("\n      ")}
    </ul>
    <ul class="site-footer-links" aria-label="Documentation">
      <li class="site-footer-heading">Documentation</li>
      ${docs}
    </ul>
    <ul class="site-footer-links" aria-label="Project">
      <li class="site-footer-heading">Project</li>
      <li><a href="${escape(site.source)}">Source code</a></li>
      <li><a href="${to("releases/")}">Releases</a></li>
      <li><a href="${to("help/")}">Help</a></li>
      <li><a href="${escape(site.source)}/security">Security</a></li>
      <li><a href="${to("privacy/")}">Privacy</a></li>
    </ul>
  </div>
</footer>`;
}

/** A whole page: what every page has around `body`. */
export function page({ site, sections, to, path, title, description, current, body, scripts = [] }) {
  const full = title ? `${title} · ${site.name}` : `${site.name}: ${site.tagline}`;
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escape(full)}</title>
<meta name="description" content="${escape(description)}">
<link rel="canonical" href="https://${site.domain}/${path}">
<link rel="icon" href="${to("assets/icon.svg")}" type="image/svg+xml">
<link rel="preload" href="${to("assets/fonts/inter/inter-latin-wght-normal.woff2")}" as="font" type="font/woff2" crossorigin>
<script src="${to("assets/theme.js")}"></script>
<link rel="stylesheet" href="${to("assets/site.css")}">
${scripts.map((src) => `<script type="module" src="${to(src)}"></script>`).join("\n")}
</head>
<body class="site">
<a class="site-skip" href="#content">Skip to the page</a>
${header(site, to, current)}
${body}
${footer(site, to, sections)}
</body>
</html>
`;
}

/** The tour's tabs, in its order: each app's name, its icon, and its colour in the apps. */
export const TOUR = [
  { app: "Home", glyph: "house", tone: "home", wide: "ipad-home.png", narrow: "iphone-home.png", alt: "Home, with what needs you today across the apps" },
  { app: "Chat", glyph: "message-circle", tone: "chat", wide: "ipad-chat-thread.png", narrow: "iphone-chat-thread.png", alt: "Chat, with a thread open beside its channel" },
  { app: "Mail", glyph: "mail", tone: "mail", wide: "ipad-mail-ticket.png", narrow: "iphone-mail-ticket.png", alt: "Mail, with a customer’s question open as a ticket" },
  { app: "Docs", glyph: "file-text", tone: "docs", wide: "ipad-docs-file.png", narrow: "iphone-docs.png", alt: "Docs, with a team’s folders and files" },
  { app: "Issues", glyph: "bug", tone: "issues", wide: "ipad-issues.png", narrow: "iphone-issue.png", alt: "Issues, with a bug open beside the list" },
];

/**
 * How the apps look on the home page, in the order content/home.md writes them. Each
 * shows a part of its picture: `scale` is how much larger than its frame the picture is
 * drawn, and `x` and `y` where the part begins, in hundredths of the picture.
 */
export const APPS = [
  { glyph: "message-circle", tone: "chat", page: "apps/chat/", picture: "ipad-chat-feedback.png", scale: 1.8, x: 34.5, y: 45, alt: "A channel in Chat where people post what customers told them" },
  { glyph: "mail", tone: "mail", page: "apps/mail/", picture: "ipad-mail-note.png", scale: 1.85, x: 46, y: 9, alt: "A support ticket in Mail, with a private note between two of the customer’s messages" },
  { glyph: "file-text", tone: "docs", page: "apps/docs/", picture: "ipad-docs-comments.png", scale: 1.13, x: 11, y: 3, alt: "A document in Docs, with a comment and its reply in the margin" },
  { glyph: "bug", tone: "issues", page: "apps/issues/", picture: "ipad-issues-board.png", scale: 1.28, x: 21.4, y: 9, alt: "Issues as a board, with columns for open, in progress and fixed" },
  { glyph: "search", tone: "home", page: "apps/home/", picture: "ipad-search.png", scale: 1.28, x: 21.8, y: 3, alt: "Search, with what it found across the apps" },
  { glyph: "shield-check", tone: "admin", page: "apps/admin/", picture: "ipad-admin-people.png", scale: 1.28, x: 21.4, y: 3, alt: "Admin, with the people of an organisation and one person’s devices" },
];

/** The home page: what it is, a tour of it, the apps, why to run it, what is coming, and how to start. */
export function home({ site, to, words, tour, apps, command }) {
  const tabs = TOUR.map(
    (tab, i) => `<button class="site-tab" type="button" role="tab" id="tour-tab-${i}" aria-controls="tour-${i}" aria-selected="${i === 0}"${i === 0 ? "" : ' tabindex="-1"'}><span class="site-glyph" data-tone="${tab.tone}">${icon(tab.glyph)}</span>${tab.app}</button>`,
  );
  const panels = tour.map(({ wide, narrow }, i) => `<div class="site-tour-panel" role="tabpanel" id="tour-${i}" aria-labelledby="tour-tab-${i}"${i === 0 ? " data-current" : ""}>${picture(wide, narrow)}</div>`);
  const cards = words.apps.items.map((item, i) => {
    const { glyph, tone, page, scale, x, y } = APPS[i];
    return `<li class="site-app">
        <a class="site-app-picture" href="${to(`pictures/${APPS[i].picture}`)}" data-larger aria-label="See a larger picture of ${escape(item.title)}" style="--scale: ${scale}; --x: ${x}; --y: ${y}">${picture(apps[i])}<span class="site-larger">${icon("expand")}</span></a>
        <h3 class="site-app-title"><span class="site-glyph" data-tone="${tone}">${icon(glyph)}</span><a href="${to(page)}">${escape(item.title)}</a></h3>
        <p>${escape(item.text)}</p>
      </li>`;
  });
  const reasons = words.reasons.items.map((item) => `<li><h3>${escape(item.title)}</h3><p>${escape(item.text)}</p></li>`);
  const coming = words.coming.items.map((item) => `<li><h3>${escape(item.title)}</h3><p>${escape(item.text)}</p></li>`);
  const steps = words.steps.items.map((item) => `<li><h3>${escape(item.title)}</h3><p>${escape(item.text)}</p></li>`);
  return `<main id="content">
  <section class="site-hero">
    <div class="site-hero-text">
      <h1 class="site-hero-title">${escape(words.title)}</h1>
      <p class="site-hero-lead">${escape(words.lead)}</p>
      <div class="site-actions">
        <a class="site-button" data-variant="light" href="${to("try/")}">Try it</a>
        <a class="site-button" data-variant="gold" href="${to("docs/getting-started/installing/")}">Install ${escape(site.name)}</a>
        <a class="site-button" data-variant="light" href="${to("docs/")}">Read the guide</a>
      </div>
    </div>
    <div class="site-tour" data-tour>
      <div class="site-tour-bar">
        <div class="site-tabs" role="tablist" aria-label="The apps" hidden>
          ${tabs.join("\n          ")}
        </div>
        <button class="site-round" type="button" data-tour-pause aria-label="Pause the tour" hidden>${icon("pause", "site-inline-icon site-pause")}${icon("play", "site-inline-icon site-play")}</button>
      </div>
      <div class="site-tour-stage">
        ${panels.join("\n        ")}
      </div>
    </div>
    <p class="site-hero-small">${escape(words.small)}</p>
  </section>
  <section class="site-section" aria-labelledby="apps">
    <h2 class="site-section-title" id="apps">${escape(words.apps.title)}</h2>
    <ul class="site-apps">
      ${cards.join("\n      ")}
    </ul>
  </section>
  <section class="site-section" data-band aria-labelledby="why">
    <h2 class="site-section-title" id="why">${escape(words.reasons.title)}</h2>
    <ul class="site-reasons">
      ${reasons.join("\n      ")}
    </ul>
  </section>
  <section class="site-section" aria-labelledby="coming">
    <h2 class="site-section-title" id="coming">${escape(words.coming.title)}</h2>
    <ul class="site-reasons">
      ${coming.join("\n      ")}
    </ul>
  </section>
  <section class="site-section" data-band aria-labelledby="start">
    <h2 class="site-section-title" id="start">${escape(words.steps.title)}</h2>
    <div class="site-start">
      <ol class="site-steps">
        ${steps.join("\n        ")}
      </ol>
      <div class="site-start-command">
        <pre class="site-code" tabindex="0"><code>${escape(command)}</code></pre>
        <a class="site-button" data-variant="primary" href="${to("docs/getting-started/installing/")}">Follow the full instructions</a>
      </div>
    </div>
  </section>
  ${viewer(apps[0].src)}
</main>`;
}

/** The larger view of a page's pictures, which assets/home.js opens. */
function viewer(first) {
  return `<dialog class="site-viewer" data-viewer aria-label="A larger picture">
    <div class="site-viewer-picture" tabindex="0"><img src="${escape(first)}" alt="" loading="lazy"></div>
    <div class="site-viewer-bar">
      <p data-viewer-caption></p>
      <button class="site-round" type="button" data-viewer-back aria-label="The picture before">${icon("arrow-left")}</button>
      <button class="site-round" type="button" data-viewer-next aria-label="The next picture">${icon("arrow-right")}</button>
      <button class="site-round" type="button" data-viewer-close aria-label="Close" autofocus>${icon("x")}</button>
    </div>
  </dialog>`;
}

/**
 * How each app's page looks: its picture at the head, wide and on a narrow window, and one
 * for each thing content/apps/<app>.md says it does best, in that order. An iPad's picture
 * shows a part, as APPS says; an iPhone's shows the phone from its top.
 */
export const APP_PAGES = {
  chat: {
    glyph: "message-circle",
    tone: "chat",
    guide: "docs/using/chat/",
    wide: "ipad-chat-thread.png",
    narrow: "iphone-chat.png",
    alt: "Chat, with a channel open and a thread beside it",
    shots: [
      { picture: "ipad-chat.png", scale: 1.35, x: 0, y: 6, alt: "Chat’s sidebar, with a space’s channels, and the engineers’ channel open" },
      { picture: "iphone-chat-thread.png", alt: "A thread on the iPhone, with four replies to a proposal" },
      { picture: "ipad-chat-thread.png", scale: 2.04, x: 23.4, y: 18, alt: "Pinned messages in a channel" },
      { picture: "iphone-chat-list.png", alt: "The conversations on the iPhone, with their unread messages counted" },
    ],
  },
  mail: {
    glyph: "mail",
    tone: "mail",
    guide: "docs/using/mail/",
    wide: "ipad-mail-ticket.png",
    narrow: "iphone-mail-ticket.png",
    alt: "Mail, with a customer’s question open as a ticket",
    shots: [
      { picture: "ipad-mail-note.png", scale: 1.85, x: 46, y: 24, alt: "A support ticket, with a private note between two of the customer’s messages" },
      { picture: "ipad-mail-ticket.png", scale: 1.9, x: 47.3, y: 27, alt: "A message from outside the team, with what was found out about its sender" },
      { picture: "ipad-mail.png", scale: 2.16, x: 0, y: 8, alt: "The Inbox beside the mailboxes, folders and labels" },
      { picture: "iphone-mail.png", alt: "The Inbox on the iPhone, where one mail asks for a reply by a date" },
    ],
  },
  docs: {
    glyph: "file-text",
    tone: "docs",
    guide: "docs/using/docs/",
    wide: "ipad-docs-file.png",
    narrow: "iphone-docs.png",
    alt: "Docs, with a team’s folders and a file’s details",
    shots: [
      { picture: "iphone-docs.png", alt: "A document on the iPhone" },
      { picture: "ipad-docs-comments.png", scale: 1.13, x: 11, y: 3, alt: "A document with a comment and its reply in the margin" },
      { picture: "ipad-docs-folder.png", scale: 2, x: 0, y: 6, alt: "The folders of a space, with one open" },
      { picture: "ipad-docs-file.png", scale: 2, x: 50, y: 45, alt: "A file’s versions, and who has access to it" },
    ],
  },
  issues: {
    glyph: "bug",
    tone: "issues",
    guide: "docs/using/issues/",
    wide: "ipad-issues.png",
    narrow: "iphone-issue.png",
    alt: "Issues, with a bug open beside the list",
    shots: [
      { picture: "ipad-issues.png", scale: 2.05, x: 0, y: 11, alt: "The views, with two reports that need triage, and the open issues" },
      { picture: "ipad-issues-board.png", scale: 1.28, x: 21.4, y: 9, alt: "The board, with columns for open, in progress and fixed" },
      { picture: "ipad-mail-ticket.png", scale: 1.9, x: 47.3, y: 8, alt: "A customer’s ticket in Mail, linked to the issue it reports" },
      { picture: "iphone-issue.png", alt: "An issue on the iPhone, with its fields and its history" },
    ],
  },
  home: {
    glyph: "house",
    tone: "home",
    guide: "docs/using/home-and-search/",
    wide: "ipad-home.png",
    narrow: "iphone-home.png",
    alt: "Home, with what needs you today across the apps",
    shots: [
      { picture: "iphone-home.png", alt: "Home on the iPhone, with three things that need the person" },
      { picture: "ipad-home.png", scale: 1.28, x: 21.8, y: 34.5, alt: "Home’s lists: unread conversations, mail to answer, recent documents and starred items" },
      { picture: "ipad-search.png", scale: 1.28, x: 21.8, y: 3, alt: "Search, with what it found across the apps" },
    ],
  },
  admin: {
    glyph: "shield-check",
    tone: "admin",
    guide: "docs/administering/console/",
    wide: "ipad-admin-people.png",
    narrow: "iphone-admin.png",
    alt: "Admin, with the people of an organisation and one person’s account",
    shots: [
      { picture: "ipad-admin-people.png", scale: 2.1, x: 52.3, y: 50, alt: "One person’s device and account, with the buttons to help them recover, disable them or offboard them" },
      { picture: "ipad-admin-policies.png", scale: 1.28, x: 21.8, y: 5, alt: "The policies for devices, sharing and mail" },
      { picture: "ipad-admin-mailboxes.png", scale: 1.28, x: 21.8, y: 3, alt: "The shared mailboxes, with the group that answers one and its address" },
      { picture: "ipad-admin-audit.png", scale: 2.2, x: 21.8, y: 5, alt: "The audit log, whose chain was checked and is unbroken" },
      { picture: "iphone-admin.png", alt: "Admin on the iPhone, where Health has one thing to look at" },
    ],
  },
};

/** An app's own page: what it does best, with pictures, then all the rest, and the other apps. */
export function app({ site, to, entry, apps, wide, narrow, shots }) {
  const { glyph, tone, guide } = APP_PAGES[entry.slug];
  const features = entry.features.map((feature, i) => {
    const { picture: name, scale, x, y } = APP_PAGES[entry.slug].shots[i];
    const shot = scale
      ? `<a class="site-app-picture" href="${to(`pictures/${name}`)}" data-larger aria-label="See a larger picture: ${escape(shots[i].alt)}" style="--scale: ${scale}; --x: ${x}; --y: ${y}">${picture(shots[i])}<span class="site-larger">${icon("expand")}</span></a>`
      : `<div class="site-feature-phone">${picture(shots[i])}</div>`;
    return `<li class="site-feature">
        <div>
          <h2>${escape(feature.title)}</h2>
          <p>${escape(feature.text)}</p>
          ${feature.points.length > 0 ? `<ul class="site-points">${feature.points.map((point) => `<li>${icon("check")}<span>${escape(point)}</span></li>`).join("")}</ul>` : ""}
        </div>
        ${shot}
      </li>`;
  });
  const also = entry.also.items.map((item) => `<li><h3>${escape(item.title)}</h3><p>${escape(item.text)}</p></li>`);
  const others = apps
    .filter((other) => other !== entry)
    .map((other) => `<li><a href="${to(other.path)}"><span class="site-glyph" data-tone="${APP_PAGES[other.slug].tone}">${icon(APP_PAGES[other.slug].glyph)}</span>${escape(other.title)}</a></li>`);
  return `<main id="content">
  <section class="site-hero">
    <div class="site-hero-text">
      <p class="site-hero-app"><span class="site-glyph" data-tone="${tone}">${icon(glyph)}</span>${escape(entry.title)}</p>
      <h1 class="site-hero-title">${escape(entry.headline)}</h1>
      <p class="site-hero-lead">${escape(entry.lead)}</p>
      <div class="site-actions">
        <a class="site-button" data-variant="gold" href="${to("try/")}">Try a demo</a>
        <a class="site-button" data-variant="light" href="${to(guide)}">Read the guide</a>
      </div>
    </div>
    <div class="site-app-stage"><div class="site-tour-stage">${picture(wide, narrow, "eager")}</div></div>
  </section>
  <section class="site-section">
    <ul class="site-features">
      ${features.join("\n      ")}
    </ul>
  </section>
  <section class="site-section" data-band aria-labelledby="also">
    <h2 class="site-section-title" id="also">${escape(entry.also.title)}</h2>
    <ul class="site-also">
      ${also.join("\n      ")}
    </ul>
  </section>
  <section class="site-section" aria-labelledby="others">
    <h2 class="site-section-title" id="others">The rest of ${escape(site.name)}</h2>
    <ul class="site-others">
      ${others.join("\n      ")}
    </ul>
    <div class="site-actions">
      <a class="site-button" data-variant="primary" href="${to("docs/getting-started/installing/")}">Install ${escape(site.name)}</a>
      <a class="site-button" href="${to("try/")}">Try a demo</a>
    </div>
  </section>
  ${viewer(wide.src)}
</main>`;
}

function docsNav(sections, to, current) {
  const groups = sections
    .map(
      (section) => `<div class="site-docs-group">
      <h2 class="site-docs-group-title">${escape(section.title)}</h2>
      <ul class="site-docs-pages">
        ${section.pages.map((p) => `<li><a class="site-docs-page" href="${to(p.path)}"${p.path === current ? ' aria-current="page"' : ""}>${escape(p.title)}</a></li>`).join("\n        ")}
      </ul>
    </div>`,
    )
    .join("\n    ");
  return `<nav class="site-docs-nav" aria-label="Documentation">
    <div class="site-search" data-search data-root="${to("")}">
      <input class="site-input" type="search" placeholder="Search the documentation" aria-label="Search the documentation" autocomplete="off" spellcheck="false">
      <div class="site-search-results" role="region" aria-live="polite" aria-label="Search results" hidden></div>
    </div>
    <button class="site-docs-toggle" type="button" aria-expanded="true" hidden>${icon("menu")}All pages</button>
    <div class="site-docs-groups">
    ${groups}
    </div>
  </nav>`;
}

/** A page of the documentation: its sections down the side, the page, and what is on it. */
export function doc({ sections, to, section, entry, html, headings, previous, next }) {
  const toc =
    headings.length > 1
      ? `<nav class="site-toc" aria-label="On this page">
    <h2 class="site-docs-group-title">On this page</h2>
    <ul class="site-docs-pages">
      ${headings.map((h) => `<li><a class="site-docs-page" href="#${h.id}">${escape(h.text)}</a></li>`).join("\n      ")}
    </ul>
  </nav>`
      : `<div class="site-toc"></div>`;
  const pager = (p, label, isNext) => (p ? `<a class="site-pager-link"${isNext ? " data-next" : ""} href="${to(p.path)}"><span class="site-small">${label}</span>${escape(p.title)}</a>` : "<span></span>");
  return `<div class="site-docs">
  ${docsNav(sections, to, entry.path)}
  <main class="site-article" id="content" data-pagefind-body>
    <p class="site-crumb" data-pagefind-ignore>${escape(section.title)}</p>
    <h1 class="site-article-title">${escape(entry.title)}</h1>
    ${entry.lead ? `<p class="site-lead">${escape(entry.lead)}</p>` : ""}
    ${html}
    <div class="site-pager" data-pagefind-ignore>
      ${pager(previous, "Previous", false)}
      ${pager(next, "Next", true)}
    </div>
  </main>
  ${toc}
</div>`;
}

/** The documentation's first page: every section and its pages. */
export function docsIndex({ site, sections, to }) {
  return `<div class="site-docs">
  ${docsNav(sections, to, "docs/")}
  <main class="site-article" id="content">
    <h1 class="site-article-title">Documentation</h1>
    <p class="site-lead">How to install ${escape(site.name)}, run it, administer your organisation and use the apps.</p>
    ${sections
      .map(
        (section) => `<h2 id="${section.slug}">${escape(section.title)}</h2>
    <ul class="site-contents">
      ${section.pages.map((p) => `<li><a href="${to(p.path)}">${escape(p.title)}</a>${p.lead ? `<span class="site-small">${escape(p.lead)}</span>` : ""}</li>`).join("\n      ")}
    </ul>`,
      )
      .join("\n    ")}
  </main>
  <div class="site-toc"></div>
</div>`;
}

/** Every release, the newest first. */
export function releasesIndex({ site, to, releases }) {
  return `<main class="site-plain" id="content">
  <h1 class="site-article-title">Releases</h1>
  <p class="site-lead">Each version of ${escape(site.name)}: the server and the apps that work with it. A server tells its Owners and Admins when a new one is ready.</p>
  <ul class="site-releases">
    ${releases.map((r) => `<li><a class="site-release" href="${to(r.path)}"><strong>${escape(r.title)}</strong><span>${escape(r.summary)}</span></a></li>`).join("\n    ")}
  </ul>
  <p class="site-small">To install a release, see <a href="${to("docs/running/upgrading/")}">Upgrading</a>.</p>
</main>`;
}

/** One release's notes. */
export function release({ to, entry, html }) {
  const apps = entry.apps ? `<p class="site-small">Works with the apps from version ${escape(entry.apps)}.</p>` : "";
  return `<main class="site-plain site-article" id="content">
  <p class="site-crumb"><a href="${to("releases/")}">Releases</a></p>
  <h1 class="site-article-title">${escape(entry.title)}</h1>
  ${apps}
  ${html}
</main>`;
}

/** What a question may be about, as the form's service reads each (crates/scribant-help). */
const ABOUT = [
  ["installing", "Installing"],
  ["running", "Running a server"],
  ["administering", "Administering an organisation"],
  ["using", "Using the apps"],
  ["other", "Something else"],
];

/**
 * What the form says while it sends, and for each reason the service gives when it does not
 * send (crates/scribant-help): the page's script shows the sentence for the reason.
 */
const HELP_WORDS = {
  sending: "Sending your question…",
  missing: "Fill in each field. Only the version and the file are optional.",
  too_long: "That field is too long. Make it shorter, then send the question again.",
  too_short: "Write a little more. Tell us what you did, and what happened.",
  email: "The email address is not complete. Correct it, then send the question again.",
  links: "The question has more than two links. Remove some of them, then send the question again.",
  file_size: "The file is too large. Attach a file of 10 MB or less.",
  file_kind: "Attach a picture or a text file. We cannot take other files here.",
  too_often: "Too many questions came from your network. Try again in one hour.",
  later: "The question was not sent, because our mail server did not answer. Try again in a few minutes.",
  network: "The question was not sent. Make sure that you are online, then send it again.",
  other: "The question was not sent. Load this page again, then send it again.",
};

/**
 * The Help page: the form, and beside it what to do before asking and what helps us answer. The form posts to
 * the service at `site.form` (decision 0194), which sends the question to our support
 * mailbox as mail.
 */
export function help({ site, to }) {
  const name = escape(site.name);
  const field = (id, label, control, hint = "") =>
    `<div class="site-field"><label for="help-${id}">${label}${hint ? ` <span class="site-field-hint">${hint}</span>` : ""}</label>${control}</div>`;
  return `<div class="site-help">
  <main class="site-help-main" id="content">
    <h1 class="site-article-title" tabindex="-1">Ask a question</h1>
    <p class="site-lead">Installing, running or using ${name}: ask anything. A person reads every question and answers by email.</p>
    <form class="site-form" data-help-form data-endpoint="${escape(site.form)}" novalidate>
      <div class="site-form-row">
        ${field("name", "Your name", `<input class="site-input" id="help-name" name="name" type="text" autocomplete="name" maxlength="100" required>`)}
        ${field("email", "Your email", `<input class="site-input" id="help-email" name="email" type="email" autocomplete="email" maxlength="254" required>`)}
      </div>
      <div class="site-form-row">
        ${field("about", "It is about", `<span class="site-select"><select class="site-input" id="help-about" name="about" required>
          <option value="" selected disabled>Choose one</option>
          ${ABOUT.map(([value, words]) => `<option value="${value}">${words}</option>`).join("\n          ")}
        </select></span>`)}
        ${field("version", "Your server’s version", `<input class="site-input" id="help-version" name="version" type="text" autocomplete="off" maxlength="40" placeholder="${escape(site.version ?? "")}">`, "(optional)")}
      </div>
      ${field("message", "Your question", `<textarea class="site-input" id="help-message" name="message" rows="8" minlength="10" maxlength="5000" required></textarea>`)}
      ${field("file", "Attach a file", `<input class="site-input" id="help-file" name="file" type="file" accept="image/png,image/jpeg,image/gif,image/webp,image/heic,text/plain,.log,.txt">`, "(optional: a screenshot, or the server’s log)")}
      <div class="site-form-trap" aria-hidden="true">
        <label for="help-website">Leave this field empty</label>
        <input id="help-website" name="website" type="text" tabindex="-1" autocomplete="off">
      </div>
      <noscript><p class="site-form-status" data-tone="warning">This form needs JavaScript. Turn it on for this site, then load the page again.</p></noscript>
      <p class="site-form-status" data-status role="alert" hidden></p>
      <div class="site-actions">
        <button class="site-button" data-variant="primary" type="submit" disabled>Send the question</button>
      </div>
      <p class="site-small">We use your email only to answer you. See <a href="${to("privacy/")}">Privacy</a>.</p>
    </form>
    <div class="site-form-sent" data-sent hidden>
      <h2 tabindex="-1">Your question was sent</h2>
      <p>We answer by email, at <strong data-sent-email></strong>. If you do not see our answer, look in your junk mail.</p>
      <p><a href="${to("help/")}">Ask another question</a></p>
    </div>
    <script type="application/json" id="help-words">${JSON.stringify(HELP_WORDS).replaceAll("<", "\\u003c")}</script>
  </main>
  <aside class="site-help-aside" aria-label="Before you ask">
    <h2 class="site-docs-group-title">Before you ask</h2>
    <div class="site-search" data-search data-root="${to("")}">
      <input class="site-input" type="search" placeholder="Search the documentation" aria-label="Search the documentation" autocomplete="off" spellcheck="false">
      <div class="site-search-results" role="region" aria-live="polite" aria-label="Search results" hidden></div>
    </div>
    <p class="site-small">Many questions are answered in <a href="${to("docs/running/troubleshooting/")}">When something goes wrong</a>.</p>
    <h2 class="site-docs-group-title">What helps us answer</h2>
    <ul class="site-help-list">
      <li>What you did, what you expected, and what happened instead.</li>
      <li>The server’s version, from Admin, Health, or <code>docker compose exec scribant scribant-server --version</code>.</li>
      <li>The last lines of the server’s log: <code>docker compose logs --tail 200 scribant</code>.</li>
      <li>Never your master key’s passphrase, or an enrolment code.</li>
    </ul>
    <h2 class="site-docs-group-title">Found a security problem?</h2>
    <p class="site-small">Report it privately, through the repository’s <a href="${escape(site.source)}/security">security page</a>, not this form.</p>
  </aside>
</div>`;
}

/**
 * What the Try page says when it cannot give a demo, for each reason the demo servers' desk
 * gives (crates/scribant-demo). TIME is when the next is likely to be free.
 */
const DEMO_WORDS = {
  starting: "Starting your demo…",
  full: "Every demo is in use right now. The next one is free TIME.",
  enough: "You’ve started a few demos already. Finish with one of those, or try again in an hour.",
  failed: "That demo didn’t start. Please try again in a minute.",
  network: "We couldn’t reach the demo servers. Check that you’re online, then try again.",
  ended: "Your demo has ended, and everything in it is deleted.",
  ends: "It ends TIME.",
  today: "today at TIME",
  tomorrow: "tomorrow at TIME",
  about: "about TIME",
  confirm: "Delete this demo, with everything you’ve put in it?",
};

/**
 * The Try page (decision 0198): someone starts a demo, a server of their own for a day, and
 * is given what the app joins it with. The page's script asks the service at `site.demo`.
 */
export function demo({ site, to, shot }) {
  const name = escape(site.name);
  const get = `<p class="site-small">You need the app first: <a href="${escape(site.mac)}">for the Mac</a>, or <a href="${escape(site.testflight)}">for iPhone and iPad</a> through TestFlight.</p>`;
  return `<div class="site-help" data-demo data-endpoint="${escape(site.demo)}">
  <main class="site-help-main" id="content">
    <div class="site-try" data-demo-start>
      <h1 class="site-article-title">Try ${name}</h1>
      <p class="site-lead">Get a server of your own for a day, already full of a team’s work. There’s nothing to install except the app, and nothing to sign up for.</p>
      <noscript><p class="site-form-status" data-tone="warning">This page needs JavaScript. Turn it on for this site, then load the page again.</p></noscript>
      <p class="site-form-status" data-demo-status role="status" hidden></p>
      <div class="site-actions"><button class="site-button" data-variant="primary" type="button" data-demo-button disabled>Start a demo</button></div>
      ${get}
      <div class="site-try-shot">${picture(shot)}</div>
    </div>
    <div class="site-try" data-demo-ready hidden>
      <h1 class="site-article-title" tabindex="-1">Your demo is ready</h1>
      <p class="site-try-ends">${icon("info")}<span data-demo-ends></span></p>
      <div class="site-try-card">
        <div class="site-try-ways">
          <div class="site-try-way">
            <h2>On this device</h2>
            <p>Opens the app, which asks you to join Foundation Inc.</p>
            <a class="site-button" data-variant="primary" data-demo-link href="${to("try/")}">Open in ${name}</a>
          </div>
          <div class="site-try-way site-try-scan">
            <svg class="site-try-qr" role="img" aria-label="The demo’s QR code" shape-rendering="crispEdges" data-demo-qr><path fill="currentColor" d=""/></svg>
            <p class="site-small">Or scan it with an iPhone or iPad</p>
          </div>
        </div>
        ${get}
      </div>
      <details open>
        <summary>Type it in yourself</summary>
        <dl class="site-try-details"><dt>Address</dt><dd data-demo-address></dd><dt>Code</dt><dd data-demo-code></dd></dl>
      </details>
      <p class="site-small">The code works for one device. To add another, open Settings in the app, then Devices, and choose Add a Device.</p>
      <p class="site-small">Finished already? <button class="site-link-button" type="button" data-demo-end>Delete this demo now</button></p>
    </div>
    <script type="application/json" id="demo-words">${JSON.stringify(DEMO_WORDS).replaceAll("<", "\\u003c")}</script>
  </main>
  <aside class="site-help-aside" aria-label="About the demo">
    <h2 class="site-docs-group-title">What’s in it</h2>
    <p class="site-small">Three months of work by a made-up company called Foundation Inc. You’re Ada, who owns the place, so you can open Admin too.</p>
    <h2 class="site-docs-group-title">What’s different</h2>
    <ul class="site-help-list">
      <li>Mail stays inside the demo. Nothing you send reaches a real address.</li>
      <li>Notifications don’t arrive while the app is closed.</li>
      <li>Everyone else in it is made up, so nobody will write back.</li>
    </ul>
    <h2 class="site-docs-group-title">What happens to it</h2>
    <p class="site-small">Nobody else can get into your demo. We delete it after 24 hours with everything you put in it. We don’t ask who you are. See <a href="${to("privacy/")}">Privacy</a>.</p>
  </aside>
</div>`;
}

/** A page of words that stands alone, such as Privacy. */
export function plain({ entry, html }) {
  return `<main class="site-plain site-article" id="content">
  <h1 class="site-article-title">${escape(entry.title)}</h1>
  ${entry.lead ? `<p class="site-lead">${escape(entry.lead)}</p>` : ""}
  ${html}
</main>`;
}

/** The page for an address the site does not have. */
export function missing({ to }) {
  return `<main class="site-plain site-article" id="content">
  <h1 class="site-article-title">This page does not exist</h1>
  <p class="site-lead">The address is wrong, or the page moved.</p>
  <p><a href="${to("docs/")}">Go to the documentation</a>, or <a href="${to("")}">go to the home page</a>.</p>
</main>`;
}
