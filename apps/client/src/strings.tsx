/** The app's strings, with the library's, in the person's languages (decision 0045). */
import { mergeResources, StringsProvider, uiResources } from "@scribant/ui";
import { useEffect, useState, type ReactNode } from "react";

import en from "../locales/en/app.ftl?raw";

const resources = mergeResources(uiResources, { en: [en] });

/** A missing string shows its id; it is logged, not thrown, so the app keeps working. */
function report(error: Error): void {
  console.error(`strings: ${error.message}`);
}

/** Every string below in the system's preferred languages, following them as they change. */
export function AppStrings({ children }: { readonly children: ReactNode }): ReactNode {
  const [locales, setLocales] = useState<readonly string[]>(() => navigator.languages);
  useEffect(() => {
    const changed = (): void => setLocales(navigator.languages);
    window.addEventListener("languagechange", changed);
    return () => window.removeEventListener("languagechange", changed);
  }, []);
  return (
    <StringsProvider locales={locales} resources={resources} onError={report}>
      {children}
    </StringsProvider>
  );
}
