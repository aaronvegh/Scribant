/**
 * The popover list that Select and ComboBox open, and the options in it.
 */

import { Check } from "lucide-react";
import type { ReactNode } from "react";
import { ListBox, ListBoxItem, Popover, type Key } from "react-aria-components";

import { ItemText } from "../collection/ItemText.tsx";

import "../overlay/floating.css";
import "./option-list.css";

export interface OptionProps {
  readonly id: Key;
  /** The option's name: shown, read by assistive technology, and matched when typing. */
  readonly children: string;
  /** A second line, such as a person's role or a channel's purpose. */
  readonly description?: string;
  /** Shown before the name: an avatar, an app glyph or an icon. Hidden from assistive technology. */
  readonly leading?: ReactNode;
  readonly isDisabled?: boolean;
}

/** One choice in a Select or ComboBox. */
export function Option({ id, children, description, leading, isDisabled }: OptionProps): ReactNode {
  return (
    <ListBoxItem id={id} textValue={children} isDisabled={isDisabled ?? false} className="cl-option">
      {leading !== undefined && (
        <span className="cl-option-leading" aria-hidden="true">
          {leading}
        </span>
      )}
      <ItemText slot="label" label={children} description={description} />
      <Check className="cl-option-check" aria-hidden="true" focusable="false" />
    </ListBoxItem>
  );
}

export interface OptionListProps<T extends object> {
  readonly items?: Iterable<T> | undefined;
  readonly children: ReactNode | ((item: T) => ReactNode);
}

/** The popover and list of options, placed under its field and at least as wide. */
export function OptionList<T extends object>({ items, children }: OptionListProps<T>): ReactNode {
  return (
    <Popover className="cl-floating cl-option-popover" offset={4}>
      <ListBox<T> className="cl-option-list" {...(items === undefined ? {} : { items })}>
        {children}
      </ListBox>
    </Popover>
  );
}
