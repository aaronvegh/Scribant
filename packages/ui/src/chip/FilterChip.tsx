/**
 * A chip under a list's title, naming one of its filters: "Severity: any", "Owned by me". On when
 * the filter narrows the list. A `FilterMenu` is one that opens a menu of the filter's choices,
 * as Issues' do (decision 0104).
 */

import type { ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";

import { Menu, MenuItem, MenuSection, MenuTrigger } from "../menu/Menu.tsx";

import "./filter-chip.css";

/** A filter's chip; with `onPress`, a button that turns it on, pressed while it is. */
export function FilterChip({ children, on = false, onPress }: { readonly children: string; readonly on?: boolean; readonly onPress?: () => void }): ReactNode {
  if (onPress !== undefined) {
    return (
      <AriaButton className="cl-filter-chip cl-filter-button" data-on={on || undefined} aria-pressed={on} onPress={onPress}>
        {children}
      </AriaButton>
    );
  }
  return (
    <span className="cl-filter-chip" data-on={on || undefined}>
      {children}
    </span>
  );
}

export interface FilterMenuProps {
  /** The chip's words as the filter stands: "Severity: any", "Severity: High". */
  readonly label: string;
  /** What the menu is, for assistive technology: "Severity". */
  readonly name: string;
  /** The choices, the first of which is usually "Any". */
  readonly options: readonly { readonly id: string; readonly label: string }[];
  /** The choice made, by id. */
  readonly selected: string;
  /** Whether the choice narrows the list, so the chip shows it is on. */
  readonly on: boolean;
  readonly onChange: (id: string) => void;
}

/** A filter chip that opens a menu of its choices, the one made checked. */
export function FilterMenu({ label, name, options, selected, on, onChange }: FilterMenuProps): ReactNode {
  return (
    <MenuTrigger>
      <AriaButton className="cl-filter-chip cl-filter-menu" data-on={on || undefined} aria-label={label}>
        {label}
      </AriaButton>
      <Menu aria-label={name}>
        <MenuSection title={name} selectionMode="single" selectedKeys={[selected]} onSelectionChange={(key) => onChange(String(key))}>
          {options.map((o) => (
            <MenuItem key={o.id} id={o.id}>
              {o.label}
            </MenuItem>
          ))}
        </MenuSection>
      </Menu>
    </MenuTrigger>
  );
}
