/**
 * The console's Getting started (the Phase 4 plan's steps 6 and 10): what a new org's first
 * Owner does once the server runs and they have joined it. Each step says why it matters and
 * opens the place that does it; the ones done are ticked. The list shows first in the console
 * until it is hidden, and any Owner or Admin may hide it.
 */

import { Archive, AtSign, Check, Circle, type LucideIcon, Server, SlidersHorizontal, Smartphone, UserCheck, UserPlus } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { ProgressBar } from "../progress/Progress.tsx";
import { useStacked } from "../shell/Column.tsx";
import type { StartState, StartStep } from "./types.ts";

type Strings = ReturnType<typeof useStrings>;

const STEPS: readonly StartStep[] = ["server", "joined", "backups", "phone", "invite", "mail", "policies"];

const ICONS: Record<StartStep, LucideIcon> = {
  server: Server,
  joined: UserCheck,
  backups: Archive,
  phone: Smartphone,
  invite: UserPlus,
  mail: AtSign,
  policies: SlidersHorizontal,
};

function stepWords(t: Strings, step: StartStep, state: StartState): { readonly title: string; readonly about: string; readonly action: string | null } {
  switch (step) {
    case "server":
      return { title: t("console-start-server"), about: t("console-start-server-about", { address: state.address, version: state.version }), action: null };
    case "joined":
      return { title: t("console-start-joined"), about: t("console-start-joined-about"), action: null };
    case "backups":
      return { title: t("console-start-backups"), about: t("console-start-backups-about"), action: t("console-start-backups-action") };
    case "phone":
      return { title: t("console-start-phone"), about: t("console-start-phone-about"), action: t("console-start-phone-action") };
    case "invite":
      return { title: t("console-start-invite"), about: t("console-start-invite-about"), action: t("console-start-invite-action") };
    case "mail":
      return { title: t("console-start-mail"), about: t("console-start-mail-about"), action: t("console-start-mail-action") };
    case "policies":
      return { title: t("console-start-policies"), about: t("console-start-policies-about"), action: t("console-start-policies-action") };
  }
}

export interface StartPageProps {
  readonly org: string;
  readonly state: StartState;
  /** Opens the place that does a step. */
  readonly onStep: (step: StartStep) => void;
  readonly onHide: () => void;
}

export function StartPage({ org, state, onStep, onHide }: StartPageProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  const done = STEPS.filter((s) => state.done.includes(s)).length;
  // The first step not done is the one to do next.
  const next = STEPS.find((s) => !state.done.includes(s));
  return (
    <section className="cl-console-page" aria-label={t("console-area-start")}>
      <div className="cl-console-start-head">
        <h2 className="cl-console-title" hidden={stacked}>
          {t("console-start-title", { org })}
        </h2>
        <p className="cl-console-start-lead">{t("console-start-lead")}</p>
        <ProgressBar label={t("console-start-progress")} value={done} maxValue={STEPS.length} valueLabel={t("console-start-done", { done, total: STEPS.length })} />
      </div>
      <ol className="cl-console-start-steps">
        {STEPS.map((step) => {
          const words = stepWords(t, step, state);
          const isDone = state.done.includes(step);
          const Icon = ICONS[step];
          return (
            <li key={step} className="cl-console-start-step" data-done={isDone || undefined} data-next={step === next || undefined}>
              <span className="cl-console-start-mark">
                {isDone ? <Check className="cl-console-start-tick" role="img" aria-label={t("console-start-step-done")} /> : <Circle className="cl-console-start-tick" role="img" aria-label={t("console-start-step-todo")} />}
              </span>
              <Icon className="cl-console-check-icon" aria-hidden="true" focusable="false" />
              <span className="cl-console-start-text">
                <span className="cl-console-policy-name">{words.title}</span>
                <span className="cl-console-muted">{words.about}</span>
              </span>
              {!isDone && words.action !== null && (
                <Button variant={step === next ? "primary" : "secondary"} onPress={() => onStep(step)}>
                  {words.action}
                </Button>
              )}
            </li>
          );
        })}
      </ol>
      <div className="cl-console-actions">
        <Button variant="quiet" onPress={onHide}>
          {t("console-start-hide")}
        </Button>
      </div>
    </section>
  );
}
