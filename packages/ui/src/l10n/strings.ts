/**
 * Every string the person reads comes from Fluent (spec 9.4, decision 0045). This module holds
 * what is free of React, so that it is tested on its own: choosing the languages and building
 * their bundles, and the `Message` that code passes around in place of words.
 */
import { FluentBundle, FluentResource, type FluentVariable } from "@fluent/bundle";
import { negotiateLanguages } from "@fluent/langneg";

/** The language the strings are written in, and the last fallback for any missing in another. */
export const SOURCE_LOCALE = "en";

/** A message's arguments: names to strings, numbers or dates. */
export type MessageArgs = Readonly<Record<string, FluentVariable>>;

/**
 * A message to show, by its id and arguments: chosen where the code knows what to say, and turned
 * into words where a `t` from `useStrings` is to hand.
 */
export interface Message {
  readonly id: string;
  readonly args?: MessageArgs;
}

/** A message by its id. The id is checked against the source `.ftl` (scripts/strings.mjs). */
export function msg(id: string, args?: MessageArgs): Message {
  return args === undefined ? { id } : { id, args };
}

/** The `.ftl` sources for each language, by locale. */
export type Resources = Readonly<Record<string, readonly string[]>>;

/** Several packages' resources as one: the library's and the app's, say. */
export function mergeResources(...sets: readonly Resources[]): Resources {
  const merged: Record<string, string[]> = {};
  for (const set of sets) {
    for (const [locale, sources] of Object.entries(set)) {
      (merged[locale] ??= []).push(...sources);
    }
  }
  return merged;
}

function language(locale: string): string {
  return locale.split("-")[0]?.toLowerCase() ?? locale;
}

/** The languages to show, best first, from those the person prefers; the source language last. */
export function chooseLocales(requested: readonly string[], resources: Resources): string[] {
  return negotiateLanguages([...requested], Object.keys(resources), {
    strategy: "filtering",
    defaultLocale: SOURCE_LOCALE,
  });
}

/**
 * The bundles for the person's languages, best first. Each formats dates and numbers for the
 * person's own region when they read its language: an English speaker in Canada reads English
 * strings with Canadian dates. Problems in a resource, such as an id given twice, go to `onError`.
 *
 * Text is not wrapped in bidirectional isolation marks while every language is left to right;
 * they come with the first right-to-left language (spec 9.4).
 */
export function makeBundles(requested: readonly string[], resources: Resources, onError: (error: Error) => void): FluentBundle[] {
  return chooseLocales(requested, resources).map((locale) => {
    const own = requested.find((r) => language(r) === language(locale));
    const bundle = new FluentBundle(own !== undefined && own !== locale ? [own, locale] : [locale], { useIsolating: false });
    for (const source of resources[locale] ?? []) {
      for (const error of bundle.addResource(new FluentResource(source))) {
        onError(error);
      }
    }
    return bundle;
  });
}

/** The locale for formatting and for React Aria's own strings: the first bundle's first. */
export function primaryLocale(bundles: readonly FluentBundle[]): string {
  return bundles[0]?.locales[0] ?? SOURCE_LOCALE;
}
