# 0193: The website: Markdown pages, a build of our own, pictures from the apps' walks

- **Date:** 2026-12-25
- **Status:** Decided by Claude, as the Phase 4 plan's table sets out for step 11. The look is the mockups Aaron approved on 2026-12-04.
- **Spec sections:** 10.5
- **Builds on:** [0071](0071-fixture-org.md), [0161](0161-an-earlier-name.md), [0162](0162-phase-4-plan-approved.md), [0175](0175-code-names.md), [0191](0191-releases.md)

## Question

Step 11 of Phase 4: the public website, built from the repository by CI and published on each release. What builds it, where is it served, and how does it show the apps without showing an old screen?

## Decision

**The pages are Markdown** in `website/content/docs`, one file a page, with the list of pages and their order in `nav.json`. Each release's page is its notes in `docs/releases` (0191), read by the feed's own reader.

**The build is a script of ours**, `website/build.mjs`, on two dependencies: `marked` for Markdown and `pagefind` for the search, both MIT. It writes static files: no server renders a page, and the search runs in the reader's browser on an index built with the site.

The generators looked at each failed a rule of ours. Eleventy brings `markdown-it`, whose `argparse` is under the Python licence, which `deny.toml` does not allow. Astro brings image libraries under the LGPL. Hugo and Zola are binaries that every runner and every developer would install, and Zola's licence is not on the list. What the site needs is small: front matter, headings with ids, notes, figures and a checked link.

**The build refuses** what would publish a broken site: a link or a `#part` that leads nowhere, a picture that is missing or that no page shows, a page that `nav.json` does not name, a word of the site's that is not set, and the product's name written in a page.

**The name is in `website/site.json` alone** (0175), with the site's address, the images' name and the apps' addresses. A page writes `{{name}}`. A release's notes keep the name they were published with.

**The look** began as the approved mockups', and is in `website/assets/site.css`, with the brand's colours in `website/lib/brand.mjs` and its typefaces from `@scribant/tokens`. The site has one look, the brand's, by day and by night: it follows the reader's system, and a button in the header changes it (Aaron, 2026-12-27; the first site had no dark mode). It loads nothing from another site: its typefaces are the tokens' own files.

**Every address is written from the page it is on,** so the built site works at any address and from a folder.

**Pictures of the apps** are in `website/pictures`, named for the device they were taken on. `website/pictures.sh` takes them from the apps themselves, in the simulator, by `apps/ios/walk.sh` from the steps beside them: on an iPhone, and on an iPad on its side, whose layout is the Mac's, each by day and by night. Their org is the small fixture org, joined as its Owner, so that Admin is in them; the large one holds what we typed while trying the app. The plan had the pictures come from the stories, which draw the earlier app. Cutting a release takes them again, so that no page shows an old screen.

The Mac app's own windows are not pictured. An app can draw its own window into a picture without the screen being recorded, but a window's sidebar came out blank both ways that were tried. It waits for a way that works.

**CI** builds and checks the site in the TypeScript job, whenever `website/` or a release's notes change.

**It is served where the feed is** (0191): the folder `scribant.app` serves, which the release's workflow reaches over SFTP by an account that reaches nothing else. That folder is served by a web server of its own. Nothing anonymous reaches our instance, whose perimeter stays closed (spec 2).

## Not decided here

The help form and the service that receives it, and the step that puts the built site in the folder on each release, come with the help form's own record.
