# 0156: A document's bar where it is narrow

- **Date:** 2026-12-03
- **Status:** Decided by Aaron (2026-12-03), from the accessibility pass.
- **Spec sections:** 9.2
- **Plan:** phase-3-plan.md, step 14
- **Builds on:** [0130](0130-ios-documents.md), [0155](0155-large-text-and-the-accessibility-audit.md)

## Question

0130 put a document's Share, Comments, Versions and Details in the system's bar, with Close at its start and a "…" menu at its end. On the iPhone the bar has no room for all of them and the title. The system shortened the title to its first letter ("U…"). The accessibility audit of 0155 found it. VoiceOver reads the whole title, but a sighted person cannot see which document is open. What gives way?

## Decision

**Where the bar is narrow, Versions and Details go in the document's "…" menu.** They are the first items of the menu, before Suggest Changes. Close, Share and Comments stay in the bar. The title then has room.

- "Narrow" is the system's compact horizontal size class. iOS's shell tells the page this with its surroundings. This is the iPhone, and an iPad window that is narrow in Split View or Slide Over.
- Where the bar is regular, as on the iPad and the Mac's own header, nothing changes.
- Share and Comments stay: Share stays in the bar in Apple's own apps, and comments are what people use most while they read a document.

## Consequences

- The menu has two more items on the iPhone. Each keeps its words and its action.
- Spec 9.2 records the change beside 0130's sentence.
