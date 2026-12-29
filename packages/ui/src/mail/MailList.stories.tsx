import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { withChat } from "../chat/fixtures.tsx";
import { at, JONAS, navigation, row, rows } from "./fixtures.tsx";
import type { MailListActions } from "./MailListMenu.tsx";
import { MailListPane } from "./MailListPane.tsx";
import type { MailFolder, MailRow } from "./types.ts";

const actions = {
  onReply: fn(),
  onForward: fn(),
  onRead: fn(),
  onStar: fn(),
  onMove: fn(),
  onLabel: fn(),
  onDelete: fn(),
} satisfies MailListActions;
const chosen = fn();
const opened = fn();

/** Holds what is chosen, as the app does. */
function Demo({ list, initial, shown = rows }: { list: MailFolder; initial: readonly string[]; shown?: readonly MailRow[] }): ReactNode {
  const [selected, setSelected] = useState(initial);
  return (
    <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", blockSize: "640px" }}>
      <MailListPane
        title={list.kind === "trash" ? "Trash" : "Inbox"}
        rows={shown}
        selected={selected}
        onSelect={(next) => {
          chosen(next.map((r) => r.conversation));
          setSelected(next.map((r) => r.conversation));
        }}
        onOpen={(row) => opened(row.conversation)}
        list={list}
        actions={actions}
        folders={navigation.folders}
        labels={navigation.labels}
        draggable
      />
    </div>
  );
}

const meta = {
  title: "Mail/List",
  component: Demo,
  decorators: [withChat],
  args: { list: { kind: "inbox" }, initial: [] },
  parameters: { surface: "tile" },
  beforeEach: () => {
    for (const action of Object.values(actions)) action.mockClear();
    chosen.mockClear();
    opened.mockClear();
  },
} satisfies Meta<typeof Demo>;

export default meta;
type Story = StoryObj<typeof meta>;

const rowsIn = (canvas: { getByRole: (role: string, options: object) => HTMLElement }) =>
  within(canvas.getByRole("grid", { name: /^Conversations in/ })).getAllByRole("row");

/**
 * The Mac's way to choose (decision 0080): a click chooses one, ⇧-arrow and ⇧-click grow a run
 * from it, and ⌘-click (Ctrl off a Mac) adds or takes one away.
 */
export const ChoosingSeveral: Story = {
  play: async ({ canvas }) => {
    // One session, so that a key held down holds for the clicks after it.
    const user = userEvent.setup();
    const shown = rowsIn(canvas);
    await user.click(within(shown[0] as HTMLElement).getByText("Contract renewal: two clauses to settle"));
    await expect(chosen).toHaveBeenLastCalledWith(["m1"]);
    await user.keyboard("{Shift>}{ArrowDown}{ArrowDown}{/Shift}");
    await expect(chosen).toHaveBeenLastCalledWith(["m1", "m2", "m3"]);
    const toggle = /Mac/.test(navigator.platform) ? "Meta" : "Control";
    await user.keyboard(`{${toggle}>}`);
    await user.click(within(shown[1] as HTMLElement).getByText("Q4 roadmap review"));
    await user.keyboard(`{/${toggle}}`);
    await expect(chosen).toHaveBeenLastCalledWith(["m1", "m3"]);
    await user.keyboard(`{${toggle}>}`);
    await user.click(within(shown[4] as HTMLElement).getByText("Welcome to the team, Maya"));
    await user.keyboard(`{/${toggle}}`);
    await expect(chosen).toHaveBeenLastCalledWith(["m1", "m3", "m5"]);

    // ⇧-click runs from the row clicked last to the one clicked now, after the list has been
    // given back what it chose.
    await user.click(within(shown[1] as HTMLElement).getByText("Q4 roadmap review"));
    await expect(chosen).toHaveBeenLastCalledWith(["m2"]);
    await user.keyboard("{Shift>}");
    await user.click(within(shown[3] as HTMLElement).getByText("Invoice 2026-118"));
    await user.keyboard("{/Shift}");
    await expect(chosen).toHaveBeenLastCalledWith(["m2", "m3", "m4"]);
  },
};

/** A right-click on what is chosen offers what can be done to all of it; Delete moves it to the Trash, and the next row is chosen. */
export const RightClickAndDelete: Story = {
  args: { initial: ["m2", "m3"] },
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    const user = userEvent.setup();
    const shown = rowsIn(canvas);
    await user.pointer({ keys: "[MouseRight]", target: within(shown[1] as HTMLElement).getByText("Q4 roadmap review") });
    const menu = await within(document.body).findByRole("menu", { name: "Actions for 2 conversations" });
    // Several chosen: no Reply or Forward; one is unread, so Mark read.
    await expect(within(menu).queryByRole("menuitem", { name: "Reply" })).toBeNull();
    await user.click(within(menu).getByRole("menuitem", { name: "Mark read" }));
    await expect(actions.onRead).toHaveBeenCalledWith([expect.objectContaining({ conversation: "m2" }), expect.objectContaining({ conversation: "m3" })], true);

    // Delete, from the keyboard: both go, and the row after them is chosen.
    await user.click(within(shown[2] as HTMLElement).getByText("Offsite: travel and rooms"));
    await user.keyboard("{Shift>}{ArrowUp}{/Shift}{Backspace}");
    await expect(actions.onDelete).toHaveBeenCalledWith([expect.objectContaining({ conversation: "m2" }), expect.objectContaining({ conversation: "m3" })]);
    await expect(chosen).toHaveBeenLastCalledWith(["m4"]);
  },
};

