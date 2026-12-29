import type { Meta, StoryObj } from "@storybook/react-vite";
import { Search } from "lucide-react";
import { useState, type ReactNode } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

import { people, withChat } from "../chat/fixtures.tsx";
import { Column } from "../shell/Column.tsx";
import { harbour, hits, placeOf, places, recent, saved } from "./fixtures.ts";
import { SearchLayout } from "./SearchLayout.tsx";
import { SearchResults, type SearchResultsProps } from "./SearchResults.tsx";
import { SearchSidebar, type SearchSidebarProps } from "./SearchSidebar.tsx";
import { isEmptyQuery, type SearchQuery } from "./types.ts";

const search = { id: "search", name: "Search", icon: Search, color: "violet" } as const;

interface ScreenProps {
  readonly initial: SearchQuery;
  readonly results: Partial<SearchResultsProps>;
  readonly sidebar: Partial<SearchSidebarProps>;
}

/** The column as the app draws it, with the search kept here. */
function Screen({ initial, results, sidebar }: ScreenProps): ReactNode {
  const [query, setQuery] = useState(initial);
  const side = (
    <SearchSidebar
      query={query}
      onQuery={(next) => {
        setQuery(next);
        sidebar.onQuery?.(next);
      }}
      places={places}
      people={people}
      saved={saved}
      recent={recent}
      onSave={sidebar.onSave ?? fn()}
      onDeleteSaved={sidebar.onDeleteSaved ?? fn()}
    />
  );
  return (
    <Column app={search} title="Search" navigator={side} focused split={false} onFocus={fn()} onClose={fn()}>
      <SearchLayout
        sidebar={side}
        results={
          <SearchResults
            hits={hits}
            asked={!isEmptyQuery(query)}
            error={null}
            order={query.order}
            onOrder={(order) => setQuery({ ...query, order })}
            more={false}
            onMore={fn()}
            loadingMore={false}
            placeOf={placeOf}
            selected={null}
            onOpen={fn()}
            {...results}
          />
        }
      />
    </Column>
  );
}

const meta = {
  title: "Search/Screen",
  component: Screen,
  decorators: [
    withChat,
    (Story) => (
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr)", blockSize: "100vh", padding: "12px", boxSizing: "border-box" }}>
        <Story />
      </div>
    ),
  ],
  parameters: { frame: false },
  args: { initial: harbour, results: {}, sidebar: {} },
} satisfies Meta<typeof Screen>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A search for "harbour": a message, mail, an archived channel, a file and a message in the trash. */
export const Results: Story = {
  args: { results: { onOpen: fn(), more: true } },
  play: async ({ canvas, args }) => {
    const list = canvas.getByRole("grid", { name: "Results" });
    const rows = within(list).getAllByRole("row");
    await expect(rows).toHaveLength(7);
    await expect(canvas.getByText("7 results so far")).toBeInTheDocument();
    // A document and an issue, each by its title.
    await expect(within(list).getByText("Harbour build plan")).toBeInTheDocument();
    await expect(within(list).getByText("Harbour map tiles load blank on iPad")).toBeInTheDocument();
    await expect(within(list).getByText("Harbour authority: signed permit")).toBeInTheDocument();
    await expect(within(list).getByText("#harbour-site")).toBeInTheDocument();
    await expect(within(list).getByText("Archived")).toBeInTheDocument();
    await expect(within(list).getByText("In the trash")).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Show more results" })).toBeInTheDocument();
    // Opening a result, by Return as by click.
    await userEvent.click(within(rows[1] ?? list).getByText("Harbour authority: signed permit"));
    await expect(args.results.onOpen).toHaveBeenCalledWith(expect.objectContaining({ title: "Harbour authority: signed permit" }));
  },
};

/** Nothing asked yet: the column says what to do. */
export const Empty: Story = {
  args: { initial: { ...harbour, text: "" } },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Type words to search for, or choose filters.")).toBeInTheDocument();
    await expect(canvas.getByRole("button", { name: "Save search…" })).toBeDisabled();
  },
};

