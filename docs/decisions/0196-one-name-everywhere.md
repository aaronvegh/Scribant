# 0196: One name everywhere, and scribant.app

- **Date:** 2026-12-27
- **Status:** Decided by Aaron: nothing keeps the product's earlier name, and the public address is scribant.app. How it is done is Claude's.
- **Spec sections:** About this document, 6.1, 6.9, 10.5
- **Changes:** [0175](0175-code-names.md), [0195](0195-the-name-scribant.md)
- **Builds on:** [0164](0164-renaming-the-code.md)

## Question

0195 changed what a person reads and left the code's names, among them the server's command, its image, its settings and its backups. A person who runs a server types those. The repository will be public, and then its code is read too. What says Scribant?

## Decision

- **Everything does:** the crates and packages, the command (`scribant`), the images (`scribant-server`, `scribant-converter`), the settings (`SCRIBANT_*`), the paths, the Compose service and project, the database and its role, the backups (`scribant-backup-<time>`), the enrolment link (`scribant://`), the repository, and the records and mockups in it. The earlier name is left nowhere, and `scripts/old-name.mjs` fails on it.
- **Stored and signed identifiers stay,** as 0164 lists them. They say `coldline`, from before that name, and no person reads them.
- **The public address is scribant.app:** the website, the releases feed and the help form. `scribant.ca` leads to it.
- **A backup is known by its shape,** `<a name>-backup-<time>`, so one made under an earlier name is still restored, without the code naming it.
- **A running install moves** with `deploy/move-install`, which copies it into a new one beside it and never changes the old. It reads the earlier name from the old install. The package test moves an install made with the last image under that name.

## Consequences

- Our instance is the only install there is, so nothing reads both names for others' sake. Once it has moved, `move-install`, its test and the image's name in `image.yml`, the one place that still has the earlier name, are removed.
- The records were changed to say Scribant, those from before the name too. Git's history keeps what was written.
- Mockups and pictures that showed the earlier name were taken again or removed.
