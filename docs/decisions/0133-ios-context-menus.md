# 0133: A long press on iOS opens the system's own context menu

- **Date:** 2026-11-27
- **Status:** Aaron chose the system's menu on 2026-11-27 ("System menu (Recommended)").
- **Spec sections:** 9.2, 9.6
- **Plan:** phase-3-plan.md, step 5
- **Builds on:** [0021](0021-core-components.md), [0058](0058-chat-ui.md), [0080](0080-mail-trash-and-acting-on-the-list.md), [0126](0126-the-ios-shell-plugin.md), [0128](0128-ios-split-view.md), [0132](0132-the-touch-idiom.md)

## Question

On the Mac, a right-click opens a component's menu: a message's actions, a mail row's, a file's. Under a finger the page had its own long press, which opened the same menu as a popover from the web. Decision 0132 found that the native form would be iOS's own context menu, which needs a new message in the shell's contract. Aaron was asked which form a long press takes on iOS:

- the system's menu, where the row lifts, the rest blurs, and the quick reactions sit in a row above the actions, as in Messages; or
- a sheet the page draws from the foot of the screen.

He chose the system's menu.

## Decision

### The system's menu, given as the press begins

UIKit asks what is under the finger once a press has become long, and it needs an answer at once. The page can only answer over Tauri's bridge, which is not at once. So the page gives its answer earlier, as the press begins:

1. A touch begins on something with a menu.
2. The page reads that thing's menu items and sends them in the new command `menu`, with the rectangle where the thing stands. The detail column's page sends `detail_menu` instead.
3. If the press goes on to be a long one inside that rectangle, the shell's `UIContextMenuInteraction` on the page's holder shows the menu.
4. The system lifts a picture of that part of the page, blurs the rest, and draws the menu.
5. What the person chooses comes back as the event `menu`, with the item's id.

A touch on anything with no menu sends an empty menu, which takes the last one away. A long press anywhere else stays the web view's own, for example to select text.

### The items are the Mac's

A component's menu stays written once, as `MenuItem`, `Submenu`, `MenuSeparator` and `MenuSection`. Under iOS's shell, a press does not draw those items. It reads them: each draws a hidden marker and says what it is. The page then sends what it read:

- its title;
- its icon, as an SF Symbol from a short list;
- whether it is dangerous or turned off;
- its groups, which are the separators;
- its submenus, one level deep.

So the menus cannot drift apart.

- **Messages:** the system's menu also has Reply in Thread at its top, because a finger has no toolbar. The three quick reactions and "Add a reaction" stand across the top in the system's row of small items. "Add a reaction" opens the emoji picker in a sheet.
- **Mail and Files:** a press on a row acts on the chosen rows if the row is one of them, and on the row alone if it is not. Unlike a right-click, a press does not choose the row, because choosing a row opens it.
- **Attachments:** an attachment's press opens its own menu, not the message's.

### The gate

The gate in `shell.rs` checks `menu` as it checks every command:

- The rectangle must have an area and stand within 100,000 points.
- There are at most 40 actions, submenus counted.
- Submenus are one level deep.
- Ids are unique, and titles are bounded.
- Symbols come from the gate's list, which gains the 18 symbols the menus use.
- The strip holds at most four items. Each has an emoji of at most 64 bytes, with no control or space characters, or a symbol, but not both.

The page brings its menus within these bounds itself (`shellMenu`), as it does for bars.

## Consequences

- The system draws the menu, in the system's look. It follows Dynamic Type, VoiceOver, Reduce Motion and the person's language direction without our work.
- The menu cannot show a component's own drawing. An emoji is drawn as a picture at the size of the person's text.
- A touch on something with a menu sends one message over the bridge as the touch begins. That is one message for each touch, not for each move.
- Messages has its own row of reactions, which is not public API. Our quick reactions use the public row of small items at the menu's top, which looks much the same.
- The simulator walk long-presses a message, finds the system's menu by its labels, and reacts from it.
- The page's own sheet of a message's actions (`MessageSheet`, from 0120's first draft) is no longer what the app does. The iOS mockups that show it are redrawn with Chat's step.