/** A right-click on one row: Reply, Forward, and Move to a folder. */
export const OneRowsMenu: Story = {
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    const shown = rowsIn(canvas);
    await userEvent.pointer({ keys: "[MouseRight]", target: within(shown[3] as HTMLElement).getByText("Invoice 2026-118") });
    await expect(chosen).toHaveBeenLastCalledWith(["m4"]);
    const menu = await within(document.body).findByRole("menu", { name: "Actions for this conversation" });
    await expect(within(menu).getByRole("menuitem", { name: "Reply" })).toBeInTheDocument();
    await userEvent.click(within(menu).getByRole("menuitem", { name: "Move to" }));
    const folders = await within(document.body).findAllByRole("menu");
    const submenu = folders.at(-1) as HTMLElement;
    await userEvent.click(within(submenu).getByRole("menuitem", { name: "Receipts" }));
    await expect(actions.onMove).toHaveBeenCalledWith([expect.objectContaining({ conversation: "m4" })], "f-receipts");
  },
};

/** In the Trash, Delete asks first, since it is for good; so does emptying it. */
export const Trash: Story = {
  args: { list: { kind: "trash" }, initial: ["m1"] },
  parameters: { overlay: true },
  play: async ({ canvas }) => {
    const shown = rowsIn(canvas);
    await userEvent.click(within(shown[0] as HTMLElement).getByText("Contract renewal: two clauses to settle"));
    await userEvent.keyboard("{Backspace}");
    const asked = await within(document.body).findByRole("alertdialog", { name: "Delete this conversation permanently?" });
    await expect(actions.onDelete).not.toHaveBeenCalled();
    await userEvent.click(within(asked).getByRole("button", { name: "Delete" }));
    await expect(actions.onDelete).toHaveBeenCalledWith([expect.objectContaining({ conversation: "m1" })]);

    await userEvent.click(canvas.getByRole("button", { name: "Empty Trash" }));
    const emptying = await within(document.body).findByRole("alertdialog", { name: "Empty the Trash?" });
    await userEvent.click(within(emptying).getByRole("button", { name: "Cancel" }));
    await expect(actions.onDelete).toHaveBeenCalledTimes(1);
  },
};

/** A double-click or Return opens a conversation in a window of its own, as Mac mail does. */
export const OpeningInAWindow: Story = {
  parameters: { screenshots: false },
  play: async ({ canvas }) => {
    const user = userEvent.setup();
    const shown = rowsIn(canvas);
    await user.dblClick(within(shown[1] as HTMLElement).getByText("Q4 roadmap review"));
    await expect(opened).toHaveBeenLastCalledWith("m2");
    await user.keyboard("{ArrowDown}{Enter}");
    await expect(opened).toHaveBeenLastCalledWith("m3");
    await expect(opened).toHaveBeenCalledTimes(2);
  },
};

/**
 * Mail with someone outside: marked Outside though a teammate wrote its newest message, so a
 * conversation with a customer stands out in the list (decision 0101).
 */
export const OutsideConversation: Story = {
  args: {
    shown: [
      row({ conversation: "o1", from: JONAS, subject: "Re: Pilot kickoff next Tuesday", snippet: "I'll send the proposal over this afternoon.", at: at(9, 40), count: 2, outside: true }),
      ...rows.slice(1, 3),
    ],
  },
  play: async ({ canvas }) => {
    const [outside, inside] = rowsIn(canvas);
    await expect(within(outside!).getByText("Outside")).toBeInTheDocument();
    await expect(within(inside!).queryByText("Outside")).toBeNull();
  },
};

/** A finger's pointer event, as WebKit sends it. */
function finger(target: EventTarget, type: string, clientX: number, clientY: number): void {
  target.dispatchEvent(new PointerEvent(type, { clientX, clientY, bubbles: true, cancelable: true, composed: true, pointerId: 9, pointerType: "touch", isPrimary: true, button: 0, buttons: type === "pointerup" ? 0 : 1 }));
}

const frame = (): Promise<unknown> => new Promise((resolve) => requestAnimationFrame(resolve));
const settle = (): Promise<unknown> => new Promise((resolve) => setTimeout(resolve, 400));

