/**
 * The console's Health (spec 10.1, 6.12; the Phase 4 plan's steps 7, 8 and 10), for a server the
 * team hosts itself: one page of checks, the ones that need someone first. The server's version
 * and a release waiting, its backups, its jobs, the search index, its storage, and the iPhone
 * app's build for outside testers, which expires (decision 0162).
 */

import { Archive, CircleAlert, CircleCheck, CircleX, Cpu, Database, HardDrive, type LucideIcon, RotateCcw, Search, Smartphone } from "lucide-react";
import type { ReactNode } from "react";

import { useFileSize } from "../attachments/Attachments.tsx";
import { Badge, type BadgeTone } from "../badge/Badge.tsx";
import { Button } from "../button/Button.tsx";
import { useChat } from "../chat/environment.tsx";
import { daysFrom } from "../chat/when.ts";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { ProgressBar } from "../progress/Progress.tsx";
import { useStacked } from "../shell/Column.tsx";
import { Fact } from "./Console.tsx";
import type { Health, HealthTone, StoragePart } from "./types.ts";

type Strings = ReturnType<typeof useStrings>;

const TONE_ICONS: Record<HealthTone, LucideIcon> = { good: CircleCheck, warning: CircleAlert, bad: CircleX };
const BADGE_TONES: Record<HealthTone, BadgeTone> = { good: "success", warning: "outside", bad: "danger" };

function partName(t: Strings, part: StoragePart): string {
  switch (part) {
    case "files":
      return t("console-storage-files");
    case "mail":
      return t("console-storage-mail");
    case "messages":
      return t("console-storage-messages");
    case "search":
      return t("console-storage-search");
    case "backups":
      return t("console-storage-backups");
  }
}

function toneWords(t: Strings, tone: HealthTone): string {
  switch (tone) {
    case "good":
      return t("console-health-good");
    case "warning":
      return t("console-health-warning");
    case "bad":
      return t("console-health-bad");
  }
}

/** One check: its name and how it stands, what it found, and what can be done. */
function Check({ icon: Icon, title, tone, summary, children, actions }: { readonly icon: LucideIcon; readonly title: string; readonly tone: HealthTone; readonly summary: string; readonly children?: ReactNode; readonly actions?: ReactNode }): ReactNode {
  const t = useStrings();
  const ToneIcon = TONE_ICONS[tone];
  return (
    <section className="cl-console-check" data-tone={tone} aria-label={title}>
      <div className="cl-console-check-head">
        <Icon className="cl-console-check-icon" aria-hidden="true" focusable="false" />
        <h3 className="cl-console-section-title">{title}</h3>
        <Badge tone={BADGE_TONES[tone]} icon={ToneIcon}>
          {toneWords(t, tone)}
        </Badge>
      </div>
      <p className="cl-console-check-summary">{summary}</p>
      {children}
      {actions !== undefined && <div className="cl-console-actions">{actions}</div>}
    </section>
  );
}

export interface HealthPageProps {
  readonly health: Health;
  readonly onUpgradeHelp: () => void;
  readonly onBackUp: () => void;
  readonly onBackupSettings: () => void;
  readonly onRunAgain: (job: string) => void;
}

