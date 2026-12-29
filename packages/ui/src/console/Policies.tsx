/**
 * The console's Policies (spec 10.1, 10.2): the policies of features that exist, grouped, each
 * with what it does and its control. A value weaker than the safe default says so, and every
 * policy changed from its default says who changed it and when. Every change is audited.
 */

import { TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";

import { useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { Option } from "../option-list/OptionList.tsx";
import { Select } from "../select/Select.tsx";
import { useStacked } from "../shell/Column.tsx";
import { Switch } from "../switch/Switch.tsx";
import type { PolicyId, PolicyState, PolicyValue } from "./types.ts";

type Strings = ReturnType<typeof useStrings>;

const GROUPS: readonly { readonly id: string; readonly policies: readonly PolicyId[] }[] = [
  { id: "devices", policies: ["device-approval", "software-keys", "wipe-after", "max-devices"] },
  { id: "sharing", policies: ["create-spaces", "send-external", "link-previews", "read-receipts"] },
  { id: "keeping", policies: ["trash-period", "emergency-second"] },
  { id: "apps", policies: ["push-relay", "update-delay"] },
];

function groupName(t: Strings, id: string): string {
  switch (id) {
    case "devices":
      return t("console-policies-devices");
    case "sharing":
      return t("console-policies-sharing");
    case "keeping":
      return t("console-policies-keeping");
    default:
      return t("console-policies-apps");
  }
}

function policyWords(t: Strings, id: PolicyId): { readonly name: string; readonly about: string } {
  switch (id) {
    case "device-approval":
      return { name: t("console-policy-device-approval"), about: t("console-policy-device-approval-about") };
    case "software-keys":
      return { name: t("console-policy-software-keys"), about: t("console-policy-software-keys-about") };
    case "wipe-after":
      return { name: t("console-policy-wipe-after"), about: t("console-policy-wipe-after-about") };
    case "max-devices":
      return { name: t("console-policy-max-devices"), about: t("console-policy-max-devices-about") };
    case "create-spaces":
      return { name: t("console-policy-create-spaces"), about: t("console-policy-create-spaces-about") };
    case "send-external":
      return { name: t("console-policy-send-external"), about: t("console-policy-send-external-about") };
    case "link-previews":
      return { name: t("console-policy-link-previews"), about: t("console-policy-link-previews-about") };
    case "read-receipts":
      return { name: t("console-policy-read-receipts"), about: t("console-policy-read-receipts-about") };
    case "trash-period":
      return { name: t("console-policy-trash-period"), about: t("console-policy-trash-period-about") };
    case "emergency-second":
      return { name: t("console-policy-emergency-second"), about: t("console-policy-emergency-second-about") };
    case "push-relay":
      return { name: t("console-policy-push-relay"), about: t("console-policy-push-relay-about") };
    case "update-delay":
      return { name: t("console-policy-update-delay"), about: t("console-policy-update-delay-about") };
  }
}

/** The choices of a policy that takes one. */
function choices(t: Strings, id: PolicyId): readonly { readonly id: string; readonly label: string }[] {
  switch (id) {
    case "create-spaces":
      return [
        { id: "members", label: t("console-choice-members") },
        { id: "admins", label: t("console-choice-admins") },
      ];
    case "send-external":
      return [
        { id: "mailboxes", label: t("console-choice-mailboxes") },
        { id: "role-mailboxes", label: t("console-choice-role-mailboxes") },
        { id: "nobody", label: t("console-choice-nobody") },
      ];
    case "max-devices":
      return [
        { id: "none", label: t("console-choice-no-limit") },
        { id: "3", label: "3" },
        { id: "5", label: "5" },
      ];
    case "update-delay":
      return [
        { id: "none", label: t("console-choice-no-delay") },
        { id: "3", label: t("console-days", { count: 3 }) },
        { id: "7", label: t("console-days", { count: 7 }) },
      ];
    default:
      return [];
  }
}

const DAYS = [7, 14, 30, 60, 90];

function Control({ id, name, value, onChange }: { readonly id: PolicyId; readonly name: string; readonly value: PolicyValue; readonly onChange: (value: PolicyValue) => void }): ReactNode {
  const t = useStrings();
  switch (value.kind) {
    case "switch":
      return (
        <Switch aria-label={name} isSelected={value.on} onChange={(on) => onChange({ kind: "switch", on })}>
          {null}
        </Switch>
      );
    case "days":
      return (
        <Select label={name} hideLabel selectedKey={value.days === null ? "never" : String(value.days)} onSelectionChange={(key) => onChange({ kind: "days", days: key === "never" ? null : Number(key) })}>
          {[
            ...(id === "wipe-after" ? [<Option key="never" id="never">{t("console-choice-never")}</Option>] : []),
            ...DAYS.map((d) => (
              <Option key={d} id={String(d)}>
                {t("console-days", { count: d })}
              </Option>
            )),
          ]}
        </Select>
      );
    case "choice":
      return (
        <Select label={name} hideLabel selectedKey={value.choice} onSelectionChange={(key) => onChange({ kind: "choice", choice: String(key) })}>
          {choices(t, id).map((c) => (
            <Option key={c.id} id={c.id}>
              {c.label}
            </Option>
          ))}
        </Select>
      );
  }
}

export interface PoliciesPageProps {
  readonly policies: readonly PolicyState[];
  readonly onChange: (id: PolicyId, value: PolicyValue) => void;
}

export function PoliciesPage({ policies, onChange }: PoliciesPageProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const stacked = useStacked();
  return (
    <section className="cl-console-page" aria-label={t("console-area-policies")}>
      <div className="cl-console-page-head">
        <h2 className="cl-console-title" hidden={stacked}>
          {t("console-area-policies")}
        </h2>
        <span className="cl-console-muted">{t("console-policies-audited")}</span>
      </div>
      {GROUPS.map((group) => (
        <section key={group.id} className="cl-console-policy-group" aria-label={groupName(t, group.id)}>
          <h3 className="cl-console-section-title">{groupName(t, group.id)}</h3>
          <ul className="cl-console-policies">
            {group.policies.map((id) => {
              const policy = policies.find((p) => p.id === id);
              if (policy === undefined) return null;
              const { name, about } = policyWords(t, id);
              return (
                <li key={id} className="cl-console-policy" data-weaker={policy.weaker || undefined}>
                  <div className="cl-console-policy-text">
                    <span className="cl-console-policy-name">{name}</span>
                    <span className="cl-console-muted">{about}</span>
                    {policy.weaker && (
                      <span className="cl-console-policy-warning">
                        <TriangleAlert className="cl-console-policy-warning-icon" aria-hidden="true" focusable="false" />
                        {t("console-policy-weaker")}
                      </span>
                    )}
                    {policy.changed !== null && (
                      <span className="cl-console-policy-changed">{t("console-policy-changed", { name: person(policy.changed.by).name, date: words.date(new Date(policy.changed.at)) })}</span>
                    )}
                  </div>
                  <div className="cl-console-policy-control">
                    <Control id={id} name={name} value={policy.value} onChange={(value) => onChange(id, value)} />
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      ))}
    </section>
  );
}
