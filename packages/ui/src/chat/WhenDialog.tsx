/**
 * Asks for a time: when to send a message, or to be reminded (decision 0056). In the future,
 * and at most a year ahead, as Chat allows.
 */

import { useState, type ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { DateTimeField } from "../date-time-field/DateTimeField.tsx";
import { Dialog } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { withinAYear } from "./when.ts";

export interface WhenDialogProps {
  /** "Send later" or "Remind me". */
  readonly title: string;
  /** The button that sets it: "Schedule" or "Remind me". */
  readonly confirm: string;
  readonly isOpen: boolean;
  readonly onOpenChange: (open: boolean) => void;
  /** The time to start from. */
  readonly initial: Date;
  readonly now: Date;
  readonly onChoose: (at: Date) => void;
}

export function WhenDialog({ title, confirm, isOpen, onOpenChange, initial, now, onChoose }: WhenDialogProps): ReactNode {
  const t = useStrings();
  const [at, setAt] = useState<Date | null>(initial);
  const valid = at !== null && withinAYear(now, at);
  return (
    <Dialog
      title={title}
      isOpen={isOpen}
      onOpenChange={(open) => {
        if (open) setAt(initial);
        onOpenChange(open);
      }}
      isDismissable
      actions={(close) => (
        <>
          <Button variant="secondary" onPress={close}>
            {t("when-cancel")}
          </Button>
          <Button
            variant="primary"
            isDisabled={!valid}
            onPress={() => {
              if (at !== null && valid) {
                close();
                onChoose(at);
              }
            }}
          >
            {confirm}
          </Button>
        </>
      )}
    >
      <DateTimeField
        label={t("when-label")}
        value={at}
        onChange={setAt}
        isInvalid={at !== null && !valid}
        errorMessage={t("when-within-a-year")}
        autoFocus
      />
    </Dialog>
  );
}
