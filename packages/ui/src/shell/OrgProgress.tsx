/**
 * How far a device has got in getting an org (decision 0172): a bar under the app bar, with a
 * line saying how much has come, while the org fills in underneath. It shows while a snapshot
 * arrives and goes when it is in.
 *
 *     <OrgProgress org="Northwind" received={12400} total={44000} />
 *
 * Before the server has said how large the snapshot is, the bar moves without a value.
 */

import type { ReactNode } from "react";

import { useStrings } from "../l10n/Strings.tsx";
import { ProgressBar } from "../progress/Progress.tsx";

import "./org-progress.css";

export interface OrgProgressProps {
  /** The org's name. */
  readonly org: string;
  /** How many of the snapshot's objects have come. */
  readonly received: number;
  /** How many the snapshot holds, if the server has said. */
  readonly total: number | null;
}

export function OrgProgress({ org, received, total }: OrgProgressProps): ReactNode {
  const t = useStrings();
  const label = t("org-progress", { org });
  return (
    <div className="cl-org-progress">
      {total === null || total === 0 ? (
        <ProgressBar label={label} isIndeterminate />
      ) : (
        <ProgressBar
          label={label}
          value={Math.min(received, total)}
          maxValue={total}
          valueLabel={t("org-progress-count", { received: Math.min(received, total), total })}
        />
      )}
    </div>
  );
}
