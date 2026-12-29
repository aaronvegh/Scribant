/**
 * Menus: a list of actions that opens from a button (spec 9.2). React Aria gives arrow keys,
 * typeahead, submenus that open with the right arrow, and focus returned to the button on close.
 *
 *     <MenuTrigger>
 *       <Button variant="quiet" icon={Ellipsis} aria-label="More" />
 *       <Menu onAction={…}>
 *         <MenuItem id="rename" icon={Pencil} shortcut="Meta+R">Rename</MenuItem>
 *         <MenuSeparator />
 *         <MenuItem id="delete" variant="danger">Delete</MenuItem>
 *       </Menu>
 *     </MenuTrigger>
 */

import { cssVar, glyphToken, type GlyphColor } from "@scribant/tokens";
import { Check, ChevronRight, type LucideIcon } from "lucide-react";
import { useRef, type ReactNode } from "react";
import { VisuallyHidden } from "react-aria";
import {
  Header,
  Keyboard,
  Menu as AriaMenu,
  MenuItem as AriaMenuItem,
  MenuSection as AriaMenuSection,
  Popover,
  Separator,
  SubmenuTrigger,
  type Key,
  type MenuProps as AriaMenuProps,
} from "react-aria-components";

import { ItemText } from "../collection/ItemText.tsx";
import { useIdiom } from "../idiom/useIdiom.ts";
import { ReadBreak, ReadItem, ReadSubmenu, useMenuReading } from "./PressMenu.tsx";
import { formatShortcut } from "./shortcut.ts";

import "../controls.css";
import "../overlay/floating.css";
import "./menu.css";

export { MenuTrigger } from "react-aria-components";

export interface MenuProps<T extends object> extends Omit<AriaMenuProps<T>, "className" | "style"> {}

/** The menu a `MenuTrigger` opens, under its button. */
export function Menu<T extends object>(props: MenuProps<T>): ReactNode {
  return (
    <Popover className="cl-floating cl-menu-popover" placement="bottom start" offset={4}>
      <AriaMenu<T> {...props} className="cl-menu" />
    </Popover>
  );
}

export interface MenuItemProps {
  readonly id?: Key;
  /** The action's name: shown, read, and matched when typing. */
  readonly children: string;
  /** A second line, when the name needs one. */
  readonly description?: string;
  readonly icon?: LucideIcon;
  /** A swatch of colour before the name, for an item that stands for something with a colour of its own, such as an org. */
  readonly color?: GlyphColor;
  /**
   * The keyboard shortcut that does the same thing, in the `aria-keyshortcuts` form:
   * "Meta+Shift+D". It is shown as ⇧⌘D, and read as the item's description. The menu only shows
   * it; the app binds the keys.
   */
  readonly shortcut?: string;
  /** `danger` for an action that deletes or cannot be undone. */
  readonly variant?: "danger";
  readonly isDisabled?: boolean;
  readonly onAction?: () => void;
}

export function MenuItem({ id, children, description, icon: Icon, color, shortcut, variant, isDisabled = false, onAction }: MenuItemProps): ReactNode {
  // Read for iOS's own menu, not drawn (decision 0133).
  const reading = useMenuReading();
  if (reading !== null) {
    return <ReadItem reading={reading} id={id} entry={{ title: children, icon: Icon ?? null, danger: variant === "danger", enabled: !isDisabled, ...(onAction === undefined ? {} : { run: onAction }) }} />;
  }
  return (
    <AriaMenuItem
      {...(id === undefined ? {} : { id })}
      {...(onAction === undefined ? {} : { onAction })}
      textValue={children}
      isDisabled={isDisabled}
      className="cl-menu-item"
      data-variant={variant}
    >
      {({ selectionMode, hasSubmenu }) => (
        <>
          {selectionMode !== "none" && <Check className="cl-menu-check" aria-hidden="true" focusable="false" />}
          {Icon !== undefined && <Icon className="cl-menu-icon" aria-hidden="true" focusable="false" />}
          {color !== undefined && <span className="cl-menu-swatch" style={{ background: cssVar[glyphToken(color)] }} aria-hidden="true" />}
          <ItemText slot="label" label={children} description={description} />
          {/* The shortcut is drawn by CSS, so it is not counted as the item's visible text, and
              read from React Aria's Keyboard slot, which becomes the item's description. */}
          {shortcut !== undefined && (
            <>
              <span className="cl-menu-shortcut" data-shortcut={formatShortcut(shortcut)} aria-hidden="true" />
              <VisuallyHidden>
                <Keyboard>{formatShortcut(shortcut)}</Keyboard>
              </VisuallyHidden>
            </>
          )}
          {hasSubmenu && <ChevronRight className="cl-menu-chevron" aria-hidden="true" focusable="false" />}
        </>
      )}
    </AriaMenuItem>
  );
}