export function HealthPage({ health, onUpgradeHelp, onBackUp, onBackupSettings, onRunAgain }: HealthPageProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const today = now();
  const words = useMailWords(today);
  const stacked = useStacked();
  const size = useFileSize();

  const backupAge = health.backups.lastGood === null ? null : -daysFrom(today, new Date(health.backups.lastGood));
  const backupTone: HealthTone = backupAge === null || backupAge > 2 ? "bad" : backupAge > 1 ? "warning" : "good";
  const jobsTone: HealthTone = health.jobs.stopped.length > 0 ? "warning" : "good";
  const indexTone: HealthTone = health.indexLag > 300 ? "bad" : health.indexLag > 30 ? "warning" : "good";
  const used = health.storage.used / health.storage.total;
  const storageTone: HealthTone = used > 0.9 ? "bad" : used > 0.75 ? "warning" : "good";
  const expiresIn = daysFrom(today, new Date(health.testflight.expires));
  const testflightTone: HealthTone = expiresIn < 7 ? "bad" : expiresIn < 14 ? "warning" : "good";

  const checks: { readonly tone: HealthTone; readonly node: ReactNode }[] = [
    {
      tone: health.upgrade === null ? "good" : "warning",
      node: (
        <Check
          key="version"
          icon={Cpu}
          title={t("console-health-version")}
          tone={health.upgrade === null ? "good" : "warning"}
          summary={health.upgrade === null ? t("console-health-current", { version: health.version }) : t("console-health-upgrade", { version: health.version, next: health.upgrade.version })}
          actions={
            health.upgrade === null ? undefined : (
              <Button variant="primary" onPress={onUpgradeHelp}>
                {t("console-health-upgrade-how")}
              </Button>
            )
          }
        >
          {health.upgrade !== null && (
            <ul className="cl-console-notes">
              {health.upgrade.notes.map((note) => (
                <li key={note}>{note}</li>
              ))}
            </ul>
          )}
        </Check>
      ),
    },
    {
      tone: backupTone,
      node: (
        <Check
          key="backups"
          icon={Archive}
          title={t("console-health-backups")}
          tone={backupTone}
          summary={health.backups.lastGood === null ? t("console-health-backups-none") : t("console-health-backups-last", { when: words.stamp(new Date(health.backups.lastGood)) })}
          actions={
            <>
              <Button onPress={onBackUp}>{t("console-health-back-up")}</Button>
              <Button variant="quiet" onPress={onBackupSettings}>
                {t("console-health-backup-settings")}
              </Button>
            </>
          }
        >
          <dl className="cl-console-facts">
            <Fact label={t("console-health-backups-schedule")}>{health.backups.schedule}</Fact>
            <Fact label={t("console-health-backups-target")}>{health.backups.target}</Fact>
            <Fact label={t("console-health-backups-kept")}>{t("console-health-backups-kept-count", { count: health.backups.kept, size: size(health.backups.size) })}</Fact>
          </dl>
        </Check>
      ),
    },
    {
      tone: jobsTone,
      node: (
        <Check key="jobs" icon={Database} title={t("console-health-jobs")} tone={jobsTone} summary={t("console-health-jobs-summary", { waiting: health.jobs.waiting, stopped: health.jobs.stopped.length })}>
          {health.jobs.stopped.length > 0 && (
            <ul className="cl-console-jobs">
              {health.jobs.stopped.map((job) => (
                <li key={job.id} className="cl-console-job">
                  <span className="cl-console-job-text">
                    <span className="cl-console-job-kind">{job.kind}</span>
                    <span className="cl-console-muted">{t("console-health-job-failed", { count: job.failures, when: words.short(new Date(job.since)) })}</span>
                    <code className="cl-console-job-error">{job.lastError}</code>
                  </span>
                  <Button icon={RotateCcw} onPress={() => onRunAgain(job.id)}>
                    {t("console-health-run-again")}
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </Check>
      ),
    },
    {
      tone: indexTone,
      node: <Check key="index" icon={Search} title={t("console-health-index")} tone={indexTone} summary={t("console-health-index-lag", { seconds: health.indexLag })} />,
    },
    {
      tone: storageTone,
      node: (
        <Check key="storage" icon={HardDrive} title={t("console-health-storage")} tone={storageTone} summary={t("console-health-storage-used", { used: size(health.storage.used), total: size(health.storage.total) })}>
          <ProgressBar label={t("console-health-storage")} value={health.storage.used} maxValue={health.storage.total} valueLabel={t("console-health-storage-percent", { percent: Math.round(used * 100) })} />
          <dl className="cl-console-facts">
            {health.storage.parts.map((p) => (
              <Fact key={p.part} label={partName(t, p.part)}>
                {size(p.bytes)}
              </Fact>
            ))}
          </dl>
        </Check>
      ),
    },
    {
      tone: testflightTone,
      node: (
        <Check
          key="testflight"
          icon={Smartphone}
          title={t("console-health-testflight")}
          tone={testflightTone}
          summary={t("console-health-testflight-expires", { build: health.testflight.build, days: expiresIn, date: words.date(new Date(health.testflight.expires)) })}
        />
      ),
    },
  ];
  const order: Record<HealthTone, number> = { bad: 0, warning: 1, good: 2 };
  const sorted = [...checks].sort((a, b) => order[a.tone] - order[b.tone]);
  const needing = checks.filter((c) => c.tone !== "good").length;
  return (
    <section className="cl-console-page" aria-label={t("console-area-health")}>
      <div className="cl-console-page-head">
        <h2 className="cl-console-title" hidden={stacked}>
          {t("console-area-health")}
        </h2>
        <span className="cl-console-muted">{needing === 0 ? t("console-health-all-good") : t("console-health-needing", { count: needing })}</span>
      </div>
      <div className="cl-console-checks">{sorted.map((c) => c.node)}</div>
    </section>
  );
}
