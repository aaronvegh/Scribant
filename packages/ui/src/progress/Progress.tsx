/**
 * Progress (spec 9.2): a bar for work whose end is known or not, and a spinner for a short wait in
 * place, such as a list loading more rows.
 *
 *     <ProgressBar label="Uploading northwind-it-questions.pdf" value={42} />
 *     <ProgressBar label="Preparing export" isIndeterminate />
 *     <Spinner aria-label="Loading messages" />
 *
 * Both are React Aria progress bars, so assistive technology reads the label and the value. They
 * do not announce each change: a finished task says so with a banner or a change of view.
 */

import type { ReactNode } from "react";
import { ProgressBar as AriaProgressBar, Label } from "react-aria-components";

import "./progress.css";

export interface ProgressBarProps {
  /** What is in progress, shown above the bar. */
  readonly label: string;
  /** How far it is, from `minValue` to `maxValue`. Leave out with `isIndeterminate`. */
  readonly value?: number;
  readonly minValue?: number;
  readonly maxValue?: number;
  /** The end is not known: the bar moves without a value. */
  readonly isIndeterminate?: boolean;
  /** The value as words, shown and read in place of the percentage: "3 of 12 files". */
  readonly valueLabel?: string;
  /** Show the value after the label. On by default. */
  readonly showValue?: boolean;
}

export function ProgressBar({
  label,
  value,
  minValue,
  maxValue,
  isIndeterminate = false,
  valueLabel,
  showValue = true,
}: ProgressBarProps): ReactNode {
  return (
    <AriaProgressBar
      className="cl-progress"
      isIndeterminate={isIndeterminate}
      {...(value === undefined ? {} : { value })}
      {...(minValue === undefined ? {} : { minValue })}
      {...(maxValue === undefined ? {} : { maxValue })}
      {...(valueLabel === undefined ? {} : { valueLabel })}
    >
      {({ percentage, valueText }) => (
        <>
          <div className="cl-progress-header">
            <Label className="cl-progress-label">{label}</Label>
            {showValue && !isIndeterminate && <span className="cl-progress-value">{valueText}</span>}
          </div>
          <div className="cl-progress-track">
            <div
              className="cl-progress-fill"
              data-indeterminate={isIndeterminate || undefined}
              style={isIndeterminate ? undefined : { inlineSize: `${percentage ?? 0}%` }}
            />
          </div>
        </>
      )}
    </AriaProgressBar>
  );
}

export interface SpinnerProps {
  /** What is being waited for: "Loading messages". */
  readonly "aria-label": string;
}

/** A small turning ring, the size of the text around it. */
export function Spinner({ "aria-label": label }: SpinnerProps): ReactNode {
  return (
    <AriaProgressBar className="cl-spinner" isIndeterminate aria-label={label}>
      <svg className="cl-spinner-svg" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
        <circle className="cl-spinner-track" cx="8" cy="8" r="6.5" />
        <circle className="cl-spinner-arc" cx="8" cy="8" r="6.5" pathLength="100" />
      </svg>
    </AriaProgressBar>
  );
}
