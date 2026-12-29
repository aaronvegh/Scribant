/**
 * A checkbox, and a group of them under one label. A checkbox can also be indeterminate, for a
 * "select all" over a partly selected list.
 */

import { Check, Minus } from "lucide-react";
import type { ReactNode } from "react";
import {
  Checkbox as AriaCheckbox,
  CheckboxGroup as AriaCheckboxGroup,
  type CheckboxGroupProps as AriaCheckboxGroupProps,
  type CheckboxProps as AriaCheckboxProps,
} from "react-aria-components";

import { FieldHelp, FieldLabel, type FieldTextProps } from "../field/parts.tsx";

import "../controls.css";
import "./checkbox.css";

export interface CheckboxProps extends Omit<AriaCheckboxProps, "children" | "className" | "style"> {
  /** The checkbox's label, beside it. */
  readonly children: ReactNode;
}

export function Checkbox({ children, ...props }: CheckboxProps): ReactNode {
  return (
    <AriaCheckbox {...props} className="cl-checkbox">
      {({ isIndeterminate }) => (
        <>
          <span className="cl-checkbox-box" aria-hidden="true">
            {isIndeterminate ? <Minus className="cl-checkbox-mark" /> : <Check className="cl-checkbox-mark" />}
          </span>
          <span className="cl-checkbox-label">{children}</span>
        </>
      )}
    </AriaCheckbox>
  );
}

export interface CheckboxGroupProps extends Omit<AriaCheckboxGroupProps, "children" | "className" | "style">, FieldTextProps {
  readonly children: ReactNode;
}

/** Checkboxes under one label, whose value is the set of those checked. */
export function CheckboxGroup({ label, hideLabel, description, errorMessage, children, ...props }: CheckboxGroupProps): ReactNode {
  return (
    <AriaCheckboxGroup {...props} className="cl-field cl-choice-group">
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      <div className="cl-choice-items">{children}</div>
      <FieldHelp description={description} errorMessage={errorMessage} />
    </AriaCheckboxGroup>
  );
}
