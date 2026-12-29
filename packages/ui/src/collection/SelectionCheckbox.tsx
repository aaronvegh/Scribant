/**
 * The checkbox that selects a row in a list or table, or every row from a table's header. React
 * Aria names it ("Select", "Select all") and connects it to the row's selection.
 */

import { Check, Minus } from "lucide-react";
import type { ReactNode } from "react";
import { Checkbox } from "react-aria-components";

import "../checkbox/checkbox.css";

export function SelectionCheckbox(): ReactNode {
  return (
    <Checkbox slot="selection" className="cl-checkbox cl-selection-checkbox">
      {({ isIndeterminate }) => (
        <span className="cl-checkbox-box" aria-hidden="true">
          {isIndeterminate ? <Minus className="cl-checkbox-mark" /> : <Check className="cl-checkbox-mark" />}
        </span>
      )}
    </Checkbox>
  );
}
