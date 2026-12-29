/**
 * The console's People (spec 10.1, 10.3): everyone in the org, who is invited and who has left,
 * and the person chosen: their role, groups, devices and mailboxes, and what can be done about
 * them. Disabling someone revokes every device at once; offboarding hands their work to a
 * successor (10.3). Every action is audited.
 */

import { Ban, KeyRound, Mail, Plus, UserMinus } from "lucide-react";
import type { ReactNode } from "react";

import { Avatar } from "../avatar/Avatar.tsx";
import { Badge, type BadgeTone } from "../badge/Badge.tsx";
import { Button } from "../button/Button.tsx";
import { personColor, useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { SearchField } from "../search-field/SearchField.tsx";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import { Table, TableBody, TableCell, TableColumn, TableHeader, TableRow } from "../table/Table.tsx";
import { ConsoleListPane, ConsoleSection, Fact } from "./Console.tsx";
import { DeviceRows } from "./Devices.tsx";
import type { AdminDevice, AdminPerson, OrgRole, PersonState } from "./types.ts";

type Strings = ReturnType<typeof useStrings>;

export function orgRoleName(t: Strings, role: OrgRole): string {
  switch (role) {
    case "owner":
      return t("console-role-owner");
    case "admin":
      return t("console-role-admin");
    case "auditor":
      return t("console-role-auditor");
    case "member":
      return t("console-role-member");
  }
}

function stateTone(state: PersonState): BadgeTone {
  return state === "active" ? "success" : state === "invited" ? "info" : "neutral";
}

function stateName(t: Strings, state: PersonState): string {
  switch (state) {
    case "active":
      return t("console-person-active");
    case "invited":
      return t("console-person-invited");
    case "disabled":
      return t("console-person-disabled");
  }
}

export type PeopleShown = "people" | "invited" | "left";

export interface PeopleListProps {
  readonly people: readonly AdminPerson[];
  readonly shown: PeopleShown;
  readonly onShown: (shown: PeopleShown) => void;
  readonly search: string;
  readonly onSearch: (text: string) => void;
  readonly selected: string | null;
  readonly onSelect: (person: AdminPerson) => void;
  readonly onInvite: () => void;
}

/** The org's people as a table: name and address, role, groups and when last seen. */
export function PeopleList({ people, shown, onShown, search, onSearch, selected, onSelect, onInvite }: PeopleListProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  const state: PersonState = shown === "people" ? "active" : shown === "invited" ? "invited" : "disabled";
  const needle = search.trim().toLowerCase();
  const listed = people.filter((p) => p.state === state && (needle === "" || p.name.toLowerCase().includes(needle) || p.email.includes(needle)));
  const count = (s: PersonState): number => people.filter((p) => p.state === s).length;
  return (
    <ConsoleListPane
      title={t("console-area-people")}
      action={
        <Button variant="primary" icon={Plus} onPress={onInvite}>
          {t("console-invite")}
        </Button>
      }
      tools={
        <>
          <SegmentedControl
            aria-label={t("console-people-shown")}
            options={[
              { id: "people", label: t("console-people-active", { count: count("active") }) },
              { id: "invited", label: t("console-people-invited", { count: count("invited") }) },
              { id: "left", label: t("console-people-left", { count: count("disabled") }) },
            ]}
            value={shown}
            onChange={(id) => onShown(id === "invited" ? "invited" : id === "left" ? "left" : "people")}
          />
          <SearchField label={t("console-people-search")} hideLabel placeholder={t("console-people-search")} value={search} onChange={onSearch} />
        </>
      }
    >
      <Table
        aria-label={t("console-area-people")}
        selectionMode="single"
        selectionBehavior="replace"
        selectedKeys={selected === null ? [] : [selected]}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const [key] = keys;
          const found = listed.find((p) => p.id === key);
          if (found !== undefined) onSelect(found);
        }}
      >
        <TableHeader>
          <TableColumn id="name" isRowHeader>
            {t("console-column-name")}
          </TableColumn>
          <TableColumn id="role">{t("console-column-role")}</TableColumn>
          <TableColumn id="groups">{t("console-column-groups")}</TableColumn>
          <TableColumn id="seen" align="end">
            {shown === "invited" ? t("console-column-invited") : t("console-column-seen")}
          </TableColumn>
        </TableHeader>
        <TableBody emptyMessage={t("console-people-none")}>
          {listed.map((p) => (
            <TableRow key={p.id} id={p.id} textValue={p.name}>
              <TableCell>
                <span className="cl-console-who">
                  <Avatar name={p.name} color={personColor(p.id)} size="small" decorative />
                  <span className="cl-console-who-text">
                    <span className="cl-console-who-name">{p.name}</span>
                    <span className="cl-console-who-address">{p.email}</span>
                  </span>
                </span>
              </TableCell>
              <TableCell>{orgRoleName(t, p.role)}</TableCell>
              <TableCell>
                <span className="cl-console-muted">{p.groups.join(", ")}</span>
              </TableCell>
              <TableCell align="end">
                <span className="cl-console-muted">{shown === "invited" ? words.short(new Date(p.since)) : p.lastSeen === null ? t("console-never") : words.short(new Date(p.lastSeen))}</span>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </ConsoleListPane>
  );
}

export interface PersonDetailProps {
  readonly person: AdminPerson;
  readonly devices: readonly AdminDevice[];
  readonly on: {
    readonly onRole: () => void;
    readonly onGroups: () => void;
    readonly onRecover: () => void;
    readonly onDisable: () => void;
    readonly onOffboard: () => void;
    readonly onRevoke: (device: AdminDevice) => void;
  };
}

/** The person chosen: who they are, what they belong to, their devices, and what can be done. */
export function PersonDetail({ person, devices, on }: PersonDetailProps): ReactNode {
  const t = useStrings();
  const { now } = useChat();
  const words = useMailWords(now());
  return (
    <section className="cl-console-detail-pane" aria-label={person.name}>
      <div className="cl-console-detail-head">
        <Avatar name={person.name} color={personColor(person.id)} decorative />
        <div className="cl-console-detail-names">
          <h2 className="cl-console-detail-title">{person.name}</h2>
          <span className="cl-console-muted">{person.email}</span>
        </div>
        <Badge tone={stateTone(person.state)}>{stateName(t, person.state)}</Badge>
      </div>
      <dl className="cl-console-facts">
        <Fact label={t("console-column-role")}>
          {orgRoleName(t, person.role)}
          <Button variant="quiet" onPress={on.onRole}>
            {t("console-change")}
          </Button>
        </Fact>
        <Fact label={t("console-column-groups")}>
          {person.groups.join(", ")}
          <Button variant="quiet" onPress={on.onGroups}>
            {t("console-change")}
          </Button>
        </Fact>
        <Fact label={t("console-person-mailboxes")}>{person.mailboxes.length === 0 ? t("console-none") : person.mailboxes.join(", ")}</Fact>
        <Fact label={t("console-person-joined")}>{words.date(new Date(person.since))}</Fact>
      </dl>
      <ConsoleSection title={t("console-person-devices", { count: devices.length })}>
        <DeviceRows devices={devices} onRevoke={on.onRevoke} />
      </ConsoleSection>
      <ConsoleSection title={t("console-person-actions")}>
        <div className="cl-console-actions">
          <Button icon={KeyRound} onPress={on.onRecover}>
            {t("console-person-recover")}
          </Button>
          <Button icon={Mail} onPress={on.onGroups}>
            {t("console-person-mail")}
          </Button>
          <Button variant="danger" icon={Ban} onPress={on.onDisable}>
            {t("console-person-disable")}
          </Button>
          <Button variant="danger" icon={UserMinus} onPress={on.onOffboard}>
            {t("console-person-offboard")}
          </Button>
        </div>
        <p className="cl-console-note">{t("console-person-disable-note")}</p>
      </ConsoleSection>
    </section>
  );
}