export interface SubmenuProps {
  /** The item that opens the submenu. */
  readonly label: string;
  readonly icon?: LucideIcon;
  readonly isDisabled?: boolean;
  /** The submenu's items. */
  readonly children: ReactNode;
  readonly onAction?: (key: Key) => void;
}

/** An item that opens a further menu beside it, with a press, a hover or the right arrow. */
export function Submenu({ label, icon, isDisabled = false, children, onAction }: SubmenuProps): ReactNode {
  const reading = useMenuReading();
  const idiom = useIdiom();
  if (reading !== null) {
    return (
      <ReadSubmenu reading={reading} entry={{ title: label, icon: icon ?? null, enabled: !isDisabled }} onAction={onAction === undefined ? undefined : (key) => onAction(key)}>
        {children}
      </ReadSubmenu>
    );
  }
  return (
    <SubmenuTrigger>
      <MenuItem {...(icon === undefined ? {} : { icon })} isDisabled={isDisabled}>
        {label}
      </MenuItem>
      {/* Under touch the submenu opens below its item, over the rest of the menu, as iOS's do:
          beside it there is seldom room on a phone, and none at large text. */}
      <Popover className="cl-floating cl-menu-popover" {...(idiom === "touch" ? { placement: "bottom start" as const, offset: 0 } : { offset: -4 })}>
        <AriaMenu className="cl-menu" {...(onAction === undefined ? {} : { onAction })}>
          {children}
        </AriaMenu>
      </Popover>
    </SubmenuTrigger>
  );
}

export interface MenuSectionProps {
  /** The section's heading, which also names it for assistive technology. */
  readonly title: string;
  readonly children: ReactNode;
  /** A section can choose one of its items, apart from the rest of the menu: the current org. */
  readonly selectionMode?: "single";
  readonly selectedKeys?: Iterable<Key>;
  readonly onSelectionChange?: (key: Key) => void;
}

export function MenuSection({ title, children, selectionMode, selectedKeys, onSelectionChange }: MenuSectionProps): ReactNode {
  if (useMenuReading() !== null) return <ReadBreak>{children}</ReadBreak>;
  return (
    <AriaMenuSection
      className="cl-menu-section"
      {...(selectionMode === undefined ? {} : { selectionMode, disallowEmptySelection: true })}
      {...(selectedKeys === undefined ? {} : { selectedKeys })}
      {...(onSelectionChange === undefined
        ? {}
        : {
            onSelectionChange: (keys: "all" | Set<Key>) => {
              const [key] = keys === "all" ? [] : [...keys];
              if (key !== undefined) onSelectionChange(key);
            },
          })}
    >
      <Header className="cl-menu-header">{title}</Header>
      {children}
    </AriaMenuSection>
  );
}

export function MenuSeparator(): ReactNode {
  if (useMenuReading() !== null) return <ReadBreak />;
  return <Separator className="cl-menu-separator" />;
}

/** Where a right-click was, in the window's coordinates. */
export interface Point {
  readonly x: number;
  readonly y: number;
}

export interface ContextMenuProps {
  /** Where the right-click was; none while closed. */
  readonly at: Point | null;
  readonly onClose: () => void;
  /** Names the menu for assistive technology. */
  readonly "aria-label": string;
  readonly children: ReactNode;
}

/**
 * A right-click menu, which opens at the pointer as a Mac app's does, for something with no
 * button of its own to open one, such as a row in a list. Its items act and close it; Escape or a
 * click elsewhere closes it.
 */
export function ContextMenu({ at, onClose, "aria-label": label, children }: ContextMenuProps): ReactNode {
  const anchor = useRef<HTMLSpanElement>(null);
  return (
    <>
      <span
        ref={anchor}
        className="cl-context-anchor"
        aria-hidden="true"
        style={at === null ? undefined : { insetInlineStart: `${String(at.x)}px`, insetBlockStart: `${String(at.y)}px` }}
      />
      <Popover
        triggerRef={anchor}
        // With no button to open it, the popover is a dialog of its own, named as its menu is.
        aria-label={label}
        isOpen={at !== null}
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
        className="cl-floating cl-menu-popover"
        placement="bottom start"
        offset={0}
      >
        <AriaMenu className="cl-menu" aria-label={label} autoFocus="first" onClose={onClose}>
          {children}
        </AriaMenu>
      </Popover>
    </>
  );
}
