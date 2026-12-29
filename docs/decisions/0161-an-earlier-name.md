# 0161: The product is renamed, to a name since dropped

- **Date:** 2026-12-04
- **Status:** Decided by Aaron. The name was replaced by Scribant ([0195](0195-the-name-scribant.md)), and this record was cut down to what still holds ([0196](0196-one-name-everywhere.md)).
- **Spec sections:** About this document, 9.6, 11
- **Builds on:** [0024](0024-contribution-terms.md), [0159](0159-polish-and-self-hosting-before-outside-teams.md)

## Decision

- **Coldline is no longer the product's name.** Phase 4 makes the product public for the first time (0159), and changing the name costs least before that.
- **The rename came in two stages:** first everything a person reads, then the code ([0164](0164-renaming-the-code.md)), with a way for a running server to move across.
- **Some names never change**, since data already stored or signed depends on them. They are identifiers, not words a person reads:
  - the context strings in signatures, key derivation and sealing (`coldline-sign-in-v1`, `coldline-blob-v1` and the rest);
  - stored names, such as the annotation kind `coldline.notification` and the link scheme `coldline:` in rich text;
  - the bundle identifier `com.innoveghtive.Coldline`, with its keychain groups.

  Changing the bundle identifier would sign every device out and need a new App Store record. Changing the others would make existing data unreadable.
- **An enrolment link's scheme is not one of them.** A link works once and for at most 72 hours, so none outlives a release, and it carries the product's name.

## Consequences

- Our instance keeps its address, `our-instance.example`, until Aaron chooses another. The address is not part of the brand.
- Sparkle updates a Mac app where it is, so an app keeps the file name it was installed with until it is installed again. Everything inside it says the new name.