/** Nothing matches. */
export const NothingFound: Story = {
  args: { results: { hits: [] } },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Nothing found.")).toBeInTheDocument();
  },
};

/** Offline: search asks the server, so it says so. */
export const Offline: Story = {
  args: { results: { error: "Search needs a connection to the server. It searches again when you're back online." } },
  play: async ({ canvas }) => {
    await expect(canvas.getByText(/Search needs a connection/)).toBeInTheDocument();
  },
};

/** The first page is on its way. */
export const Searching: Story = {
  args: { results: { hits: null } },
};

/** Filters: choosing channels offers their state, and "Clear" sets every filter back. */
export const Filters: Story = {
  args: { sidebar: { onQuery: fn() } },
  parameters: { screenshots: false },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Kind$/ }));
    await userEvent.click(await within(document.body).findByRole("option", { name: "Channels" }));
    await expect(args.sidebar.onQuery).toHaveBeenLastCalledWith(expect.objectContaining({ types: ["coldline.chat.channel"] }));
    await userEvent.click(canvas.getByRole("button", { name: /State$/ }));
    await userEvent.click(await within(document.body).findByRole("option", { name: "Archived" }));
    await expect(args.sidebar.onQuery).toHaveBeenLastCalledWith(expect.objectContaining({ states: ["archived"] }));
    await userEvent.click(canvas.getByRole("checkbox", { name: "Has attachments" }));
    await expect(args.sidebar.onQuery).toHaveBeenLastCalledWith(expect.objectContaining({ hasAttachment: true }));
    await userEvent.click(canvas.getByRole("button", { name: "Clear" }));
    await expect(args.sidebar.onQuery).toHaveBeenLastCalledWith(expect.objectContaining({ text: "harbour", types: [], states: [], hasAttachment: false }));
    await waitFor(() => expect(canvas.queryByRole("button", { name: /State$/ })).not.toBeInTheDocument());
    // Issues means issues and their comments.
    await userEvent.click(canvas.getByRole("button", { name: /Kind$/ }));
    await userEvent.click(await within(document.body).findByRole("option", { name: "Issues" }));
    await expect(args.sidebar.onQuery).toHaveBeenLastCalledWith(expect.objectContaining({ types: ["coldline.issues.issue", "coldline.issues.comment"] }));
  },
};

/** Saved and recent searches run again when chosen; a search is saved under a name. */
export const SavedSearches: Story = {
  args: { sidebar: { onQuery: fn(), onSave: fn(), onDeleteSaved: fn() } },
  parameters: { screenshots: false },
  play: async ({ canvas, args }) => {
    await userEvent.click(canvas.getByText("Permits"));
    await expect(args.sidebar.onQuery).toHaveBeenLastCalledWith(expect.objectContaining({ text: "permit", types: ["coldline.mail.item"] }));
    await userEvent.click(canvas.getByText("berth schedule · in #platform-dev"));
    await expect(args.sidebar.onQuery).toHaveBeenLastCalledWith(expect.objectContaining({ text: "berth schedule" }));
    await userEvent.click(canvas.getByRole("button", { name: "Delete Maya's design files" }));
    await expect(args.sidebar.onDeleteSaved).toHaveBeenCalledWith(expect.objectContaining({ id: "s2" }));

    await userEvent.click(canvas.getByRole("button", { name: "Save search…" }));
    const sheet = within(await within(document.body).findByRole("dialog", { name: "Save search" }));
    const name = sheet.getByRole("textbox", { name: "Name" });
    await expect(name).toHaveValue("berth schedule");
    await userEvent.clear(name);
    await userEvent.type(name, "Berths");
    await userEvent.click(sheet.getByRole("button", { name: "Save" }));
    await expect(args.sidebar.onSave).toHaveBeenCalledWith("Berths");
  },
};
