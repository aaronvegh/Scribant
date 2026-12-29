import type { Meta, StoryObj } from "@storybook/react-vite";
import { useMemo, useState } from "react";
import type { SortDescriptor } from "react-aria-components";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { bugs, manyBugs, type Bug } from "../collection/fixtures.tsx";
import { Table, TableBody, TableCell, TableColumn, TableHeader, TableRow, type TableProps } from "./Table.tsx";

function sorted(rows: readonly Bug[], descriptor: SortDescriptor): Bug[] {
  const column = descriptor.column as keyof Bug;
  const order = [...rows].sort((a, b) => (a[column] < b[column] ? -1 : a[column] > b[column] ? 1 : 0));
  return descriptor.direction === "descending" ? order.reverse() : order;
}

function BugTable({ rows, emptyMessage, ...props }: TableProps & { readonly rows: readonly Bug[]; readonly emptyMessage?: string }) {
  const [sort, setSort] = useState<SortDescriptor>({ column: "id", direction: "ascending" });
  const items = useMemo(() => sorted(rows, sort), [rows, sort]);
  return (
    <Table aria-label="Bugs" {...props} sortDescriptor={sort} onSortChange={setSort}>
      <TableHeader>
        <TableColumn id="id" allowsSorting align="end">
          Number
        </TableColumn>
        <TableColumn id="title" isRowHeader allowsSorting>
          Title
        </TableColumn>
        <TableColumn id="severity" allowsSorting>
          Severity
        </TableColumn>
        <TableColumn id="assignee">Assignee</TableColumn>
        <TableColumn id="age" allowsSorting align="end">
          Days open
        </TableColumn>
      </TableHeader>
      <TableBody items={items} {...(emptyMessage === undefined ? {} : { emptyMessage })}>
        {(bug) => (
          <TableRow id={bug.id}>
            <TableCell align="end">{bug.id}</TableCell>
            <TableCell>{bug.title}</TableCell>
            <TableCell>{bug.severity}</TableCell>
            <TableCell>{bug.assignee}</TableCell>
            <TableCell align="end">{bug.age}</TableCell>
          </TableRow>
        )}
      </TableBody>
    </Table>
  );
}

const meta = {
  title: "Components/Table",
  component: BugTable,
  args: { rows: bugs, onSelectionChange: fn(), onRowAction: fn() },
  parameters: { surface: "tile" },
} satisfies Meta<typeof BugTable>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Sorting: a press on a sortable heading sorts by it, and a second press reverses the order. */
export const Bugs: Story = {
  play: async ({ canvas }) => {
    const table = canvas.getByRole("grid", { name: "Bugs" });
    const titles = () => within(table).getAllByRole("rowheader").map((cell) => cell.textContent);
    await expect(titles()[0]).toBe("Night shift chip colour too faint");
    const age = within(table).getByRole("columnheader", { name: "Days open" });
    await userEvent.click(age);
    await expect(age).toHaveAttribute("aria-sort", "ascending");
    await expect(titles()[0]).toBe("Export times out for large spaces");
    await userEvent.click(age);
    await expect(age).toHaveAttribute("aria-sort", "descending");
    await expect(titles()[0]).toBe("Night shift chip colour too faint");
  },
};

/** Multiple selection: a checkbox on each row, and one in the header for all of them. */
export const Selection: Story = {
  args: { selectionMode: "multiple", defaultSelectedKeys: [398] },
  play: async ({ args, canvas }) => {
    const selectAll = canvas.getByRole("checkbox", { name: "Select All" });
    await expect(selectAll).toBePartiallyChecked();
    await userEvent.click(selectAll);
    await expect(selectAll).toBeChecked();
    await expect(args.onSelectionChange).toHaveBeenLastCalledWith("all");
    await userEvent.click(selectAll);
    const rows = canvas.getAllByRole("checkbox").filter((box) => box !== selectAll);
    await expect(rows).toHaveLength(bugs.length);
    await userEvent.click(rows[3] ?? selectAll);
    await expect(rows[3]).toBeChecked();
  },
};

/** Opening a row runs the table's row action. */
export const RowAction: Story = {
  parameters: { screenshots: false },
  play: async ({ args, canvas }) => {
    await userEvent.click(canvas.getByRole("rowheader", { name: "Thread pane loses scroll position" }));
    await expect(args.onRowAction).toHaveBeenLastCalledWith(405);
  },
};

export const Empty: Story = {
  args: { rows: [], emptyMessage: "No bugs match these filters" },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("No bugs match these filters")).toBeVisible();
  },
};

/** 5,000 bugs, virtualized: only the rows on screen are in the page, with the header held (spec 9.4). */
export const Virtualized: Story = {
  args: { rows: manyBugs(5_000), virtualized: true, selectionMode: "single" },
  decorators: [
    (Story) => (
      <div style={{ blockSize: "24em" }}>
        <Story />
      </div>
    ),
  ],
  play: async ({ canvas }) => {
    const table = canvas.getByRole("grid", { name: "Bugs" });
    await expect(table).toHaveAttribute("aria-rowcount", "5001");
    await expect(within(table).getAllByRole("row").length).toBeLessThan(40);
    await userEvent.click(within(table).getByRole("rowheader", { name: "Bug 1" }));
    await userEvent.keyboard("{Control>}{End}{/Control}");
    await waitFor(() => expect(within(table).getByRole("rowheader", { name: "Bug 5000" })).toBeVisible());
    await userEvent.keyboard("{Control>}{Home}{/Control}");
    await waitFor(() => expect(within(table).getByRole("rowheader", { name: "Bug 1" })).toBeVisible());
  },
};
