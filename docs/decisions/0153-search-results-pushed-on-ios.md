# 0153: A search result on iOS is pushed over the results

- **Date:** 2026-12-03
- **Status:** Decided. Aaron asked for a way back to the results from a result he opened (2026-12-03). Claude chose how to build it, which Aaron delegates.
- **Spec sections:** 9.2
- **Plan:** phase-3-plan.md, step 13
- **Builds on:** [0127](0127-ios-navigation-stack.md), [0128](0128-ios-split-view.md), [0151](0151-attachments-on-ios.md), [0152](0152-search-and-home-on-ios.md)

## Question

On iOS a result opened from Search went to the tab of the app that shows it. There, the bar's back button went up that app's own places, to a mailbox or a list, and the results were gone. Aaron had to search again. How does a person get back to the results?

## Decision

**A result that is one thing to read is pushed over Search's results, in Search's stack.** That covers a message, a mail, an issue or a comment on one, a document and a file. Its screens are those of the app that shows it, from the first screen of the task: the conversation, the mail, the issue, the document. They keep their bar's items and their "…". The bar's back button returns to the results, and from there to the search. This is how iOS's own Mail and Files show what a search found.

- **The app does the showing.** Search lends the app a place over its results. The app opens the result as it always does, and its tab is not brought forward. Going back from the result leaves the app where the person last left it, at its list.
- **A place opens in its tab.** A mailbox, a folder, a list or a milestone is somewhere to browse, not something to read. It opens in its app's tab, as before. A space still narrows the search to what is in it.
- **Two columns.** Search's location carries the result's app and that app's location, so the other page shows the result too (0128). It stands beside the search, over the results.
- **A new search starts clean.** A search from Go To, a saved search, or a space's search takes away a result left over the results.

The Mac is unchanged: a result opens in its app, which comes to the front.

## Why

- **iOS's own way.** In Mail and Files a result is pushed over the results, and Back returns to them. A search is often read through, one result after another.
- **One app shows each thing.** The app shows the result with the same screens, menus and sheets it uses in its own tab, as Docs' viewer does for attachments (0151). Search keeps no second copy of any of them.

## Consequences

- `resultOver` in the app pushes the result's levels over Search's, and keeps both in the location. Its tests check:
  - that the result stands over the results;
  - that going back returns to the results and leaves the app at its list;
  - that going back within the result is the app's own;
  - that the other page follows.
- The detail page's request to open something says whether it came from Search, so the main page lends the app, not its tab.
- The simulator test opens an issue from the results, checks that Issues' tab stays where it was, and goes back to the results.
