/**
 * A group of radio buttons under one label: one choice of several, all visible. Arrow keys move
 * between them and Tab leaves the group.
 */

import type { ReactNode } from "react";
import { VisuallyHidden } from "react-aria";
import {
  Radio as AriaRadio,
  RadioGroup as AriaRadioGroup,
  type RadioGroupProps as AriaRadioGroupProps,
  type RadioProps as AriaRadioProps,
} from "react-aria-components";

import { FieldHelp, FieldLabel, type FieldTextProps } from "../field/parts.tsx";

import "../checkbox/checkbox.css";
import "./radio.css";

export interface RadioGroupProps extends Omit<AriaRadioGroupProps, "children" | "className" | "style">, FieldTextProps {
  readonly children: ReactNode;
}

export function RadioGroup({ label, hideLabel, description, errorMessage, children, ...props }: RadioGroupProps): ReactNode {
  return (
    <AriaRadioGroup {...props} className="cl-field cl-choice-group">
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      <div className="cl-choice-items">{children}</div>
      <FieldHelp description={description} errorMessage={errorMessage} />
    </AriaRadioGroup>
  );
}

export interface RadioProps extends Omit<AriaRadioProps, "children" | "className" | "style"> {
  /** The choice's label, beside it. */
  readonly children: ReactNode;
  /** What the choice means, under its label. The ring stays beside the label's first line. */
  readonly description?: string;
}

export function Radio({ children, description, ...props }: RadioProps): ReactNode {
  return (
    <AriaRadio {...props} className="cl-radio" data-described={description === undefined ? undefined : true}>
      <span className="cl-radio-ring" aria-hidden="true" />
      {description === undefined ? (
        <span className="cl-radio-label">{children}</span>
      ) : (
        // The description is part of the choice's name, after a comma only assistive technology
        // hears, so all of its visible text is in its name (WCAG 2.5.3), as ItemText does.
        <span className="cl-radio-text">
          <span className="cl-radio-label">
            {children}
            <VisuallyHidden>,</VisuallyHidden>
          </span>
          <span className="cl-radio-description">{description}</span>
        </span>
      )}
    </AriaRadio>
  );
}
