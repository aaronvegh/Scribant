/**
 * The console's Spaces (spec 10.1, 4.11, 8.2): every space, with its Managers, size and
 * activity, and the space chosen, to appoint Managers or archive it. An Admin sees a space's
 * metadata, never what is in it (4.11).
 */

import { Archive, ArchiveRestore, Plus } from "lucide-react";
import type { ReactNode } from "react";
import { useLocale } from "react-aria";

import { useFileSize } from "../attachments/Attachments.tsx";
import { Avatar } from "../avatar/Avatar.tsx";
import { Badge } from "../badge/Badge.tsx";
import { Button } from "../button/Button.tsx";
import { personColor, useChat } from "../chat/environment.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import { Table, TableBody, TableCell, TableColumn, TableHeader, TableRow } from "../table/Table.tsx";
import { ConsoleListPane, ConsoleSection, Fact } from "./Console.tsx";
import type { AdminSpace } from "./types.ts";

export interface SpacesListProps {
  readonly spaces: readonly AdminSpace[];
  readonly archived: boolean;
  readonly onArchived: (archived: boolean) => void;
  readonly selected: string | null;
  readonly onSelect: (space: AdminSpace) => void;
  readonly onCreate: () => void;
}

/** Every space: its name and Managers, its size and how busy it has been. */
export function SpacesList({ spaces, archived, onArchived, selected, onSelect, onCreate }: SpacesListProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  const size = useFileSize();
  const listed = spaces.filter((s) => s.archived === archived);
  return (
    <ConsoleListPane
      title={t("console-area-spaces")}
      action={
        <Button variant="primary" icon={Plus} onPress={onCreate}>
          {t("console-space-new")}
        </Button>
      }
      tools={
        <SegmentedControl
          aria-label={t("console-spaces-shown")}
          options={[
            { id: "open", label: t("console-spaces-open", { count: spaces.filter((s) => !s.archived).length }) },
            { id: "archived", label: t("console-spaces-archived", { count: spaces.filter((s) => s.archived).length }) },
          ]}
          value={archived ? "archived" : "open"}
          onChange={(id) => onArchived(id === "archived")}
        />
      }
    >
      <Table
        aria-label={t("console-area-spaces")}
        selectionMode="single"
        selectionBehavior="replace"
        selectedKeys={selected === null ? [] : [selected]}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const [key] = keys;
          const found = listed.find((s) => s.id === key);
          if (found !== undefined) onSelect(found);
        }}
      >
        <TableHeader>
          <TableColumn id="name" isRowHeader>
            {t("console-column-name")}
          </TableColumn>
          <TableColumn id="managers">{t("console-column-managers")}</TableColumn>
          <TableColumn id="size" align="end">
            {t("console-column-size")}
          </TableColumn>
          <TableColumn id="active" align="end">
            {t("console-column-active")}
          </TableColumn>
        </TableHeader>
        <TableBody emptyMessage={t("console-spaces-none")}>
          {listed.map((s) => (
            <TableRow key={s.id} id={s.id} textValue={s.name}>
              <TableCell>
                <span className="cl-console-who-text">
                  <span className="cl-console-who-name">{s.name}</span>
                  <span className="cl-console-who-address">{t("console-space-counts", { members: s.members, items: s.items })}</span>
                </span>
              </TableCell>
              <TableCell>
                <span className="cl-console-avatars">
                  {s.managers.map((id) => {
                    const p = person(id);
                    return <Avatar key={id} name={p.name} color={p.color} size="small" />;
                  })}
                </span>
              </TableCell>
              <TableCell align="end">
                <span className="cl-console-muted">{size(s.size)}</span>
              </TableCell>
              <TableCell align="end">
                <span className="cl-console-muted">{words.short(new Date(s.lastActive))}</span>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </ConsoleListPane>
  );
}

export interface SpaceDetailProps {
  readonly space: AdminSpace;
  readonly onManagers: () => void;
  readonly onRename: () => void;
  readonly onArchive: () => void;
}

/** The space chosen: who manages it and who may see it, how big and busy it is, archiving it. */
export function SpaceDetail({ space, onManagers, onRename, onArchive }: SpaceDetailProps): ReactNode {
  const t = useStrings();
  const { locale } = useLocale();
  const number = new Intl.NumberFormat(locale);
  const { person, now } = useChat();
  const words = useMailWords(now());
  const size = useFileSize();
  return (
    <section className="cl-console-detail-pane" aria-label={space.name}>
      <div className="cl-console-detail-head">
        <div className="cl-console-detail-names">
          <h2 className="cl-console-detail-title">{space.name}</h2>
          <span className="cl-console-muted">{t("console-space-created", { date: words.date(new Date(space.created)) })}</span>
        </div>
        {space.archived && <Badge>{t("console-space-archived")}</Badge>}
      </div>
      <ConsoleSection
        title={t("console-space-managers", { count: space.managers.length })}
        action={
          <Button variant="quiet" onPress={onManagers}>
            {t("console-change")}
          </Button>
        }
      >
        <ul className="cl-console-people">
          {space.managers.map((id) => {
            const p = person(id);
            return (
              <li key={id} className="cl-console-who">
                <Avatar name={p.name} color={personColor(id)} size="small" decorative />
                <span className="cl-console-who-name">{p.name}</span>
              </li>
            );
          })}
        </ul>
      </ConsoleSection>
      <dl className="cl-console-facts">
        <Fact label={t("console-space-audience")}>{space.audience.join(", ")}</Fact>
        <Fact label={t("console-space-members")}>{number.format(space.members)}</Fact>
        <Fact label={t("console-space-items")}>{number.format(space.items)}</Fact>
        <Fact label={t("console-column-size")}>{size(space.size)}</Fact>
        <Fact label={t("console-space-activity")}>{t("console-space-activity-count", { count: space.activity })}</Fact>
        <Fact label={t("console-column-active")}>{words.stamp(new Date(space.lastActive))}</Fact>
      </dl>
      <p className="cl-console-note">{t("console-space-metadata")}</p>
      <div className="cl-console-actions">
        <Button onPress={onRename}>{t("console-space-rename")}</Button>
        <Button variant={space.archived ? "secondary" : "danger"} icon={space.archived ? ArchiveRestore : Archive} onPress={onArchive}>
          {space.archived ? t("console-space-restore") : t("console-space-archive")}
        </Button>
      </div>
      {!space.archived && <p className="cl-console-note">{t("console-space-archive-note")}</p>}
    </section>
  );
}
