/**
 * The strings in React (decision 0045): `StringsProvider` at the root, and `useStrings` in any
 * component that shows words.
 *
 *     const t = useStrings();
 *     <Button>{t("enrol-find")}</Button>
 *     <span>{t(statusMessage)}</span>
 *
 * Ids are string literals at the call, `t("…")` or `msg("…")`, so that scripts/strings.mjs can
 * check each against the source `.ftl`, with its arguments.
 */
import { LocalizationProvider, ReactLocalization, useLocalization } from "@fluent/react";
import { useCallback, useMemo, type ReactNode } from "react";
import { I18nProvider } from "react-aria";

import { makeBundles, primaryLocale, type Message, type MessageArgs, type Resources } from "./strings.ts";

export interface StringsProviderProps {
  /** The person's languages, best first: `navigator.languages`. */
  readonly locales: readonly string[];
  readonly resources: Resources;
  /**
   * Hears a missing message or a broken resource. The app logs it; the story tests throw, so
   * that a missing string fails its story.
   */
  readonly onError: (error: Error) => void;
  readonly children: ReactNode;
}

export function StringsProvider({ locales, resources, onError, children }: StringsProviderProps): ReactNode {
  const key = locales.join(",");
  const { l10n, locale } = useMemo(() => {
    const bundles = makeBundles(key.split(","), resources, onError);
    // Fluent's own markup parser, for messages such as "<strong>{ $org }</strong> at { $host }": it
    // reads the message in an inert <template>, and keeps only the elements a <Localized> names
    // in `elems`; any other markup, an org's name included, is shown as text.
    return { l10n: new ReactLocalization(bundles, undefined, onError), locale: primaryLocale(bundles) };
  }, [key, resources, onError]);
  // React Aria's own strings and formats ("Clear search", dates) follow the same language.
  return (
    <I18nProvider locale={locale}>
      <LocalizationProvider l10n={l10n}>{children}</LocalizationProvider>
    </I18nProvider>
  );
}

/** Turns a message, by id or as a `Message`, into words. */
export type Translate = (message: string | Message, args?: MessageArgs) => string;

export function useStrings(): Translate {
  const { l10n } = useLocalization();
  return useCallback<Translate>(
    (message, args) =>
      typeof message === "string" ? l10n.getString(message, args ?? null) : l10n.getString(message.id, message.args ?? null),
    [l10n],
  );
}
