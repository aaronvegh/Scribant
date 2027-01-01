# The website

The public website (Phase 4 step 11, [decision 0193](../docs/decisions/0193-the-website.md)): the home page, the documentation and each release's notes. It is built into static files, which are served as they are.

```sh
pnpm install
node website/build.mjs      # build and check the site into website/dist
node website/serve.mjs      # read it at http://127.0.0.1:4173/
pnpm --filter @scribant/website test
```

The build stops, saying why, for a link or a `#part` that leads nowhere, a missing picture, a page that the list of pages does not name, a word that `site.json` does not have, and the product's name written in a page.

## Where things are

| Path | What it is |
| --- | --- |
| `site.json` | The product's name, the site's address, the images' name, where the apps are, and where the help form posts. The name is written here alone (decision 0175). `published` says whether a release puts the site on the server (`scripts/release/publish-site.sh`). Between releases, `gh workflow run Website` publishes what `main` has; run it only when no page tells of something not released yet |
| `content/home.md` | The home page's words: the headline, the six apps, the three reasons, what is coming and the three steps. They are written as a person talks, not by the rules below |
| `content/apps/<app>.md` | Each app's own page, at `/apps/<app>/`: what it does best, then everything else. Written as the home page is, and each thing it says is true of the app today. `lib/templates.mjs` has the pictures (`APP_PAGES`) |
| `content/docs/nav.json` | The documentation's sections and their pages, in order |
| `content/docs/<section>/<page>.md` | A page |
| `pictures/` | Pictures of the apps, and the steps that take them |
| `pictures.sh` | Takes the pictures again, from the apps in the simulator |
| `content/pages/<page>.md` | A page that stands alone, at `/<page>/`: Privacy |
| `lib/brand.mjs` | The colours, by day and by night, and the typefaces |
| `assets/site.css`, `assets/site.js` | The look, and the search and the narrow window's list of pages |
| `assets/theme.js` | Day or night: the reader's system decides until they press the button in the header |
| `assets/home.js` | The home page's tour of the apps, and the larger view of a picture. `lib/templates.mjs` names the pictures of both (`TOUR`, `APPS`) |
| `assets/help.js`, `lib/templates.mjs` | The Help page's form, and its words. It posts to the service that `site.json` names as `form` ([decision 0194](../docs/decisions/0194-the-help-form.md), `crates/scribant-help`) |
| `assets/try.js`, `lib/templates.mjs` | The Try page, and its words. It asks the service that `site.json` names as `demo` for a demo ([decision 0198](../docs/decisions/0198-demo-servers.md), `crates/scribant-demo`) |
| `lib/` | The build's parts, with their tests |
| `../docs/releases/` | Each release's notes, which are its page (decision 0191) |

## Writing a page

A page begins with its title and one or two sentences that say what it is:

```markdown
---
title: Upgrading
lead: The server tells you when a new version is ready. One command installs it.
---

## How you learn of a new version
```

- Write `{{name}}` for the product's name. The other words are `{{domain}}`, `{{image}}`, `{{source}}`, `{{mac}}`, `{{testflight}}` and `{{version}}`.
- A link to another page is written from the site's root: `[Upgrading](/docs/running/upgrading/#install-the-new-version)`.
- A note is a quotation that begins `> [!NOTE]`, `> [!TIP]` or `> [!WARNING]`.
- A picture goes alone in a paragraph, with what it shows as its words and its caption in quotation marks: `![The installer, finished.](terminal-ready.png "The installer, finished")`.
- Add the page to `nav.json`.

## How the pages are written

For readers whose first language is not English, by the rules of Simplified Technical English:

- An instruction is one sentence of at most 20 words, as a command: "Click **Save**." A condition comes first: "If the port is blocked, ask your hosting company."
- A sentence that explains has at most 25 words and one fact.
- One thing has one name. The app's own words are used for what the app shows, in bold: **Admin**, **Back Up Now**.
- No "should", "may" or "might": "must" for what is needed, "can" for what is possible.
- Say only what the product does today.
