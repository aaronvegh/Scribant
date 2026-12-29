/**
 * A time of day, typed hour and minute in the person's language, 12- or 24-hour as their Mac
 * is set (spec 9.2). Built on React Aria's time field, so each part is read and edited from the
 * keyboard. Its value is `HH:MM` on a 24-hour clock, as quiet hours are kept (decision 0033).
 */

import { parseTime, Time } from "@internationalized/date";
import type { ReactNode } from "react";
import { DateInput, DateSegment, TimeField as AriaTimeField } from "react-aria-components";

import { FieldHelp, FieldLabel, type FieldTextProps } from "../field/parts.tsx";

import "../field/field.css";
import "../date-time-field/date-time-field.css";

export interface TimeFieldProps extends FieldTextProps {
  /** `HH:MM`, or none. */
  readonly value: string | null;
  readonly onChange: (value: string | null) => void;
  readonly isDisabled?: boolean;
}

/** `HH:MM` as a time; none if it is not one. */
function timeOf(value: string | null): Time | null {
  if (value === null) return null;
  try {
    return parseTime(value);
  } catch {
    return null;
  }
}

/** A time as `HH:MM`. */
function text(time: Time): string {
  return `${String(time.hour).padStart(2, "0")}:${String(time.minute).padStart(2, "0")}`;
}

export function TimeField({ label, hideLabel, description, errorMessage, value, onChange, isDisabled }: TimeFieldProps): ReactNode {
  return (
    <AriaTimeField<Time>
      className="cl-field"
      granularity="minute"
      value={timeOf(value)}
      onChange={(next) => onChange(next === null ? null : text(next))}
      {...(isDisabled === undefined ? {} : { isDisabled })}
    >
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      <div className="cl-input-box cl-date-box">
        <DateInput className="cl-date-input">{(segment) => <DateSegment segment={segment} className="cl-date-segment" />}</DateInput>
      </div>
      <FieldHelp description={description} errorMessage={errorMessage} />
    </AriaTimeField>
  );
}
