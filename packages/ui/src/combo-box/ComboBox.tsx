/**
 * A combo box: a text field whose list of options narrows as the person types. It is the base of
 * the principal and object pickers (spec 7.5), which pass avatars or glyphs as each option's
 * `leading`.
 */

import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";
import { Button, ComboBox as AriaComboBox, Group, Input, type ComboBoxProps as AriaComboBoxProps } from "react-aria-components";

import { FieldHelp, FieldLabel, type FieldTextProps } from "../field/parts.tsx";
import { OptionList } from "../option-list/OptionList.tsx";

export interface ComboBoxProps<T extends object> extends Omit<AriaComboBoxProps<T>, "children" | "className" | "style">, FieldTextProps {
  readonly placeholder?: string;
  /** `Option`s, or a function from each item to its `Option`. */
  readonly children: ReactNode | ((item: T) => ReactNode);
}

export function ComboBox<T extends object>({ label, hideLabel, description, errorMessage, placeholder, children, ...props }: ComboBoxProps<T>): ReactNode {
  return (
    <AriaComboBox<T> {...props} className="cl-field cl-combo-box">
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      {/* The list opens under the whole box, as wide as it: React Aria places it against the
          Group. The Group is only for layout, so it is not announced as a group. */}
      <Group className="cl-input-box" role="presentation">
        <Input className="cl-input" {...(placeholder === undefined ? {} : { placeholder })} />
        <Button className="cl-input-button">
          <ChevronDown className="cl-input-button-icon" aria-hidden="true" focusable="false" />
        </Button>
      </Group>
      <FieldHelp description={description} errorMessage={errorMessage} />
      <OptionList>{children}</OptionList>
    </AriaComboBox>
  );
}