/**
 * Draws a finger `by` across `row` from its middle, a frame a step. A slow one rests before it
 * lifts, and only opens; a quick one is a flick.
 */
async function swipe(row: HTMLElement, by: number, slow = true): Promise<void> {
  const box = row.getBoundingClientRect();
  const y = box.top + box.height / 2;
  const x = box.left + box.width / 2;
  finger(row, "pointerdown", x, y);
  const steps = 12;
  for (let step = 1; step <= steps; step += 1) {
    finger(row, "pointermove", x + (by * step) / steps, y);
    await frame();
  }
  if (slow) {
    await new Promise((resolve) => setTimeout(resolve, 120));
    finger(row, "pointermove", x + by, y);
    finger(row, "pointermove", x + by, y);
  }
  finger(row, "pointerup", x + by, y);
}

/**
 * Under touch a row swipes as in Apple's Mail (decision 0146). Part of the way from the
 * trailing edge, it opens on Archive, Delete and Star, and a tap on Star stars it; nothing is
 * opened, and a finger drawn down instead scrolls. Left open on its buttons for the picture.
 */
export const SwipingARow: Story = {
  parameters: { sizeClasses: ["iphone"], playSize: "iphone" },
  play: async ({ canvas }) => {
    const [first, second] = rowsIn(canvas) as [HTMLElement, HTMLElement];
    await swipe(first, -150);
    const star = await within(first).findByRole("button", { name: "Star" });
    await expect(within(first).getByRole("button", { name: "Archive" })).toBeVisible();
    await expect(within(first).getByRole("button", { name: "Delete" })).toBeVisible();
    await settle();
    await userEvent.click(star);
    await expect(actions.onStar).toHaveBeenCalledWith([expect.objectContaining({ conversation: "m1" })], true);
    await waitFor(() => expect(within(first).queryByRole("button", { name: "Star" })).toBeNull());
    await expect(chosen).not.toHaveBeenCalled();

    // A finger drawn down is not a swipe.
    const box = second.getBoundingClientRect();
    finger(second, "pointerdown", box.left + 100, box.top + 10);
    finger(second, "pointermove", box.left + 104, box.top + 40);
    finger(second, "pointermove", box.left + 130, box.top + 80);
    finger(second, "pointercancel", box.left + 130, box.top + 80);
    await frame();
    await expect(within(second).queryByRole("button", { name: "Archive" })).toBeNull();

    // Left open for the picture.
    await swipe(second, -150);
    await within(second).findByRole("button", { name: "Archive" });
    await settle();
  },
};

/**
 * A full swipe runs the action at the edge: from the trailing edge Archive, after the row slides
 * away, and from the leading edge Read or Unread. A tap on an open row closes it, and opens nothing.
 */
export const FullSwipes: Story = {
  parameters: { sizeClasses: ["iphone"], playSize: "iphone", screenshots: false },
  play: async ({ canvas }) => {
    const [first, second] = rowsIn(canvas) as [HTMLElement, HTMLElement];
    await swipe(first, -first.getBoundingClientRect().width * 0.9);
    await waitFor(() => expect(actions.onMove).toHaveBeenCalledWith([expect.objectContaining({ conversation: "m1" })], "archive"));

    await swipe(second, second.getBoundingClientRect().width * 0.8);
    await waitFor(() => expect(actions.onRead).toHaveBeenCalledWith([expect.objectContaining({ conversation: "m2" })], true));

    await swipe(second, -150);
    await within(second).findByRole("button", { name: "Delete" });
    await settle();
    await userEvent.click(within(second).getByText("Q4 roadmap review"));
    await waitFor(() => expect(within(second).queryByRole("button", { name: "Delete" })).toBeNull());
    await expect(chosen).not.toHaveBeenCalled();
    await expect(actions.onDelete).not.toHaveBeenCalled();
  },
};

/** In the Trash, Move to Inbox is at the edge, and Delete asks before it deletes for good. */
export const SwipingInTheTrash: Story = {
  args: { list: { kind: "trash" } },
  parameters: { sizeClasses: ["iphone"], playSize: "iphone", screenshots: false, overlay: true },
  play: async ({ canvas }) => {
    const [first] = rowsIn(canvas) as [HTMLElement];
    await swipe(first, -150);
    await expect(await within(first).findByRole("button", { name: "Inbox" })).toBeVisible();
    await expect(within(first).queryByRole("button", { name: "Star" })).toBeNull();
    await settle();
    await userEvent.click(within(first).getByRole("button", { name: "Delete" }));
    const asked = await within(document.body).findByRole("alertdialog", { name: "Delete this conversation permanently?" });
    await expect(actions.onDelete).not.toHaveBeenCalled();
    await userEvent.click(within(asked).getByRole("button", { name: "Delete" }));
    await expect(actions.onDelete).toHaveBeenCalledWith([expect.objectContaining({ conversation: "m1" })]);
  },
};
