/**
 * The console's Emergency access (spec 10.1, 4.11): requests by Owners and Admins to see what
 * they otherwise could not, each with its reason, and their history. A request is granted at
 * once, or waits for a second Owner or Admin when the policy asks for one (10.2). The grant is a
 * Viewer's, for a time; everything done under it is audited and tagged with the request.
 */

import { Check, Clock, Plus, ScrollText, X } from "lucide-react";
import type { ReactNode } from "react";

import { Badge, type BadgeTone } from "../badge/Badge.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { ConsoleListPane, ConsoleSection, Fact } from "./Console.tsx";
import type { EmergencyRequest, RequestState } from "./types.ts";

type Strings = ReturnType<typeof useStrings>;

const TONES: Record<RequestState, BadgeTone> = { waiting: "info", granted: "danger", refused: "neutral", ended: "neutral" };

function stateWords(t: Strings, state: RequestState): string {
  switch (state) {
    case "waiting":
      return t("console-request-waiting");
    case "granted":
      return t("console-request-granted");
    case "refused":
      return t("console-request-refused");
    case "ended":
      return t("console-request-ended");
  }
}

export interface EmergencyListProps {
  readonly requests: readonly EmergencyRequest[];
  readonly selected: string | null;
  readonly onSelect: (request: EmergencyRequest) => void;
  readonly onRequest: () => void;
}

/** What waits and what is granted now, then the history. */
export function EmergencyList({ requests, selected, onSelect, onRequest }: EmergencyListProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const current = requests.filter((r) => r.state === "waiting" || r.state === "granted");
  const past = requests.filter((r) => r.state === "refused" || r.state === "ended");
  const rows = (list: readonly EmergencyRequest[]): ReactNode => (
    <ul className="cl-console-rows">
      {list.map((r) => (
        <li key={r.id}>
          <button type="button" className="cl-console-row" aria-current={r.id === selected || undefined} onClick={() => onSelect(r)}>
            <span className="cl-console-who-text">
              <span className="cl-console-who-name">{t("console-request-line", { name: person(r.by).name, target: r.target })}</span>
              <span className="cl-console-who-address">
                {words.short(new Date(r.asked))} · {r.reason}
              </span>
            </span>
            <Badge tone={TONES[r.state]}>{stateWords(t, r.state)}</Badge>
          </button>
        </li>
      ))}
    </ul>
  );
  return (
    <ConsoleListPane
      title={t("console-area-emergency")}
      action={
        <Button icon={Plus} onPress={onRequest}>
          {t("console-request-new")}
        </Button>
      }
    >
      <div className="cl-console-groups">
        <section className="cl-console-section" aria-label={t("console-requests-now")}>
          <h3 className="cl-console-group-title">{t("console-requests-now")}</h3>
          {current.length === 0 ? <p className="cl-console-empty">{t("console-requests-none")}</p> : rows(current)}
        </section>
        {past.length > 0 && (
          <section className="cl-console-section" aria-label={t("console-requests-past")}>
            <h3 className="cl-console-group-title">{t("console-requests-past")}</h3>
            {rows(past)}
          </section>
        )}
      </div>
    </ConsoleListPane>
  );
}

export interface EmergencyDetailProps {
  readonly request: EmergencyRequest;
  /** Whether the person looking may approve it: an Owner or Admin who did not ask. */
  readonly mayApprove: boolean;
  readonly onApprove: () => void;
  readonly onRefuse: () => void;
  readonly onEnd: () => void;
  readonly onAudit: () => void;
}

export function EmergencyDetail({ request, mayApprove, onApprove, onRefuse, onEnd, onAudit }: EmergencyDetailProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const by = person(request.by).name;
  return (
    <section className="cl-console-detail-pane" aria-label={t("console-request-line", { name: by, target: request.target })}>
      <div className="cl-console-detail-head">
        <div className="cl-console-detail-names">
          <h2 className="cl-console-detail-title">{request.target}</h2>
          <span className="cl-console-muted">{t("console-request-asked", { name: by, when: words.stamp(new Date(request.asked)) })}</span>
        </div>
        <Badge tone={TONES[request.state]}>{stateWords(t, request.state)}</Badge>
      </div>
      {request.state === "waiting" && (
        <div className="cl-console-banner">
          <Banner tone="info" icon={Clock} title={t("console-request-second-title")}>
            {t("console-request-second-body", { name: by })}
          </Banner>
        </div>
      )}
      <ConsoleSection title={t("console-request-reason")}>
        <blockquote className="cl-console-reason">{request.reason}</blockquote>
      </ConsoleSection>
      <dl className="cl-console-facts">
        <Fact label={t("console-request-access")}>{t("console-request-viewer", { hours: request.hours })}</Fact>
        {request.approver !== null && <Fact label={t("console-request-approver")}>{person(request.approver).name}</Fact>}
        {request.until !== null && <Fact label={request.state === "granted" ? t("console-request-ends") : t("console-request-ended-at")}>{words.when(new Date(request.until))}</Fact>}
        <Fact label={t("console-request-actions")}>
          {t("console-request-action-count", { count: request.actions })}
          {request.actions > 0 && (
            <Button variant="quiet" icon={ScrollText} onPress={onAudit}>
              {t("console-request-see-audit")}
            </Button>
          )}
        </Fact>
      </dl>
      <div className="cl-console-actions">
        {request.state === "waiting" && mayApprove && (
          <>
            <Button variant="primary" icon={Check} onPress={onApprove}>
              {t("console-request-approve")}
            </Button>
            <Button icon={X} onPress={onRefuse}>
              {t("console-request-refuse")}
            </Button>
          </>
        )}
        {request.state === "granted" && (
          <Button variant="danger" onPress={onEnd}>
            {t("console-request-end")}
          </Button>
        )}
      </div>
      <p className="cl-console-note">{t("console-request-note")}</p>
    </section>
  );
}
