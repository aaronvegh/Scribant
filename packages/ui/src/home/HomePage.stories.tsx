import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bug, FileText, House, Mail, MessageCircle } from "lucide-react";
import { expect, fn, userEvent, within } from "storybook/test";

import { Column } from "../shell/Column.tsx";
import { at, NOW } from "../chat/fixtures.tsx";
import { apps, budget, chat, data, design, invoice, jonas, plan } from "./fixtures.tsx";
import { HomePage } from "./HomePage.tsx";
import type { HomeConversation, HomeData, HomeDocument, HomeIssue, HomeMailItem, HomeOrg } from "./types.ts";

const open = fn();

const meta = {
  title: "Home/Page",
  component: HomePage,
  decorators: [
    (Story) => (
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", blockSize: "100vh", padding: "12px", boxSizing: "border-box" }}>
        <Column app={{ id: "home", name: "Home", icon: House, color: "slate" }} title="Home" focused split={false} onFocus={() => {}} onClose={() => {}}>
          <Story />
        </Column>
      </div>
    ),
  ],
  parameters: { frame: false },
  args: { name: "Sam Ortiz", now: NOW, data, apps, onOpen: open },
  beforeEach: () => {
    open.mockClear();
  },
} satisfies Meta<typeof HomePage>;

export default meta;
type Story = StoryObj<typeof meta>;

/** As in `focus-home.png`: the cards, then the lists. A card's button and a list's row open the item. */
export const Today: Story = {
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { level: 1, name: "Good afternoon, Sam." })).toBeInTheDocument();
    await expect(canvas.getByText("3 things need you. Here’s where to start.")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Open Mail: Q4 hosting budget" }));
    await expect(open).toHaveBeenLastCalledWith(budget);
    const unread = canvas.getByRole("grid", { name: "Unread" });
    await userEvent.dblClick(within(unread).getByRole("row", { name: /^Jonas Weber/ }));
    await expect(open).toHaveBeenLastCalledWith(jonas);
    const tickets = canvas.getByRole("grid", { name: "Your tickets" });
    await expect(within(tickets).getByRole("row", { name: /SUPPORT-318 · Open · High · From Dana Whitfield/ })).toBeInTheDocument();
    // Issues assigned to Sam, the most severe first; one without a severity says nothing of it.
    const issues = canvas.getByRole("grid", { name: "Your issues" });
    await expect(within(issues).getByRole("row", { name: /BUG-142 · In progress · Critical · Bugs/ })).toBeInTheDocument();
    await expect(within(issues).getByRole("row", { name: /WEB-27 · Open · Website/ })).toBeInTheDocument();
    // What Sam opened in Docs lately, with where it is; a row opens it.
    const documents = canvas.getByRole("grid", { name: "Recent documents" });
    await userEvent.dblClick(within(documents).getByRole("row", { name: /^Release 0\.3 plan/ }));
    await expect(open).toHaveBeenLastCalledWith(plan);
  },
};

/** Nothing waits: the lists with nothing in them are left out. */
export const CaughtUp: Story = {
  args: { now: new Date(2026, 10, 18, 8, 30), data: { needsYou: [], unread: [], waitingOnMe: [], tickets: [], issues: [], waitingOnOthers: [], documents: [], starred: [invoice] } },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { level: 1, name: "Good morning, Sam." })).toBeInTheDocument();
    await expect(canvas.getByText("Nothing needs you right now.")).toBeInTheDocument();
    await expect(canvas.queryByRole("heading", { name: "Needs you" })).toBeNull();
    await expect(canvas.queryByRole("grid", { name: "Unread" })).toBeNull();
    await expect(canvas.getByRole("grid", { name: "Starred" })).toBeInTheDocument();
  },
};

/** Before the lists arrive, and before the directory names the person. */
export const Loading: Story = {
  args: { name: "", now: new Date(2026, 10, 18, 20, 0), data: null },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { level: 1, name: "Good evening." })).toBeInTheDocument();
  },
};

const harbour: HomeOrg = { id: "harbour", name: "Harbour Labs", color: "orange" };
const fjord: HomeOrg = { id: "fjord", name: "Fjord", color: "violet" };

/** Every org together: each item carries its org's colour and name. */
export const EveryOrg: Story = {
  args: {
    everyOrg: { on: true, onChange: fn() },
    data: {
      needsYou: [{ ...budget, org: harbour }, { ...jonas, key: "jonas-fjord", org: fjord }],
      unread: [{ ...jonas, key: "jonas-fjord", org: fjord }, { ...design, org: harbour }],
      waitingOnMe: [{ ...budget, org: harbour }],
      tickets: [],
      issues: [],
      waitingOnOthers: [],
      documents: [],
      starred: [],
    },
  },
  play: async ({ canvas, args }) => {
    const unread = canvas.getByRole("grid", { name: "Unread" });
    await expect(within(unread).getByRole("row", { name: /Fjord · One new message/ })).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("switch", { name: "Every org" }));
    await expect(args.everyOrg?.onChange).toHaveBeenCalledWith(false);
  },
};

/** In a narrow column, the cards and lists stack. */
export const Narrow: Story = {
  decorators: [
    (Story) => (
      <div style={{ inlineSize: "420px" }}>
        <Story />
      </div>
    ),
  ],
};
