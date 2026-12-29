/**
 * The quick switcher's state for one account (decision 0078): whether it is open, the words
 * typed, and what the core's switcher finds for them a moment after typing stops. Choosing a row
 * opens what it names: a conversation, mail or a space where it is shown, a person's direct
 * conversation, a saved or recent search in the Search column. The last row searches everything
 * there for the words.
 *
 * Under iOS's shell the system draws it, in its own search field and list (decision 0135): the
 * page gives it the rows, and hears the words typed and the row chosen.
 */

import * as bridge from "@scribant/bridge";
import type { AccountView, DirectoryView, SwitcherItemView } from "@scribant/bridge";
import { ChatEnvironmentProvider, describeQuery, emptyQuery, QuickSwitcher, switcherField, switcherRow, switcherRows, useStrings, type AskPanel, type Message, type SearchQuery, type SwitcherItem, type SwitcherRows } from "@scribant/ui";
import { useCallback, useEffect, useRef, useState } from "react";

import { describe } from "../errors.ts";
import { useMailEnvironment } from "../mail/environment.ts";
import type { IosChrome } from "../system/chrome.ts";
import { useLive } from "../useLive.ts";
import { usePlaces } from "./SearchApp.tsx";

/** How long typing must pause before the switcher looks. */
const SETTLE_MS = 120;

export interface QuickSwitcherInput {
  readonly account: AccountView;
  readonly onError: (message: Message) => void;
  /** Opens an object, of a type, where it is shown. */
  readonly onShow: (object: string, typeName: string) => void;
  /** Opens the direct conversation with a person. */
  readonly onTalkTo: (person: string) => void;
  /** Shows a search's results in the Search column. */
  readonly onSearch: (query: SearchQuery) => void;
  /** Runs a saved search, by its id, in the Search column. */
  readonly onSaved: (id: string) => void;
  /** iOS's shell, which draws Go To itself, on the main page; else none. */
  readonly system: IosChrome | null;
}

export function useQuickSwitcher({ account, onError, onShow, onTalkTo, onSearch, onSaved, system }: QuickSwitcherInput): { readonly onAsk: () => void; readonly panel: AskPanel } {
  const id = account.id;
  const fail = useCallback((error: unknown) => onError(describe(error)), [onError]);
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [found, setFound] = useState<{ readonly text: string; readonly items: readonly SwitcherItemView[] } | null>(null);

  const directoryLive = useLive(id, { kind: "directory" });
  const directory: DirectoryView | null = directoryLive.state === "ready" ? directoryLive.value : null;
  const recentLive = useLive(id, { kind: "recentSearches" });
  const onLink = useCallback(
    (object: string) => {
      void bridge
        .object(id, object)
        .then((o) => onShow(object, o?.typeName ?? ""))
        .catch(fail);
    },
    [id, onShow, fail],
  );
  const environment = useMailEnvironment({ account: id, me: account.user, directory, onLink, fail });
  const places = usePlaces(id, environment.person);

  const typed = text.trim();
  useEffect(() => {
    if (!open || typed === "") return;
    let current = true;
    const timer = setTimeout(() => {
      bridge
        .switcher(id, typed)
        .then((items) => {
          if (current) setFound({ text: typed, items });
        })
        .catch((error: unknown) => {
          if (current) setFound({ text: typed, items: [] });
          fail(error);
        });
    }, SETTLE_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [open, typed, id, fail]);

  const close = (): void => {
    setOpen(false);
    setText("");
  };
  const choose = (item: SwitcherItem): void => {
    close();
    if (item.kind === "person") onTalkTo(item.id);
    else if (item.kind === "savedSearch") onSaved(item.id);
    else onShow(item.id, item.typeName ?? "");
  };
  const recent = recentLive.state === "ready" ? recentLive.value : [];
  const items = found?.text === typed ? found.items : null;
  const placeOf = (item: SwitcherItem): string | null => (item.parent === null ? null : (places.get(item.parent) ?? null));
  const placeName = (place: string): string | null => places.get(place) ?? null;

  // Under iOS's shell, the system's Go To: given the rows whenever they change, and closed with
  // the switcher. What the person does there comes back as the page's own switcher's would.
  const t = useStrings();
  const rows: SwitcherRows | null =
    system === null ? null : switcherRows({ text, items, recent, placeOf, describe: (query) => describeQuery(query, t, placeName, (who) => environment.person(who).name), t });
  const given = useRef("");
  const shown = rows === null || !open ? null : { text, ...switcherField(t), rows };
  const described = JSON.stringify(shown, (key, value: unknown) => (key === "query" || key === "item" ? undefined : value));
  useEffect(() => {
    if (system === null || described === given.current) return;
    // The first, closed, is not sent: Go To was never shown.
    if (given.current === "" && shown === null) {
      given.current = described;
      return;
    }
    given.current = described;
    system.goTo(shown);
  });
  const latest = useRef({ rows, choose, close, onSearch });
  latest.current = { rows, choose, close, onSearch };
  useEffect(() => {
    if (system === null) return;
    return system.onGoTo({
      text: setText,
      chosen: (key) => {
        const now = latest.current;
        const row = now.rows === null ? undefined : switcherRow(now.rows, key);
        if (row === undefined) return;
        if (row.kind === "item") {
          now.choose(row.item);
        } else {
          now.close();
          now.onSearch(row.kind === "recent" ? row.query : { ...emptyQuery(), text: row.text });
        }
      },
      closed: () => latest.current.close(),
    });
  }, [system]);

  return {
    // ⌘K, or the Ask box, opens it and closes it again.
    onAsk: () => {
      if (open) close();
      else setOpen(true);
    },
    panel: {
      // Under iOS's shell the system shows it, and the page's own stays shut.
      isOpen: open && system === null,
      onClose: close,
      content: (
        <ChatEnvironmentProvider value={environment}>
          <QuickSwitcher
            text={text}
            onText={setText}
            items={items}
            recent={recent}
            placeOf={placeOf}
            placeName={placeName}
            onOpen={choose}
            onRecent={(query) => {
              close();
              onSearch(query);
            }}
            onSearch={(words) => {
              close();
              onSearch({ ...emptyQuery(), text: words });
            }}
          />
        </ChatEnvironmentProvider>
      ),
    },
  };
}
