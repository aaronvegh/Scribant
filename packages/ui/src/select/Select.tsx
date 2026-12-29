/**
 * A select: one choice from a list that opens below the field. Typing a name jumps to it, and the
 * list keeps focus while it is open.
 */

import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";
import { Button, Select as AriaSelect, SelectValue, type SelectProps as AriaSelectProps } from "react-aria-components";

import { FieldHelp, FieldLabel, type FieldTextProps } from "../field/parts.tsx";
import { OptionList } from "../option-list/OptionList.tsx";

import "./select.css";

export interface SelectProps<T extends object>
  extends Omit<AriaSelectProps<T, "single">, "children" | "className" | "style" | "selectionMode">,
    FieldTextProps {
  /** The options, as data, when `children` is a function that draws each one. */
  readonly items?: Iterable<T>;
  /** `Option`s, or a function from each item to its `Option`. */
  readonly children: ReactNode | ((item: T) => ReactNode);
}

export function Select<T extends object>({ label, hideLabel, description, errorMessage, items, children, placeholder, ...props }: SelectProps<T>): ReactNode {
  return (
    <AriaSelect<T, "single"> {...props} {...(placeholder === undefined ? {} : { placeholder })} className="cl-field cl-select">
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      <Button className="cl-input-box cl-select-button">
        <SelectValue className="cl-select-value" />
        <ChevronDown className="cl-input-icon" aria-hidden="true" focusable="false" />
      </Button>
      <FieldHelp description={description} errorMessage={errorMessage} />
      <OptionList items={items}>{children}</OptionList>
    </AriaSelect>
  );
}
