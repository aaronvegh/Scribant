/**
 * The console's Audit (spec 10.1, 6.12): the org's audit log, newest first, searched by who, what
 * or what it was done to; exported; and its hash chain checked, which finds the first row that
 * does not follow from the one before. The event chosen shows everything the row holds. Owners,
 * Admins and Auditors see it; an Auditor sees nothing else of the console.
 */

import { CircleCheck, CircleX, Download, ShieldCheck } from "lucide-react";
import type { ReactNode } from "react";

import { Badge } from "../badge/Badge.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { SearchField } from "../search-field/SearchField.tsx";
import { Table, TableBody, TableCell, TableColumn, TableHeader, TableRow } from "../table/Table.tsx";
import { ConsoleListPane, Fact } from "./Console.tsx";
import type { AuditEvent, ChainCheck } from "./types.ts";

type Strings = ReturnType<typeof useStrings>;

/** What an event did, in words; an action without its own words shows its name. */
export function actionWords(t: Strings, action: string): string {
  switch (action) {
    case "device.enrol":
      return t("console-audit-device-enrol");
    case "device.approve":
      return t("console-audit-device-approve");
    case "device.revoke":
      return t("console-audit-device-revoke");
    case "person.invite":
      return t("console-audit-person-invite");
    case "person.disable":
      return t("console-audit-person-disable");
    case "person.role":
      return t("console-audit-person-role");
    case "policy.change":
      return t("console-audit-policy-change");
    case "space.create":
      return t("console-audit-space-create");
    case "space.managers":
      return t("console-audit-space-managers");
    case "domain.check":
      return t("console-audit-domain-check");
    case "emergency.request":
      return t("console-audit-emergency-request");
    case "emergency.read":
      return t("console-audit-emergency-read");
    case "job.stopped":
      return t("console-audit-job-stopped");
    case "audit.export":
      return t("console-audit-export-event");
    default:
      return action;
  }
}

export interface AuditListProps {
  readonly events: readonly AuditEvent[];
  readonly chain: ChainCheck;
  readonly search: string;
  readonly onSearch: (text: string) => void;
  readonly selected: string | null;
  readonly onSelect: (event: AuditEvent) => void;
  readonly onCheck: () => void;
  readonly onExport: () => void;
}

export function AuditList({ events, chain, search, onSearch, selected, onSelect, onCheck, onExport }: AuditListProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const who = (e: AuditEvent): string => (e.actor === null ? t("console-audit-server") : person(e.actor).name);
  const needle = search.trim().toLowerCase();
  const listed = events.filter((e) => needle === "" || `${who(e)} ${actionWords(t, e.action)} ${e.target}`.toLowerCase().includes(needle));
  return (
    <ConsoleListPane
      title={t("console-area-audit")}
      action={
        <Button icon={Download} onPress={onExport}>
          {t("console-audit-export")}
        </Button>
      }
      tools={
        <>
          <div className="cl-console-chain" data-broken={chain.broken !== null || undefined}>
            {chain.broken === null ? (
              <ShieldCheck className="cl-console-chain-icon" aria-hidden="true" focusable="false" />
            ) : (
              <CircleX className="cl-console-chain-icon" aria-hidden="true" focusable="false" />
            )}
            <span className="cl-console-chain-text">
              {chain.broken === null ? t("console-audit-chain-whole", { rows: chain.rows, when: words.stamp(new Date(chain.at)) }) : t("console-audit-chain-broken", { row: chain.broken })}
            </span>
            <Button variant="quiet" onPress={onCheck}>
              {t("console-audit-check")}
            </Button>
          </div>
          <SearchField label={t("console-audit-search")} hideLabel placeholder={t("console-audit-search")} value={search} onChange={onSearch} />
        </>
      }
    >
      <Table
        aria-label={t("console-area-audit")}
        selectionMode="single"
        selectionBehavior="replace"
        selectedKeys={selected === null ? [] : [selected]}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const [key] = keys;
          const found = listed.find((e) => e.id === key);
          if (found !== undefined) onSelect(found);
        }}
      >
        <TableHeader>
          <TableColumn id="when">{t("console-column-when")}</TableColumn>
          <TableColumn id="who">{t("console-column-who")}</TableColumn>
          <TableColumn id="what" isRowHeader>
            {t("console-column-what")}
          </TableColumn>
          <TableColumn id="on">{t("console-column-on")}</TableColumn>
        </TableHeader>
        <TableBody emptyMessage={t("console-audit-none")}>
          {listed.map((e) => (
            <TableRow key={e.id} id={e.id} textValue={`${actionWords(t, e.action)} ${e.target}`}>
              <TableCell>
                <span className="cl-console-muted">{words.short(new Date(e.at))}</span>
              </TableCell>
              <TableCell>{who(e)}</TableCell>
              <TableCell>
                <span className="cl-console-audit-what">
                  {actionWords(t, e.action)}
                  {e.request !== null && <Badge tone="danger">{t("console-audit-emergency")}</Badge>}
                </span>
              </TableCell>
              <TableCell>
                <span className="cl-console-muted">{e.target}</span>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </ConsoleListPane>
  );
}

/** One event, with everything its row holds. */
export function AuditDetail({ event }: { readonly event: AuditEvent }): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const what = actionWords(t, event.action);
  return (
    <section className="cl-console-detail-pane" aria-label={what}>
      <div className="cl-console-detail-head">
        <div className="cl-console-detail-names">
          <h2 className="cl-console-detail-title">{what}</h2>
          <span className="cl-console-muted">{words.stamp(new Date(event.at))}</span>
        </div>
      </div>
      <dl className="cl-console-facts">
        <Fact label={t("console-column-who")}>{event.actor === null ? t("console-audit-server") : person(event.actor).name}</Fact>
        <Fact label={t("console-audit-device")}>{event.device ?? t("console-none")}</Fact>
        <Fact label={t("console-column-on")}>{event.target}</Fact>
        {event.detail !== null && <Fact label={t("console-audit-detail")}>{event.detail}</Fact>}
        {event.request !== null && <Fact label={t("console-audit-request")}>{event.request}</Fact>}
        <Fact label={t("console-audit-action")}>
          <code className="cl-console-code">{event.action}</code>
        </Fact>
        <Fact label={t("console-audit-hash")}>
          <code className="cl-console-code">{event.hash}</code>
        </Fact>
      </dl>
      <p className="cl-console-note">
        <CircleCheck className="cl-console-inline-icon" aria-hidden="true" focusable="false" /> {t("console-audit-row-note")}
      </p>
    </section>
  );
}
