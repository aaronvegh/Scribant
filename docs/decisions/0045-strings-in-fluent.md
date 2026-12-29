# 0045: Every string in Fluent, checked on every change

- **Date:** 2026-11-15
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 9.4, 9.2

## Question

Phase 1 step 12 asks for "every string in Fluent from the first screen". Spec 9.4 says English at launch, French next, every string translatable from the first release, dates, numbers and sorting localised, and right-to-left languages later. The spec does not say:

- which Fluent libraries, and where the strings live;
- how the component library, which has strings of its own, gets them;
- how code that chooses what to say, away from React, says it;
- how anyone knows that every string is in Fluent, and stays there;
- how dates and numbers follow the person's region;
- what happens to the errors the core gives in English.

## Decision

### Project Fluent's own libraries

`@fluent/bundle` formats messages, `@fluent/react` provides them to React, and `@fluent/langneg` chooses the languages. `@fluent/syntax` parses `.ftl` files in the check below. All four are Apache-2.0, which `deny.toml` already allows, and the npm licence check passes.

### Each package keeps its own strings

- The component library's strings are in `packages/ui/locales/<locale>/ui.ftl`: the app bar, tab states, the workspace, the org switcher and the defaults of Sheet and Banner.
- The app's strings are in `apps/client/locales/<locale>/app.ftl`.
- English (`en`) is the source language and the last fallback. It is written in the spelling the spec uses.
- The app merges both sets of resources. An id is given in one package only, and the check below enforces this.

### One provider, one hook

- `StringsProvider` (in `@coldline/ui`) sits at the root. It chooses the languages from `navigator.languages`, builds a bundle for each, and gives React Aria's `I18nProvider` the same locale, so React Aria's own strings (such as "Clear search") and formats follow too. The app follows `languagechange`, so a change of the system's languages applies without a restart.
- Components call `const t = useStrings()` and `t("id", { args })`.
- `<Localized>` is used where a message holds markup, such as the org found at enrolment ("**Northwind Labs** at …").
- Code away from React returns a `Message`, made with `msg("id", { args })`, and the component turns it into words. The account status lines, refusal reasons, change descriptions and command errors work this way. Their tests read each message through the real English `.ftl`, so they check the words, plurals and arguments as well as the logic.

### Dates and numbers follow the person's region

Each bundle is made for the person's own locale when they read its language. An English reader in Canada gets the English strings with Canadian number and date formats, and the `en` file is not duplicated per region. Plurals use Fluent's selectors, with CLDR rules from `Intl`.

### No isolation marks until right-to-left

Fluent wraps each argument in Unicode isolation marks by default. These are invisible but change the text, including the names that assistive technology reads. They matter only beside right-to-left text, which comes later (spec 9.4). They are off until the first right-to-left language, which turns them back on.

### Missing strings fail the tests; in the app they are logged

- In the story tests, a missing id, or a message given the wrong arguments, throws, so the story that shows it fails.
- In the app, the problem is logged and the message's id is shown, so the app keeps working.

### `scripts/strings.mjs` checks every change

It runs in CI's TypeScript job, with a self-test against fixtures that holds an example of each kind of mistake. For the library and the app, it checks:

- every `.ftl` parses;
- every id used in code (`t("…")`, `msg("…")` or `<Localized id="…">`) is in the English `.ftl`, with exactly the arguments its message uses;
- every English message is used;
- another language has no id or argument that English lacks;
- no id is given in both packages;
- no words are written in code: no text in JSX, no literal in a text attribute (`aria-label`, `placeholder`, `label` and so on), and no string literal that reads as prose.

A line marked `strings:` with a reason is exempt. Two are marked: the product's name in the wordmark, and the PEM header shown as an example certificate.

Stories, tests and fixtures hold sample data, not the product's strings, and are not checked. Errors thrown or written to the console are for developers and are not checked either.

### The core's errors are a detail inside a sentence

The core and the server give an error's message in English. The app shows each error in a sentence in the person's language, such as "The server refused: …", with the core's message as the detail inside it. Translating the details themselves needs the core to give its errors as codes with arguments. That is recorded for the French translation, when it is first needed.

## Consequences

- Adding French means adding `locales/fr/*.ftl` beside each `en` file. The check rejects any id or argument the French has that English lacks.
- The native menu bar and OS notifications, the next pieces of step 12, take their strings from the same files.
- Apps from step 13 on keep their strings in their own `.ftl`, under the same check.
