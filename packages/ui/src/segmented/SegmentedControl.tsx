/**
 * A segmented control: a few mutually exclusive options side by side, one always chosen, such as
 * Density's Comfortable and Compact in the Appearance sheet. React Aria's toggle button group
 * makes it a radio group for assistive technology, with arrow keys between the options.
 */

import type { ReactNode } from "react";
import { ToggleButton, ToggleButtonGroup, type Key } from "react-aria-components";

import "../controls.css";
import "./segmented.css";

export interface Segment {
  readonly id: string;
  readonly label: string;
}

export interface SegmentedControlProps {
  /** What the options choose between, for assistive technology. Usually the row's label says it on screen. */
  readonly "aria-label"?: string;
  /** The id of an element that labels the control, in place of `aria-label`. */
  readonly "aria-labelledby"?: string;
  readonly options: readonly Segment[];
  /** The chosen option, when the caller holds it. */
  readonly value?: string;
  readonly defaultValue?: string;
  readonly onChange?: (id: string) => void;
  readonly isDisabled?: boolean;
}

function only(keys: Set<Key>): string | undefined {
  const [first] = keys;
  return first === undefined ? undefined : String(first);
}

export function SegmentedControl({ options, value, defaultValue, onChange, isDisabled = false, ...labelling }: SegmentedControlProps): ReactNode {
  const first = options[0]?.id;
  const chosen = value ?? undefined;
  return (
    <ToggleButtonGroup
      {...labelling}
      className="cl-segmented"
      selectionMode="single"
      disallowEmptySelection
      isDisabled={isDisabled}
      {...(chosen === undefined ? {} : { selectedKeys: [chosen] })}
      {...(chosen === undefined ? { defaultSelectedKeys: [defaultValue ?? first ?? ""] } : {})}
      onSelectionChange={(keys) => {
        const id = only(keys);
        if (id !== undefined) {
          onChange?.(id);
        }
      }}
    >
      {options.map((option) => (
        <ToggleButton key={option.id} id={option.id} className="cl-segment">
          {option.label}
        </ToggleButton>
      ))}
    </ToggleButtonGroup>
  );
}
