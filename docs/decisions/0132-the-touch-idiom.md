# 0132: The touch idiom: how pages look on iOS and iPadOS

- **Date:** 2026-11-27
- **Status:** Aaron agreed to the approach on 2026-11-27 ("follow your recommendations"). The Chat mockups wait for his approval before the other apps follow.
- **Spec sections:** 9.2, 9.6, 9.7
- **Plan:** phase-3-plan.md, step 2
- **Builds on:** [0019](0019-component-library-foundation.md), [0093](0093-phase-2-scope.md), [0105](0105-five-themes-light-and-dark.md), [0124](0124-the-iphones-tab-bar.md), [0126](0126-the-ios-shell-plugin.md), [0127](0127-ios-navigation-stack.md), [0128](0128-ios-split-view.md), [0130](0130-ios-documents.md), [0131](0131-ios-keyboard-and-sidebar.md)

## Question

On iOS the system now draws the navigation: the tab bar, the navigation bars and the sheets (0126 to 0129). Our pages are drawn inside those bars, but they were still the Mac's pages at a narrower width. The component library had two axes, theme and mode, and an iPhone was only a width. At 402 px a story drew the Mac's components, with 15 px body text, Mac controls, panes framed as tiles on the workspace, hover toolbars and right-click menus. The story screenshots were the only check of how things look, so nothing showed the iPhone as the iPhone draws it. The Phase 3 mockups (step 2) were drawn before the system's bars existed, and show bars the page no longer draws.

Aaron asked how to give the app a design that looks right on iOS. He agreed to the recommendations below: a third axis, the idiom; touch tokens; touch forms of the components; and the mockups redrawn under a stand-in for the system's bars, starting with Chat.

## Decision

### A third axis: the idiom

Beside the theme and its mode there is the idiom: **touch** on iOS and iPadOS, and **pointer** on the Mac. Touch is the attribute `data-idiom="touch"` on the root. Every page sets it: the main page, the detail column's page, and a sheet's. Before the first paint a page guesses from whether the screen takes touches. An iPad's web view says it is a Mac but takes touches. The core's answer, `platform()`, then settles it.

Most of what touch changes is in the stylesheet: sizes, margins and how rows show they are pressed. A component asks for the idiom itself (`useIdiom`) only where touch needs different parts, not only different sizes, as the composer's send button does.

### Touch tokens

- **Text follows iOS's text styles and Dynamic Type.**
  - Body text is iOS's Body, 17 pt. Small text is Subheadline, 15 pt.
  - Both are multiples of the root's font size. On iOS the app gives the root `font: -apple-system-body`, so WebKit sets the person's own Dynamic Type size, and every size scales with it.
  - Elsewhere, as in the stories, the token stylesheet's 17 px stands.
  - The sizes derived from these two, such as a heading's or a badge's, follow them.
- **The layout margin is iOS's.**
  - The new `margin` token is 16 pt in a compact width and 20 pt from 700 px wide.
  - With a pointer, `margin` is the theme's gap.
  - Under touch, what the page draws starts where the system's bar titles and buttons start.
- **Controls are at least 44 pt** under touch, whatever the pointer, as they already were with a coarse pointer. They grow with the text (2.6 times the small size), so large Dynamic Type never outgrows them. See the amendment below.

### What the theme keeps

Aaron chose to keep each theme recognisable on iOS:

- The theme keeps its colours, its accent and its fonts for the content. Paper's lists still head their sections in Newsreader.
- The structure and the sizes are iOS's.
- The system draws its own bars, in SF Pro and Liquid Glass, tinted with the accent (0126).

### The touch forms, first in Chat

What Chat's parts do under touch, as drafts of the real components (0093):

- **Lists** run from edge to edge at the layout margin. Rows are at least 44 pt, here 48. A line between rows starts where the names start. A row shows it is pressed, not pointed at, and in two columns the chosen row is marked. Section headings are in the theme's heading font and in sentence case, not small capitals.
- **The search field** is a filled capsule, and **the filters** are a segmented control, as iOS draws them.
- **Messages** start at the layout margin, in iOS's reading size. A finger leaves no hover mark.
- **The composer** is a pill:
  - A round "+" before the words holds Attach files and sending later. On the Mac, sending later is Send's own menu.
  - A round arrow after the words sends. It has the same name as Send.
  - Formatting stays behind "Aa".

Anything touch does not change keeps the pointer's form. The Mac is unchanged.

### The stories show the iPhone as the iPhone draws it

- Every story size except the Mac's is drawn under touch: the iPhone, the iPad, the iPad on its side and at half width, and the Duo closed, open and sideways. A story's interactions run in the idiom of its play size. Storybook's toolbar has an Idiom choice to see any story either way.
- **A stand-in for the system's bars** (`packages/ui/src/system-frame`):
  - It draws iOS 26's status bar, navigation bar, tab bar and home indicator. It works from what the shell tells the system, through the same `SystemChrome` the app gives iOS.
  - It draws the iPhone's layout, the Duo closed with the bars down the side, and the iPad with the tab bar at the top.
  - Its colours are the system's for each scheme, as `chrome*` tokens. They are not the theme's, and no component of the app reads them. The token build checks their contrast, as it does a theme's.
  - It is a picture, not the system. Glass is a blur and a tint, and the symbols are Lucide's. A device is still the test of the real bars.
