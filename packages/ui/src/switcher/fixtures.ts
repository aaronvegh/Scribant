/** The quick switcher's sample matches for stories, about the people of Chat's fixtures. */

import { MAYA, PRIYA } from "../chat/fixtures.tsx";
import { places } from "../search/fixtures.ts";
import { SEARCH_TYPES } from "../search/types.ts";
import type { SwitcherItem } from "./QuickSwitcher.tsx";

const ENGINEERING = "0196a1e0-0000-7000-8000-0000000000b1";
const PLATFORM_DEV = "0196a1e0-0000-7000-8000-0000000000b2";

/** What "pla" matches. */
export const matches: readonly SwitcherItem[] = [
  { kind: "container", id: PLATFORM_DEV, name: "platform-dev", typeName: SEARCH_TYPES.channel, parent: ENGINEERING },
  { kind: "container", id: "0196a1e0-0000-7000-8000-0000000000b3", name: "platform-alerts", typeName: SEARCH_TYPES.channel, parent: ENGINEERING },
  { kind: "person", id: PRIYA, name: "Priya Nair", typeName: null, parent: null },
  { kind: "savedSearch", id: "s3", name: "Platform incidents", typeName: null, parent: null },
  { kind: "object", id: "0196a1e0-0000-7000-8000-0000000000b4", name: "Platform roadmap review", typeName: SEARCH_TYPES.mail, parent: null },
  { kind: "container", id: MAYA, name: "Maya Chen", typeName: SEARCH_TYPES.direct, parent: null },
];

const names: Readonly<Record<string, string>> = { [ENGINEERING]: "Engineering", [PLATFORM_DEV]: "#platform-dev" };

export function placeOf(item: SwitcherItem): string | null {
  return item.parent === null ? null : (names[item.parent] ?? null);
}

/** A place's name: the switcher's, or one the recent searches name. */
export function placeName(id: string): string | null {
  return names[id] ?? places.find((p) => p.id === id)?.name ?? null;
}
