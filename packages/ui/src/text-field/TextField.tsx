/**
 * A text field (spec 9.2): one line, or several when `multiline`. React Aria connects its label,
 * description and error, and reports why a value is not valid.
 */

import type { ReactNode } from "react";
import { Input, TextArea, TextField as AriaTextField, type TextFieldProps as AriaTextFieldProps } from "react-aria-components";

import { FieldHelp, FieldLabel, type FieldTextProps } from "../field/parts.tsx";

export interface TextFieldProps extends Omit<AriaTextFieldProps, "children" | "className" | "style">, FieldTextProps {
  readonly placeholder?: string;
  /** Several lines, growing taller by hand. */
  readonly multiline?: boolean;
  /** How many lines a multiline field shows before it is resized. */
  readonly rows?: number;
}

export function TextField({ label, hideLabel, description, errorMessage, placeholder, multiline = false, rows = 4, ...props }: TextFieldProps): ReactNode {
  return (
    <AriaTextField {...props} className="cl-field">
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      <div className="cl-input-box" data-multiline={multiline || undefined}>
        {multiline ? (
          <TextArea className="cl-input" rows={rows} {...(placeholder === undefined ? {} : { placeholder })} />
        ) : (
          <Input className="cl-input" {...(placeholder === undefined ? {} : { placeholder })} />
        )}
      </div>
      <FieldHelp description={description} errorMessage={errorMessage} />
    </AriaTextField>
  );
}