- **The first redrawn mockups** are Mockups/iOS Chat:
  - the conversations and a conversation;
  - the composer's "+";
  - a message's actions after a long press;
  - the Duo closed.

  They are drawn from the real shell in the system's mode and Chat's real parts.
- **Every room the app is shown in.** The iPhone Duo's inner display has the iPad's two arrangements (0131):
  - **Upright** (669 × 951): what is chosen takes the whole width. The list slides over it by the system's sidebar button, and is out while nothing is chosen. The bars run along the top and bottom.
  - **Opened like a book** (951 × 669): the list stands beside what is chosen, as a panel of its own in the theme's workspace. The bars run down the trailing side.

  Over what is chosen, the stand-in does what the shell does (0131): the screen behind the list is dimmed alike all over, in the system's dimming (`chromeDim`), a tap there puts the list away, and any choice in the list puts it away, also of what is chosen already.

  The iPad upright and on its side have the same two, with the tab bar at the top. The Duo closed is the iPhone's one column, with its bars down the side. Mockups/iOS Chat shows each.
- **Two pages, as in the app.** In two columns the stand-in holds two pages, the main page in the list's panel and the detail column's page beside or under it. The app has a web view for each (0128). The stand-in keeps the main page while the list is away, since it is the page that tells the system its tabs. Since the two pages are one document here, the two-column stories turn off axe's rule against two main landmarks (`pagesInOne`).
- **The chosen row stays marked in two columns.** In one column, Chat's list is a screen of its own and nothing in it stays chosen. Beside what is chosen, the row is marked, as Mail's is.

### The order

Chat is the proof. Once Aaron approves it, Mail, Home, Docs, Issues, Search and Settings are redrawn the same way. Each replaces its old Phone mockup (Phone Chat, Phone Home, Phone Tab Bar and the phone stories of the others), and each app's touch forms are then built. The iPad's layouts follow the iPhone's.

### For the iOS shell

The mockups suggest two changes to the system's side of the shell. They are left to the iOS shell's own work and not made here:

- **Large titles** on an app's first screen, as Apple's Mail and Messages have. The shell now sets `largeTitleDisplayMode = .never`. The mockups draw the large title.
- **Content under the glass.** In iOS 26, lists scroll under the floating tab bar and the navigation bar, with the system's edge effect. Our pages stop at the safe area. Letting them run under the bars needs the shell to give the web view the whole screen, and the page to pad its content rather than its frame.

- **A message's actions after a long press.** The page now draws them as a sheet of its own. The mockup shows what 0125 found: the system's bars stay lit above the page's scrim. A system context menu, with the quick reactions above it as in Messages, would be the native form. That needs a new message in the contract.

A conversation's people, star and details are items of the system's bar in the mockups. The iOS shell's work is adding them to the contract, and the stand-in draws them until it does.

## Consequences

- Every story's iPhone, iPad and Duo screenshots are drawn again, under touch. The Mac's do not change.
- On a device, the app's text follows Dynamic Type and is larger than before: 17 pt body text, where it was 15 px. Controls are 44 pt there at the default size, as before.
- New tokens: `margin`, `systemFont` and the `chrome*` set. The touch block in the token stylesheet comes after the themes.
- Sending later on iOS is in the composer's "+", not in a menu on Send.
- The old phone mockups stay until each app is redrawn.

## Amendment, 2026-11-28: Dynamic Type at 200%

The plan asks that Dynamic Type work to 200% (step 5). The app was walked on the iPhone 17 simulator at the largest accessibility size. The text grew, and these did not follow it, so each was fixed:

- **Controls** stayed 44 pt while their words grew. A control is now the larger of 44 pt and 2.6 times the small size, which is 44 pt until the text is about an eighth larger than the default.
- **Icons in buttons** stayed small. WebKit gives a button the system's fixed control font, not the page's, and many icons are sized from their button's text. Under touch a button with no size of its own now takes the small size. The rule has no weight, so a component's own size wins.
- **The filters** (All, Unread, Mentions; Mail's All, Unread, Needs reply) broke their labels over two lines. Their segments are now of equal width while the labels fit, and scroll sideways when they do not. A label is never broken.
- **Chat's notices** ("Ada made this channel") squeezed their words and time into two narrow columns. The time now goes under the words when the two do not fit on one line.

Also found:

- Mail's list of mailboxes showed its own New button under the system's bar, which has the compose item that does the same. Under iOS's stack it is gone, with its row.

Still open:

- A sheet's web view is kept for good on iOS (decision 0129: Tauri never lets go of a window's web view). If the person makes their text larger while the app runs, a sheet that has been opened before keeps its old size when it is opened again, even though its page loads afresh. The main pages follow at once, and going smaller was followed in the walk. WebKit gives no public way to tell a kept web view of the change, so this waits for a fix that does not use private API. Opening the app again puts it right.
