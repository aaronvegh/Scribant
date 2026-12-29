/**
 * The console's Mail domains (spec 10.1, 6.8; decision 0096): the org's domains, each verified
 * while every DNS record it needs passes; and the domain chosen: the records to set, as DNS gave
 * them at the last check, its DKIM key, the addresses mailboxes send from, what quarantine holds
 * (counted, never shown: only a mailbox's people read it) and the addresses that keep bouncing.
 */

import { CircleCheck, CircleX, Copy, Plus, RefreshCw, RotateCw } from "lucide-react";
import type { ReactNode } from "react";

import { Badge } from "../badge/Badge.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { ConsoleListPane, ConsoleSection } from "./Console.tsx";
import type { DnsRecord, MailDomain } from "./types.ts";

export interface MailDomainsListProps {
  readonly domains: readonly MailDomain[];
  readonly selected: string | null;
  readonly onSelect: (domain: MailDomain) => void;
  readonly onAdd: () => void;
}

/** The org's domains, each with whether it is verified. */
export function MailDomainsList({ domains, selected, onSelect, onAdd }: MailDomainsListProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  return (
    <ConsoleListPane
      title={t("console-area-mail-domains")}
      action={
        <Button variant="primary" icon={Plus} onPress={onAdd}>
          {t("console-domain-add")}
        </Button>
      }
    >
      <ul className="cl-console-rows">
        {domains.map((d) => (
          <li key={d.id}>
            <button type="button" className="cl-console-row" aria-current={d.id === selected || undefined} onClick={() => onSelect(d)}>
              <span className="cl-console-who-text">
                <span className="cl-console-who-name">{d.name}</span>
                <span className="cl-console-who-address">{t("console-domain-checked", { when: words.short(new Date(d.checked)) })}</span>
              </span>
              {d.verified ? (
                <Badge tone="success" icon={CircleCheck}>
                  {t("console-domain-verified")}
                </Badge>
              ) : (
                <Badge tone="danger" icon={CircleX}>
                  {t("console-domain-failing", { count: d.records.filter((r) => r.state !== "passing").length })}
                </Badge>
              )}
            </button>
          </li>
        ))}
      </ul>
    </ConsoleListPane>
  );
}

function RecordRow({ record, onCopy }: { readonly record: DnsRecord; readonly onCopy: (value: string) => void }): ReactNode {
  const t = useStrings();
  return (
    <li className="cl-console-record" data-state={record.state}>
      <div className="cl-console-record-head">
        {record.state === "passing" ? (
          <CircleCheck className="cl-console-record-icon" role="img" aria-label={t("console-record-passing")} />
        ) : (
          <CircleX className="cl-console-record-icon" role="img" aria-label={record.state === "missing" ? t("console-record-missing") : t("console-record-failing")} />
        )}
        <span className="cl-console-record-kind">{record.kind}</span>
        <code className="cl-console-record-name">
          {record.type} {record.name}
        </code>
        <Button variant="quiet" icon={Copy} aria-label={t("console-record-copy", { kind: record.kind })} onPress={() => onCopy(record.value)} />
      </div>
      <code className="cl-console-record-value">{record.value}</code>
      {record.state !== "passing" && (
        <span className="cl-console-record-found">{record.found === null ? t("console-record-not-found") : t("console-record-found", { found: record.found })}</span>
      )}
    </li>
  );
}

export interface MailDomainDetailProps {
  readonly domain: MailDomain;
  readonly onCheck: () => void;
  readonly onCopy: (value: string) => void;
  readonly onRotate: () => void;
  readonly onClear: (address: string) => void;
  readonly onRemove: () => void;
}

export function MailDomainDetail({ domain, onCheck, onCopy, onRotate, onClear, onRemove }: MailDomainDetailProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  const held = domain.quarantine.reduce((sum, q) => sum + q.held, 0);
  return (
    <section className="cl-console-detail-pane" aria-label={domain.name}>
      <div className="cl-console-detail-head">
        <div className="cl-console-detail-names">
          <h2 className="cl-console-detail-title">{domain.name}</h2>
          <span className="cl-console-muted">{t("console-domain-checked", { when: words.stamp(new Date(domain.checked)) })}</span>
        </div>
        <Button icon={RefreshCw} onPress={onCheck}>
          {t("console-domain-check")}
        </Button>
      </div>
      {!domain.verified && (
        <div className="cl-console-banner">
          <Banner tone="danger" title={t("console-domain-unverified-title")}>
            {t("console-domain-unverified-body")}
          </Banner>
        </div>
      )}
      <ConsoleSection title={t("console-domain-records")}>
        <ul className="cl-console-records">
          {domain.records.map((r) => (
            <RecordRow key={r.kind} record={r} onCopy={onCopy} />
          ))}
        </ul>
      </ConsoleSection>
      <ConsoleSection
        title={t("console-domain-dkim")}
        action={
          <Button variant="quiet" icon={RotateCw} onPress={onRotate}>
            {t("console-domain-rotate")}
          </Button>
        }
      >
        <p className="cl-console-note">{t("console-domain-dkim-about", { selector: domain.dkimSelector })}</p>
      </ConsoleSection>
      <ConsoleSection title={t("console-domain-addresses", { count: domain.addresses.length })}>
        <ul className="cl-console-pairs">
          {domain.addresses.map((a) => (
            <li key={a.address} className="cl-console-pair">
              <span>{a.address}</span>
              <span className="cl-console-muted">{a.mailbox}</span>
            </li>
          ))}
        </ul>
      </ConsoleSection>
      <ConsoleSection title={t("console-domain-quarantine", { count: held })}>
        <ul className="cl-console-pairs">
          {domain.quarantine.map((q) => (
            <li key={q.mailbox} className="cl-console-pair">
              <span>{q.mailbox}</span>
              <span className="cl-console-muted">{t("console-domain-held", { count: q.held })}</span>
            </li>
          ))}
        </ul>
        <p className="cl-console-note">{t("console-domain-quarantine-note")}</p>
      </ConsoleSection>
      {domain.undeliverable.length > 0 && (
        <ConsoleSection title={t("console-domain-undeliverable")}>
          <ul className="cl-console-pairs">
            {domain.undeliverable.map((u) => (
              <li key={u.address} className="cl-console-pair">
                <span className="cl-console-who-text">
                  <span>{u.address}</span>
                  <span className="cl-console-muted">{t("console-domain-undeliverable-until", { date: words.date(new Date(u.until)) })}</span>
                </span>
                <Button variant="quiet" onPress={() => onClear(u.address)}>
                  {t("console-domain-clear")}
                </Button>
              </li>
            ))}
          </ul>
        </ConsoleSection>
      )}
      <div className="cl-console-actions">
        <Button variant="danger" onPress={onRemove}>
          {t("console-domain-remove")}
        </Button>
      </div>
    </section>
  );
}
