# 0152: Search and Home on iOS

- **Date:** 2026-12-02
- **Status:** Decided. The two screens are 0139's, from the mockups Aaron approved. Claude chose when the results are shown, which Aaron delegates.
- **Spec sections:** 8.6, 9.2
- **Plan:** phase-3-plan.md, step 13
- **Builds on:** [0078](0078-search-notifications-and-home.md), [0128](0128-ios-split-view.md), [0135](0135-go-to-in-the-system-search-field.md), [0139](0139-the-other-apps-under-touch.md), [0144](0144-push-in-the-app.md)

## Question

Decision 0139 gives Search two screens in iOS's stack: what is searched for, and the results pushed over it. Until now the app gave Search one screen, the results, with no field, so a search opened from Go To could not be changed. When are the results pushed, and what does Home still need for step 13?

## Decision

### Search

- **The first screen is the search:** the field, the filters, and the saved and recent searches, as the Mac's sidebar.
- **The results are pushed over it** when the person asks for them:
  - Return in the field;
  - a saved or a recent search chosen;
  - Go To's search of everything, or Open Search with words (0135), and a space's Search from Chat.

  The results are titled with the words, in quotation marks, or "Results" for a search of filters only. The bar's back button returns to the search, where the field still holds the words.
- **Typing does not push the results** in one column. Each letter would push a screen.
- **In two columns the results stand beside the search** and follow the field as the person types, as on the Mac. Once shown, they stay pushed if the room goes to one column, as when the iPhone Duo is closed.
- **The location carries the search** (0128): the words, the filters and the order, and whether the results are shown. So the other page of two columns shows the same results. A location from the other page is read field by field, and anything else in it is ignored.
- **Return submits the search's form,** not the field's own Enter. iOS's keyboard sends Return while it is still composing a word, as a key the field does not take. A form is submitted by Return in every case, and iOS then labels the key Search.
- **The field takes the keyboard** when the search is the screen in front. Under results opened from Go To, it does not, so the keyboard does not come up over them.

### Home and notifications

Home is already drawn as the 0139 mockup draws it, which replaces `iphone-home.png`: the greeting at the large title's size, Needs you, then the person's lists, at the layout margin. Its Needs you is built from the person's notifications (0078), as the badge is (0144). Push and the badge were step 8. Step 13 adds no notification screen of its own: Home is where they are seen in the app, as on the Mac.

## Why

- **iOS's own search.** Mail, Files and Settings search the same way: the field and the choices first, and the results once the person searches.
- **The Mac's behaviour where there is room.** Two columns have room for the results beside the search, so they follow the typing as the Mac's results do.
- **A location that cannot hurt.** The location is written by the app's other page. It is still checked before it is used, as every app's location is.

## Consequences

- `useSearchApp` takes `stack`. On iOS it gives the two levels, a location and `go`. The Mac's Search is unchanged.
- `SearchSidebar` takes `onChoose`, for a saved or recent search chosen, and `focusField`. Its field stands in a form with the search role, whose submission is the sidebar's `onSubmit`, on the Mac too.
- `searchLocation` reads a location back, and its tests refuse anything that is not one.
- The simulator test searches everything from Go To, goes back to the search, changes the words, and opens a result in Issues. It also has the Owner mention Sam in #home, and checks that Home's Needs you shows the mention, that its card opens #home in Chat's tab, and that Home no longer lists it once it is read. All of this runs against a real server.
- The stories `Mockups/iOS Home, search and Settings/Search` and `Search For` show the two screens.
