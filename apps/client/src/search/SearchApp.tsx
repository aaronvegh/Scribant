/**
 * Search, as an app column (spec 8.6, decision 0078): the sidebar's words and filters, and the
 * results beside them, from the server through the core (decision 0035). Saved and recent
 * searches are the core's live queries, so they change as the person's other devices change
 * them.
 *
 * A search runs a moment after the person stops typing, and again whenever the device comes
 * back online, since only the server searches. Opening a result is the workspace's `onOpen`,
 * which brings forward the app that shows it. The quick switcher runs a search here through
 * the opener.
 *
 * On iOS Search is two screens of the system's stack (decision 0139): what is searched for, and
 * where, as the Mac's sidebar; and the results, pushed over it once the person asks for them.
 * In two columns the results stand beside the search as the person types, as on the Mac.
 */

import * as bridge from "@scribant/bridge";
import type { AccountView, DirectoryView, SearchHitView, SearchQueryView } from "@scribant/bridge";
import {
  ChatEnvironmentProvider,
  conversationName,
  emptyQuery,
  isEmptyQuery,
  msg,
  SEARCH_TYPES,
  SearchLayout,
  SearchResults,
  SearchSidebar,
  useStrings,
  type AppLevel,
  type AppView,
  type Message,
  type Person,
  type SavedSearch,
  type SearchHit,
  type SearchPlace,
  type SearchQuery,
} from "@scribant/ui";
import { useCallback, useEffect, useMemo, useState } from "react";

import * as measure from "../measure.ts";
import { everyConversation } from "../chat/logic.ts";
import { describe } from "../errors.ts";
import { useMailEnvironment } from "../mail/environment.ts";
import { useLive } from "../useLive.ts";
import { searchLocation, writeSearchLocation } from "./location.ts";

/** Results to a page: the most the core gives at once (decision 0035). */
const PAGE = 50;
/** How long typing must pause before the search runs. */
const SETTLE_MS = 250;

export interface SearchAppProps {
  readonly account: AccountView;
  /** Tells the person something went wrong, in a banner. */
  readonly onError: (message: Message) => void;
  /** Opens an object, of a type, where it is shown. */
  readonly onOpen: (object: string, typeName: string) => void;
  /** On iOS, Search's screens in the system's stack, and whether they stand side by side. */
  readonly stack: { readonly beside: boolean } | null;
}

/** What Search is asked to do from outside: the quick switcher, a space opened. */
export interface SearchOpener {
  /** Shows the results of `query`. */
  search(query: SearchQuery): void;
  /** Runs a saved search, by its id. */
  saved(id: string): void;
}

/** The names of the places the person knows, by id: spaces, then conversations. */
export function usePlaces(account: string, person: (id: string) => Person): ReadonlyMap<string, string> {
  const t = useStrings();
  const listLive = useLive(account, { kind: "conversations" });
  return useMemo(() => {
    const names = new Map<string, string>();
    if (listLive.state !== "ready") return names;
    for (const space of listLive.value.spaces) names.set(space.id, space.name);
    for (const c of everyConversation(listLive.value)) names.set(c.id, conversationName(c, person, t));
    return names;
  }, [listLive, person, t]);
}

/** The core's view of a search, from the components' read-only one. */
function toView(query: SearchQuery): SearchQueryView {
  return { ...query, types: [...query.types], states: [...query.states] };
}

/** What a search found so far, for the search it was asked for. */
interface Found {
  readonly key: string;
  readonly hits: readonly SearchHitView[];
  readonly next: number | null;
  readonly error: Message | null;
}

