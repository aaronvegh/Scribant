/**
 * A date and time, typed segment by segment or chosen from a calendar (spec 9.2), in the
 * device's time zone and the person's language. Built on React Aria's date picker, so every
 * segment is read and edited from the keyboard. Its value is a JavaScript `Date`, to keep
 * `@internationalized/date` inside the component.
 */

import { fromDate, getLocalTimeZone, parseDate, type CalendarDate, type DateValue, type ZonedDateTime } from "@internationalized/date";
import { CalendarDays, ChevronLeft, ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import {
  Button,
  Calendar,
  CalendarCell,
  CalendarGrid,
  DateInput,
  DatePicker,
  DateSegment,
  Dialog,
  Group,
  Heading,
  Popover,
} from "react-aria-components";

import { FieldHelp, FieldLabel, type FieldTextProps } from "../field/parts.tsx";
import { useStrings } from "../l10n/Strings.tsx";

import "../overlay/floating.css";
import "./date-time-field.css";

export interface DateTimeFieldProps extends FieldTextProps {
  readonly value: Date | null;
  readonly onChange: (value: Date | null) => void;
  /** The earliest it may be. */
  readonly min?: Date;
  /** The latest it may be. */
  readonly max?: Date;
  readonly isInvalid?: boolean;
  readonly autoFocus?: boolean;
}

function zoned(date: Date): ZonedDateTime {
  return fromDate(date, getLocalTimeZone());
}

export function DateTimeField({ label, hideLabel, description, errorMessage, value, onChange, min, max, isInvalid, autoFocus }: DateTimeFieldProps): ReactNode {
  return (
    <DatePicker<ZonedDateTime>
      className="cl-field"
      granularity="minute"
      hideTimeZone
      value={value === null ? null : zoned(value)}
      onChange={(next) => onChange(next === null ? null : next.toDate())}
      {...(min === undefined ? {} : { minValue: zoned(min) })}
      {...(max === undefined ? {} : { maxValue: zoned(max) })}
      {...(isInvalid === undefined ? {} : { isInvalid })}
      {...(autoFocus === undefined ? {} : { autoFocus })}
    >
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      <Group className="cl-input-box cl-date-box">
        <DateInput className="cl-date-input">{(segment) => <DateSegment segment={segment} className="cl-date-segment" />}</DateInput>
        <ChooseButton />
      </Group>
      <FieldHelp description={description} errorMessage={errorMessage} />
      <CalendarPopover />
    </DatePicker>
  );
}

function ChooseButton(): ReactNode {
  const t = useStrings();
  return (
    <Button className="cl-input-button" aria-label={t("date-choose")}>
      <CalendarDays className="cl-input-button-icon" aria-hidden="true" focusable="false" />
    </Button>
  );
}

/** The calendar a date field opens, to choose a day from. */
function CalendarPopover(): ReactNode {
  const t = useStrings();
  return (
    <Popover className="cl-floating cl-popover" placement="bottom end" offset={6}>
      <Dialog className="cl-popover-dialog" aria-label={t("date-calendar")}>
        <Calendar className="cl-calendar">
          <header className="cl-calendar-header">
            <Button slot="previous" className="cl-input-button" aria-label={t("date-previous")}>
              <ChevronLeft className="cl-input-button-icon" aria-hidden="true" focusable="false" />
            </Button>
            <Heading className="cl-calendar-heading" />
            <Button slot="next" className="cl-input-button" aria-label={t("date-next")}>
              <ChevronRight className="cl-input-button-icon" aria-hidden="true" focusable="false" />
            </Button>
          </header>
          <CalendarGrid className="cl-calendar-grid">{(date) => <CalendarCell date={date} className="cl-calendar-cell" />}</CalendarGrid>
        </Calendar>
      </Dialog>
    </Popover>
  );
}

export interface DateFieldProps extends FieldTextProps {
  /** The day, as an ISO date (`2026-12-04`). */
  readonly value: string | null;
  readonly onChange: (value: string | null) => void;
  readonly isInvalid?: boolean;
  readonly autoFocus?: boolean;
}

function day(value: string | null): CalendarDate | null {
  if (value === null) return null;
  try {
    return parseDate(value);
  } catch {
    return null;
  }
}

/** A day with no time, such as when a milestone is due: typed segment by segment or chosen from a calendar. */
export function DateField({ label, hideLabel, description, errorMessage, value, onChange, isInvalid, autoFocus }: DateFieldProps): ReactNode {
  return (
    <DatePicker<DateValue>
      className="cl-field"
      granularity="day"
      value={day(value)}
      onChange={(next) => onChange(next === null ? null : next.toString().slice(0, 10))}
      {...(isInvalid === undefined ? {} : { isInvalid })}
      {...(autoFocus === undefined ? {} : { autoFocus })}
    >
      <FieldLabel label={label} hideLabel={hideLabel ?? false} />
      <Group className="cl-input-box cl-date-box">
        <DateInput className="cl-date-input">{(segment) => <DateSegment segment={segment} className="cl-date-segment" />}</DateInput>
        <ChooseButton />
      </Group>
      <FieldHelp description={description} errorMessage={errorMessage} />
      <CalendarPopover />
    </DatePicker>
  );
}
