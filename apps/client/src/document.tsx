// A document's page for a native window (decision 0178): the editor's page and nothing round
// it. The window is the app's own, and so are its toolbar, its formatting bar and its panel of
// comments and versions; the page and the window talk through `native/host.ts`.
import "@scribant/tokens/fonts.css";
import "@scribant/tokens/themes.css";
import "./native/document.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { apply, darkScheme, DEFAULT_APPEARANCE, systemScheme } from "./appearance.ts";
import { DocumentPage } from "./native/DocumentPage.tsx";
import { AppStrings } from "./strings.tsx";

// The window follows the system's light or dark, and so does its page.
apply(DEFAULT_APPEARANCE, systemScheme());
darkScheme().addEventListener("change", () => apply(DEFAULT_APPEARANCE, systemScheme()));

const root = document.getElementById("root");
if (root === null) {
  throw new Error("document.html has no #root");
}
createRoot(root).render(
  <StrictMode>
    <AppStrings>
      <DocumentPage />
    </AppStrings>
  </StrictMode>,
);
