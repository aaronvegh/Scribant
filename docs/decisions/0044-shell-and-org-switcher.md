# 0044: The app's shell, the org switcher, org colours and refused changes

- **Date:** 2026-11-15
- **Status:** Decided. Aaron chose the org colour, the switcher's layout and where refused changes go; the rest are Claude's technical choices. The refused changes' banner and sheet were removed by [0148](0148-refused-changes-are-undone.md).
- **Spec sections:** 9.4, 9.6, 5.7

## Question

The second piece of Phase 1 step 12 puts the app in the shell of spec 9.6 and holds several org accounts with the org switcher of spec 9.4. Aaron had already decided that until Chat arrives (step 13) the shell is empty and says that no apps are installed yet. The spec does not say:

- where an org's colour comes from ("every item carries its org's badge and colour");
- what the switcher under the avatar holds;
- where the user deals with changes the server refused, once the Phase 0 skeleton screen that listed them is gone;
- what the Ask box does before the quick switcher is built (step 17).

## Decision

### An org's colour comes from its key

**Aaron:** derived from the org. The colour is one of the eight glyph colours, picked by the first 32 bits of the fingerprint of the org's signing key, modulo eight (`orgColor` in `@coldline/ui`). The key is pinned at enrolment (spec 5.3), so the colour is the same on every device of every member, and nothing has to be set or synced. Two orgs can share a colour. Their names, and the org badge, still tell them apart.

The core now gives each account's `orgFingerprint`, and the user's name (`userName`) as the directory gives it. Both are kept in the account's record, as the org's name already was, so that listing accounts does not read the directory. A new directory that changes either raises `Change::Account`, so the switcher follows.

### The switcher is a menu under the avatar

**Aaron:** a plain menu.

- The avatar shows the person's initials on the current org's colour. Before the directory has arrived it shows the org's name.
- At the top of the menu are the person's name and the current org, with how the org is doing.
- Next is each org with its colour, its name and one line of status, with the current one checked. The status gives the connection if it is not live, then any refused changes, then the changes waiting to send, then "Up to date".
- Last come "Connect now" (only while the org is offline), "Add organisation…", which opens enrolment in a sheet, and "Remove ‹org› from this Mac…", which asks first.
- The account last shown is remembered on the device, and shown at the next launch.
- Removing an org deletes its data and key on this Mac, as before (spec 5.11). The device stays enrolled until the user or an admin revokes it, and the dialog says so.

The switcher is the bar's on the Mac and iPad. The iPhone bar (spec 9.6) has no avatar. Where the switcher goes on the iPhone is decided with the iOS UI in Phase 3.

### Refused changes: a banner, and a sheet to review them

**Aaron:** a banner and a sheet. A banner under the bar says how many changes were refused, and that the person's other changes are still being sent. **Review** opens a sheet listing each refused change: what it did to what (for example "Changing Roadmap"), why it was refused, and **Keep mine** (for a conflict) or **Discard**. The banner reads the outbox through a live query (decision 0043), so it goes when the last one is dealt with. Apps reuse the sheet when they show refused changes of their own.

The shell gained a `notices` slot for these banners. A device signed out by its admin is shown there too.

### The Ask box waits for the quick switcher

The Ask box and ⌘K open the assistant and jump-to-anything (spec 8.9). The quick switcher's UI is built in step 17, and the assistant is built later. A button that opens nothing would be a stub, so `onAsk` is optional in the shell. The app leaves it out, and the bar shows no Ask box, until step 17 gives it something to open. The + menu is there, and says that no apps are installed yet.

### The app is built from the component library

The Phase 0 skeleton (the list of spaces and the outbox panel) is gone. Spaces come back with Chat in step 13. The first-run enrolment and the "Add organisation" sheet are built from `@coldline/ui` (text fields, checkbox, buttons, sheet and dialog). The app's CSS reads every value from the tokens.

## Consequences

- Steps 13 on put their apps in `APPS`. The shell, switcher and notices around them are done.
- Home and notifications across orgs (step 17) label items with `orgColor` and the org's name, as the switcher does.
- The strings here are English in the code until the next piece of step 12 moves every string to Fluent.