export function useSearchApp({ account, onError, onOpen, stack }: SearchAppProps, opener: { current: SearchOpener | null }): AppView {
  const t = useStrings();
  const id = account.id;
  const fail = useCallback((error: unknown) => onError(describe(error)), [onError]);
  const online = account.connection.kind === "live" || account.connection.kind === "catchingUp";

  const directoryLive = useLive(id, { kind: "directory" });
  const directory: DirectoryView | null = directoryLive.state === "ready" ? directoryLive.value : null;
  const savedLive = useLive(id, { kind: "savedSearches" });
  const recentLive = useLive(id, { kind: "recentSearches" });
  const saved: readonly SavedSearch[] = savedLive.state === "ready" ? savedLive.value : [];
  const recent: readonly SearchQuery[] = recentLive.state === "ready" ? recentLive.value : [];
  const onLink = useCallback((object: string) => {
    void bridge.object(id, object).then((found) => onOpen(object, found?.typeName ?? "")).catch(fail);
  }, [id, onOpen, fail]);
  const environment = useMailEnvironment({ account: id, me: account.user, directory, onLink, fail });

  // Places to search within, and what each result is in: spaces, then conversations.
  const placeNames = usePlaces(id, environment.person);
  const places: readonly SearchPlace[] = useMemo(() => [...placeNames].map(([placeId, name]) => ({ id: placeId, name })), [placeNames]);
  const people = useMemo(() => (directory?.people ?? []).map((p) => ({ id: p.id, name: p.name })), [directory]);
  const placeOf = useCallback(
    (hit: SearchHit): string | null => {
      if (hit.typeName === SEARCH_TYPES.mail || hit.typeName === SEARCH_TYPES.mailbox) return t("search-app-place-mail");
      const above = hit.parent === null ? [...hit.path] : [...hit.path, hit.parent];
      for (const ancestor of above.reverse()) {
        const name = placeNames.get(ancestor);
        if (name !== undefined) return name;
      }
      return null;
    },
    [placeNames, t],
  );

  const [query, setQuery] = useState<SearchQuery>(emptyQuery);
  const [found, setFound] = useState<Found | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  // On iOS, whether the results are pushed over the search.
  const [showing, setShowing] = useState(false);
  const asked = !isEmptyQuery(query);
  const beside = stack?.beside ?? false;
  // A search asked for from elsewhere, or chosen among the saved and recent, shows its results.
  const show = (next: SearchQuery): void => {
    setQuery(next);
    setSelected(null);
    setShowing(!isEmptyQuery(next));
  };
  opener.current = {
    search: show,
    saved: (savedId) => {
      const found = saved.find((s) => s.id === savedId);
      if (found !== undefined) show(found.query);
    },
  };
  // Typed: beside the search the results follow at once; over it they wait for Return.
  const change = (next: SearchQuery): void => {
    setQuery(next);
    if (beside && !isEmptyQuery(next)) setShowing(true);
  };
  // A search runs again when the device comes back online.
  const key = `${String(online)}\n${JSON.stringify(query)}`;

  useEffect(() => {
    if (!asked) return;
    if (!online) {
      setFound({ key, hits: [], next: null, error: msg("search-app-offline") });
      return;
    }
    let current = true;
    const timer = setTimeout(() => {
      measure
        .timed("search", bridge.search(id, toView(query), 0, PAGE))
        .then((page) => {
          if (current) setFound({ key, hits: page.hits, next: page.next, error: null });
        })
        .catch((error: unknown) => {
          if (current) setFound({ key, hits: [], next: null, error: describe(error) });
        });
    }, SETTLE_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [key, id, asked, online, query]);

  const shown = found?.key === key ? found : null;
  const more = (): void => {
    if (shown === null || shown.next === null || loadingMore) return;
    setLoadingMore(true);
    bridge
      .search(id, toView(query), shown.next, PAGE)
      .then((page) => {
        setFound((now) => (now?.key === shown.key ? { ...now, hits: [...now.hits, ...page.hits], next: page.next } : now));
      })
      .catch(fail)
      .finally(() => setLoadingMore(false));
  };

  // A search the person acted on is kept among the recent ones.
  const remember = (): void => {
    if (asked) bridge.rememberSearch(id, toView(query)).catch(fail);
  };
  const submit = (): void => {
    remember();
    if (asked) setShowing(true);
  };
  const open = (hit: SearchHit): void => {
    setSelected(hit.id);
    remember();
    onOpen(hit.id, hit.typeName);
  };

  const sidebar = (
    <ChatEnvironmentProvider value={environment}>
      <SearchSidebar
        query={query}
        onQuery={change}
        onSubmit={submit}
        onChoose={show}
        focusField={stack === null || !showing}
        places={places}
        people={people}
        saved={saved}
        recent={recent}
        onSave={(name) => {
          bridge.saveSearch(id, null, name, toView(query)).catch(fail);
        }}
        onDeleteSaved={(s) => {
          bridge.deleteSavedSearch(id, s.id).catch(fail);
        }}
      />
    </ChatEnvironmentProvider>
  );
  const results = (
    <SearchResults
      hits={shown?.hits ?? null}
      asked={asked}
      error={shown?.error === null || shown === null ? null : t(shown.error)}
      order={query.order}
      onOrder={(order) => setQuery({ ...query, order })}
      more={shown?.next !== null && shown !== null}
      onMore={more}
      loadingMore={loadingMore}
      placeOf={placeOf}
      selected={selected}
      onOpen={open}
    />
  );

  // Where Search is, for the other page of two columns to follow (decision 0128).
  const go = useCallback((to: string) => {
    const where = searchLocation(to);
    if (where === null) return;
    setQuery(where.query);
    setShowing(where.results);
  }, []);
  const words = query.text.trim();
  const levels: AppLevel[] = [
    { id: "query", title: t("search-app-name"), content: sidebar },
    ...(showing
      ? [
          {
            id: "results",
            title: words === "" ? t("search-app-results") : t("search-app-results-for", { words }),
            content: <ChatEnvironmentProvider value={environment}>{results}</ChatEnvironmentProvider>,
            task: true,
          },
        ]
      : []),
  ];

  return {
    title: t("search-app-name"),
    navigator: sidebar,
    content: (
      <ChatEnvironmentProvider value={environment}>
        <SearchLayout sidebar={sidebar} results={results} />
      </ChatEnvironmentProvider>
    ),
    ...(stack === null
      ? {}
      : {
          levels: {
            levels,
            back: (depth, keepsChosen) => {
              if (depth < 2 && !keepsChosen) setShowing(false);
            },
            location: writeSearchLocation({ query, results: showing }),
            go,
            nothing: t("search-app-nothing"),
          },
        }),
  };
}
