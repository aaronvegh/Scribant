/**
 * A search field: a text field with a search icon and a button that clears it. Escape clears it
 * too, and Enter submits.
 */

import { Search, X } from "lucide-react";
import type { ReactNode } from "react";
import { Button, Input, SearchField as AriaSearchField, type SearchFieldProps as AriaSearchFieldProps } from "react-aria-components";

import { FieldHelp, FieldLabel, type FieldTextProps } from "../field/parts.tsx";

import "./search-field.css";

export interface SearchFieldProps extends Omit<AriaSearchFieldProps, "children" | "className" | "style">, FieldTextProps {
  readonly placeholder?: string;
}

export function SearchField({ label, hideLabel, description, errorMessage, placeholder, ...props }: SearchFieldProps): ReactNode {
  return (
    <AriaSearchField {...props} className="cl-field cl-search">
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      <div className="cl-input-box">
        <Search className="cl-input-icon" aria-hidden="true" focusable="false" />
        <Input className="cl-input" {...(placeholder === undefined ? {} : { placeholder })} />
        <Button className="cl-input-button cl-search-clear">
          <X className="cl-input-button-icon" aria-hidden="true" focusable="false" />
        </Button>
      </div>
      <FieldHelp description={description} errorMessage={errorMessage} />
    </AriaSearchField>
  );
}
