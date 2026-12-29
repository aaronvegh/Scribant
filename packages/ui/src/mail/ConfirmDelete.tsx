/**
 * Asks before mail is deleted for good, from the Trash or by emptying it (decision 0080): it is
 * shown to the person nowhere again, though whoever else has it keeps their copy.
 */

import type { ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { Dialog } from "../dialog/Dialog.tsx";
import { useStrings } from "../l10n/Strings.tsx";

export interface ConfirmDeleteProps {
  /** How many conversations; none while not asking. */
  readonly count: number | null;
  /** Whether it empties the whole Trash. */
  readonly emptying?: boolean;
  readonly onDelete: () => void;
  readonly onCancel: () => void;
}

export function ConfirmDelete({ count, emptying = false, onDelete, onCancel }: ConfirmDeleteProps): ReactNode {
  const t = useStrings();
  const n = count ?? 0;
  return (
    <Dialog
      title={emptying ? t("mail-empty-trash-title") : t("mail-delete-forever-title", { count: n })}
      isOpen={count !== null}
      onOpenChange={(open) => {
        if (!open) onCancel();
      }}
      actions={(close) => (
        <>
          <Button variant="secondary" onPress={close}>
            {t("mail-delete-cancel")}
          </Button>
          <Button
            variant="danger"
            onPress={() => {
              onDelete();
              close();
            }}
          >
            {t(emptying ? "mail-empty-trash" : "mail-delete-forever")}
          </Button>
        </>
      )}
    >
      {t("mail-delete-forever-body", { count: n })}
    </Dialog>
  );
}
