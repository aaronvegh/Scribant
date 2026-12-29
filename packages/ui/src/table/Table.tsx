/**
 * A table: bugs, files, people (spec 9.2). React Aria gives arrow keys between cells, sorting by a
 * column, single or multiple selection with a checkbox per row, and an action when a row is
 * opened. The header stays in view while the rows scroll.
 *
 * A long table sets `virtualized`, so that only the rows on screen are drawn (spec 9.4). A
 * virtualized table fills its container's height, so the container gives it one.
 *
 *     <Table aria-label="Bugs" selectionMode="multiple" sortDescriptor={…} onSortChange={…}>
 *       <TableHeader>
 *         <TableColumn id="title" isRowHeader allowsSorting>Title</TableColumn>
 *         <TableColumn id="severity">Severity</TableColumn>
 *       </TableHeader>
 *       <TableBody items={bugs} emptyMessage="No bugs">
 *         {(bug) => <TableRow><TableCell>{bug.title}</TableCell><TableCell>{bug.severity}</TableCell></TableRow>}
 *       </TableBody>
 *     </Table>
 */

import { ArrowDown, ArrowUp } from "lucide-react";
import type { ReactNode } from "react";
import {
  Cell as AriaCell,
  Collection,
  Column as AriaColumn,
  Row as AriaRow,
  Table as AriaTable,
  TableBody as AriaTableBody,
  TableHeader as AriaTableHeader,
  TableLayout,
  useTableOptions,
  Virtualizer,
  type CellProps as AriaCellProps,
  type ColumnProps as AriaColumnProps,
  type RowProps as AriaRowProps,
  type TableBodyProps as AriaTableBodyProps,
  type TableHeaderProps as AriaTableHeaderProps,
  type TableProps as AriaTableProps,
} from "react-aria-components";

import { SelectionCheckbox } from "../collection/SelectionCheckbox.tsx";

import "../controls.css";
import "./table.css";

/** Row and heading heights before they are measured, for the virtualizer. */
const ESTIMATED_ROW = 40;
const ESTIMATED_HEADING = 36;

export interface TableProps extends Omit<AriaTableProps, "className" | "style"> {
  /** Draw only the rows on screen. The table then fills its container's height. */
  readonly virtualized?: boolean;
}

export function Table({ virtualized = false, ...props }: TableProps): ReactNode {
  const table = <AriaTable {...props} className="cl-table" data-virtualized={virtualized || undefined} />;
  return virtualized ? (
    <Virtualizer layout={TableLayout} layoutOptions={{ estimatedRowHeight: ESTIMATED_ROW, estimatedHeadingHeight: ESTIMATED_HEADING }}>
      {table}
    </Virtualizer>
  ) : (
    <div className="cl-table-scroll">{table}</div>
  );
}

/** Whether rows show a checkbox to select them: only for multiple selection by toggling. */
function useSelectionColumn(): boolean {
  const { selectionMode, selectionBehavior } = useTableOptions();
  return selectionMode === "multiple" && selectionBehavior === "toggle";
}

export interface TableHeaderProps<T extends object> extends Omit<AriaTableHeaderProps<T>, "className" | "style"> {}

export function TableHeader<T extends object>({ columns, children, ...props }: TableHeaderProps<T>): ReactNode {
  const selection = useSelectionColumn();
  return (
    <AriaTableHeader {...props} className="cl-table-header">
      {selection && (
        <AriaColumn className="cl-table-column cl-table-selection">
          <SelectionCheckbox />
        </AriaColumn>
      )}
      <Collection {...(columns === undefined ? {} : { items: columns })}>{children}</Collection>
    </AriaTableHeader>
  );
}

export interface TableColumnProps extends Omit<AriaColumnProps, "className" | "style" | "children"> {
  readonly children: string;
  /** `end` for numbers and dates, so their digits line up. */
  readonly align?: "start" | "end";
}

export function TableColumn({ children, align = "start", ...props }: TableColumnProps): ReactNode {
  return (
    <AriaColumn {...props} className="cl-table-column" data-align={align}>
      {({ allowsSorting, sortDirection }) => (
        <span className="cl-table-column-content">
          {children}
          {allowsSorting && sortDirection !== undefined && (
            <span className="cl-table-sort" aria-hidden="true">
              {sortDirection === "ascending" ? <ArrowUp /> : <ArrowDown />}
            </span>
          )}
        </span>
      )}
    </AriaColumn>
  );
}

export interface TableBodyProps<T extends object> extends Omit<AriaTableBodyProps<T>, "className" | "style" | "renderEmptyState"> {
  /** What the table says when it has no rows. */
  readonly emptyMessage?: string;
}

export function TableBody<T extends object>({ emptyMessage, ...props }: TableBodyProps<T>): ReactNode {
  return (
    <AriaTableBody<T>
      {...props}
      className="cl-table-body"
      {...(emptyMessage === undefined ? {} : { renderEmptyState: () => <div className="cl-collection-empty">{emptyMessage}</div> })}
    />
  );
}

export interface TableRowProps<T extends object> extends Omit<AriaRowProps<T>, "className" | "style"> {}

export function TableRow<T extends object>({ columns, children, ...props }: TableRowProps<T>): ReactNode {
  const selection = useSelectionColumn();
  return (
    <AriaRow<T> {...props} className="cl-table-row">
      {selection && (
        <AriaCell className="cl-table-cell cl-table-selection">
          <SelectionCheckbox />
        </AriaCell>
      )}
      <Collection {...(columns === undefined ? {} : { items: columns })}>{children}</Collection>
    </AriaRow>
  );
}

export interface TableCellProps extends Omit<AriaCellProps, "className" | "style"> {
  /** `end` for numbers and dates, matching their column. */
  readonly align?: "start" | "end";
}

export function TableCell({ align = "start", ...props }: TableCellProps): ReactNode {
  return <AriaCell {...props} className="cl-table-cell" data-align={align} />;
}
