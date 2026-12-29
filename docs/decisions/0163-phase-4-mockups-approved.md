# 0163: The Phase 4 mockups: the console, the installer and the website

- **Date:** 2026-12-04
- **Status:** Decided by Aaron: he approved the three mockups, agreed to an installer that is given Docker's socket, and approved the website as close enough for now. Claude decided their details, as drawn.
- **Spec sections:** 6.9, 10.1
- **Builds on:** [0093](0093-phase-2-scope.md), [0159](0159-polish-and-self-hosting-before-outside-teams.md), [0161](0161-an-earlier-name.md), [0162](0162-phase-4-plan-approved.md)

## Question

Phase 4's step 2 draws the screens of the admin console, setting up a new server, and the website, for Aaron to approve before the steps that build them (6, 10 and 11). Each is a set of Storybook stories made from the real shell and first drafts of real components (0093). The images are in `docs/design/`.

## Decision

**The admin console** (step 10) is an app of its own in the bar, **Admin**, shown only to Owners, Admins and Auditors.
- **Layout:** it is laid out as Issues is. Its areas run down the side in two groups: Organisation (People, Devices, Spaces, Policies, Mail domains) and Oversight (Audit, Emergency access, Health). An area's list sits in the middle, and the chosen item is on the right. Policies and Health are one page each. On the iPhone the three panes are screens, each over the one before.
- **Counts:** an area shows a count of what waits in it: a device to approve, a domain failing, a request, or a check needing someone.
- **Auditors** see Audit alone.
- **Content stays hidden:** an Admin sees a space's names, sizes and activity, never what is in it. Quarantined mail appears as a count for each mailbox, never as the mail itself.
- **Policies:** the page lists the 10.2 policies of features that exist. A value less safe than its default is flagged, and a policy changed from its default says who changed it and when.
- **Health** shows the checks that need someone first: the version and a waiting upgrade, backups, jobs with Run again, the search index, storage, and when the newest TestFlight build expires (0162).
- **Getting started** is an area a new org's first Owner sees first. It lists:
  - the server running and the Owner joined, both already done;
  - backups, the Owner's phone, inviting the team, a mail domain (optional) and the policies, each with a button to its place.

  Any Owner or Admin may hide it.

**Setting up a server** (step 6) is one command, run in an empty directory:

```sh
docker run --rm -it -v "$PWD:/install" -v /var/run/docker.sock:/var/run/docker.sock <image> install
```

- **Five questions:** the server's address, checked in DNS; its certificate (Let's Encrypt on 443, Let's Encrypt behind another web server, or the team's own); where files are kept; the org's name and the Owner's; and the master key's passphrase. The installer makes the passphrase, shows it once, and asks for its last word back.
- **Then it runs everything:** it writes the settings, starts the server through Docker's socket, gets the certificate and creates the org. It ends with the first Owner's code as a QR code and a `scribant://enrol` link (0161), with the org key's fingerprint. The Owner joins from the app, and the console opens on Getting started.
- **Without the socket:** an admin who would rather not give the installer Docker's socket leaves it out. The installer then writes the files and stops, and they run `docker compose up -d`. The documentation says so.

**The website** (step 11), at scribant.app, has a home page, the documentation and a help form.
- **Its look** is the brand's, the same whatever the app's theme: the sash's colours, Space Grotesk and the wordmark. The colours and typefaces are tokens, `brand*` in `@coldline/tokens`, the same in every theme.
- **Its words** are the site's, not the app's, so they are not in Fluent.
- **It shows the app** through the stories' own screenshots, so it never shows an old screen.
- **The help form** asks for a name, an email address, what the question is about, the server's version, the question and a file. The question arrives as a ticket in help@ (0162), and is answered by email. Security problems are reported privately, not through the form.
- **What is drawn now** is the home page, the "Installing Scribant" page and the help form, light only. A dark look can come when step 11 builds it.

## Why

- **An app of its own** keeps the console where Owners already look, the app bar. People who are not Owners, Admins or Auditors never see it.
- **One command** is what step 6 asks for: no file edited by hand. The socket lets the installer finish the job. The way without it is there for the admin who will not give it out.
- **Getting started** turns what a new Owner should do next into a list in the product itself, so the newcomer of the gate trial is not left with a running server and no next step.

## Consequences

- Spec 6.9 and 10.1 note the installer and the console.
- `docs/design/README.md` lists the approved screenshots, and the Phase 4 plan ticks step 2.
