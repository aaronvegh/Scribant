/**
 * Search's sample data for stories: results of each kind, saved and recent searches, and the
 * places to search within, about the people of Chat's fixtures.
 */

import { at, JONAS, LENA, MAYA, PRIYA, SAM } from "../chat/fixtures.tsx";
import { emptyQuery, SEARCH_TYPES, type SavedSearch, type SearchHit, type SearchPlace, type SearchQuery } from "./types.ts";

const ROOT = "0196a1e0-0000-7000-8000-0000000000a0";
const DESIGN_SPACE = "0196a1e0-0000-7000-8000-0000000000a1";
const PLATFORM_DEV = "0196a1e0-0000-7000-8000-0000000000a2";
const LAUNCH = "0196a1e0-0000-7000-8000-0000000000a3";
const INBOX = "0196a1e0-0000-7000-8000-0000000000a4";

export const places: readonly SearchPlace[] = [
  { id: DESIGN_SPACE, name: "Design" },
  { id: PLATFORM_DEV, name: "#platform-dev" },
  { id: LAUNCH, name: "#launch-2026" },
  { id: INBOX, name: "Sam Ortiz's mail" },
];

/** Where each fixture's parent is, as the app would say. */
const placeNames: Readonly<Record<string, string>> = {
  [DESIGN_SPACE]: "Design",
  [PLATFORM_DEV]: "#platform-dev",
  [LAUNCH]: "#launch-2026",
  [INBOX]: "Inbox",
};

export function placeOf(hit: SearchHit): string | null {
  return hit.parent === null ? null : (placeNames[hit.parent] ?? null);
}

function hit(id: string, fields: Partial<SearchHit> & Pick<SearchHit, "typeName" | "createdBy" | "modifiedAt">): SearchHit {
  return {
    id: `0196a1e0-0000-7000-8000-0000000001${id}`,
    parent: null,
    path: [ROOT],
    title: null,
    snippet: [],
    state: "live",
    lifecycleState: null,
    modifiedBy: fields.createdBy,
    ...fields,
  };
}

/** What a search for "harbour" finds. */
export const hits: readonly SearchHit[] = [
  hit("01", {
    typeName: SEARCH_TYPES.message,
    parent: PLATFORM_DEV,
    createdBy: MAYA,
    modifiedAt: at(9, 31),
    snippet: [
      { text: "Kickoff notes for the ", highlighted: false },
      { text: "harbour", highlighted: true },
      { text: " project are in the doc. Main open question is the berth schedule.", highlighted: false },
    ],
  }),
  hit("02", {
    typeName: SEARCH_TYPES.mail,
    parent: INBOX,
    createdBy: JONAS,
    modifiedAt: at(16, 2, -1),
    title: "Harbour authority: signed permit",
    snippet: [
      { text: "Attached is the signed permit from the ", highlighted: false },
      { text: "harbour", highlighted: true },
      { text: " authority. They want the revised drawings by Friday.", highlighted: false },
    ],
  }),
  hit("03", {
    typeName: SEARCH_TYPES.channel,
    parent: DESIGN_SPACE,
    createdBy: PRIYA,
    modifiedAt: at(11, 0, -12),
    title: "harbour-site",
    lifecycleState: "archived",
    snippet: [
      { text: "Site visits and photos for the ", highlighted: false },
      { text: "harbour", highlighted: true },
      { text: " build", highlighted: false },
    ],
  }),
  hit("04", {
    typeName: SEARCH_TYPES.file,
    parent: DESIGN_SPACE,
    createdBy: LENA,
    modifiedAt: at(14, 40, -40),
    title: "harbour-elevations-v3.pdf",
    snippet: [{ text: "harbour-elevations-v3.pdf", highlighted: false }],
  }),
  hit("06", {
    typeName: SEARCH_TYPES.document,
    parent: DESIGN_SPACE,
    createdBy: MAYA,
    modifiedAt: at(15, 10, -2),
    title: "Harbour build plan",
    snippet: [
      { text: "Phase one moves the ", highlighted: false },
      { text: "harbour", highlighted: true },
      { text: " office to the new berth in March.", highlighted: false },
    ],
  }),
  hit("07", {
    typeName: SEARCH_TYPES.issue,
    parent: DESIGN_SPACE,
    createdBy: JONAS,
    modifiedAt: at(11, 45, -3),
    title: "Harbour map tiles load blank on iPad",
    lifecycleState: "progress",
    snippet: [
      { text: "The ", highlighted: false },
      { text: "harbour", highlighted: true },
      { text: " layer comes back empty after rotating.", highlighted: false },
    ],
  }),
  hit("05", {
    typeName: SEARCH_TYPES.message,
    parent: LAUNCH,
    createdBy: SAM,
    modifiedAt: at(10, 15, -400),
    state: "trashed",
    snippet: [
      { text: "Old ", highlighted: false },
      { text: "harbour", highlighted: true },
      { text: " timeline, superseded.", highlighted: false },
    ],
  }),
];

export const harbour: SearchQuery = { ...emptyQuery(), text: "harbour" };

export const saved: readonly SavedSearch[] = [
  { id: "s1", name: "Permits", query: { ...emptyQuery(), text: "permit", types: [SEARCH_TYPES.mail] }, pending: false },
  { id: "s2", name: "Maya's design files", query: { ...emptyQuery(), types: [SEARCH_TYPES.file], author: MAYA, within: DESIGN_SPACE }, pending: false },
];

export const recent: readonly SearchQuery[] = [harbour, { ...emptyQuery(), text: "berth schedule", within: PLATFORM_DEV }, { ...emptyQuery(), author: JONAS, hasAttachment: true }];
