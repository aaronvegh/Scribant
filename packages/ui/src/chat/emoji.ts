/**
 * Emoji for reactions, from Emojibase's data (MIT), loaded when first wanted. Each has its
 * name in the person's language, from the same data, for searching and for assistive
 * technology. Only English data is shipped while the app has only English strings.
 */

export interface Emoji {
  readonly emoji: string;
  readonly label: string;
  readonly tags: readonly string[];
}

export interface EmojiGroup {
  /** Emojibase's group number, which names the group's heading. */
  readonly group: number;
  readonly emoji: readonly Emoji[];
}

interface CompactEmoji {
  readonly hexcode: string;
  readonly unicode: string;
  readonly label: string;
  readonly group?: number;
  readonly order?: number;
  readonly tags?: readonly string[];
}

/** The groups shown: all but skin-tone components. */
export const EMOJI_GROUPS = [0, 1, 3, 4, 5, 6, 7, 8, 9] as const;

/**
 * The newest Emoji version every supported system draws. macOS and iOS 26.0 draw Emoji 16
 * (spec 9.3); a newer emoji would show as an empty box there, so it is not offered. A reaction
 * someone else sent with one still shows as it comes.
 */
export const NEWEST_EMOJI_VERSION = 16;

/** The emoji too new for `NEWEST_EMOJI_VERSION`, by hexcode. */
export function tooNew(versions: Readonly<Record<string, readonly string[]>>): ReadonlySet<string> {
  return new Set(
    Object.entries(versions)
      .filter(([version]) => Number(version) > NEWEST_EMOJI_VERSION)
      .flatMap(([, hexcodes]) => hexcodes),
  );
}

let loading: Promise<readonly EmojiGroup[]> | null = null;

/** Every emoji every supported system draws, by group, in Unicode's order. */
export function loadEmoji(): Promise<readonly EmojiGroup[]> {
  loading ??= Promise.all([import("emojibase-data/en/compact.json"), import("emojibase-data/versions/emoji.json")]).then(([emoji, versions]) => {
    const data = (emoji as { default: readonly CompactEmoji[] }).default;
    const skip = tooNew((versions as { default: Readonly<Record<string, readonly string[]>> }).default);
    return EMOJI_GROUPS.map((group) => ({
      group,
      emoji: data
        .filter((e) => e.group === group && !skip.has(e.hexcode))
        .toSorted((a, b) => (a.order ?? 0) - (b.order ?? 0))
        .map((e) => ({ emoji: e.unicode, label: e.label, tags: e.tags ?? [] })),
    }));
  });
  return loading;
}

/** Those whose name or a tag holds every word of `query`. */
export function searchEmoji(groups: readonly EmojiGroup[], query: string): readonly Emoji[] {
  const words = query.toLocaleLowerCase().split(/\s+/).filter((w) => w !== "");
  if (words.length === 0) {
    return [];
  }
  return groups.flatMap((g) =>
    g.emoji.filter((e) => words.every((w) => e.label.toLocaleLowerCase().includes(w) || e.tags.some((tag) => tag.startsWith(w)))),
  );
}
