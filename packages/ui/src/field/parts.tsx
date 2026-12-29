/**
 * The parts every field shares: its label, its description and its error. React Aria connects
 * them to the control, so assistive technology reads the label as the control's name and the
 * description and error as its description.
 */

import type { ReactNode } from "react";
import { VisuallyHidden } from "react-aria";
import { FieldError, Label, Text, type ValidationResult } from "react-aria-components";

import "../controls.css";
import "./field.css";

/** What a field says when its value is not valid: fixed text, or text made from the validation. */
export type ErrorMessage = string | ((validation: ValidationResult) => string);

export interface FieldTextProps {
  /** The field's name, always given. It names the control for assistive technology too. */
  readonly label: string;
  /** Hide the label on screen when the context already shows what the field is for. */
  readonly hideLabel?: boolean;
  /** A line of help below the field. */
  readonly description?: string;
  /** Shown below the field when it is not valid. */
  readonly errorMessage?: ErrorMessage;
}

export function FieldLabel({ label, hideLabel = false }: Pick<FieldTextProps, "label" | "hideLabel">): ReactNode {
  const element = <Label className="cl-field-label">{label}</Label>;
  return hideLabel ? <VisuallyHidden>{element}</VisuallyHidden> : element;
}

export interface FieldHelpProps {
  readonly description: string | undefined;
  readonly errorMessage: ErrorMessage | undefined;
}

export function FieldHelp({ description, errorMessage }: FieldHelpProps): ReactNode {
  return (
    <>
      {description !== undefined && (
        <Text slot="description" className="cl-field-description">
          {description}
        </Text>
      )}
      <FieldError className="cl-field-error">{errorMessage}</FieldError>
    </>
  );
}
