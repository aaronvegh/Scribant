import "@scribant/tokens/fonts.css";
import "@scribant/tokens/themes.css";
import "./app.css";

import * as bridge from "@scribant/bridge";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { apply, cached, systemScheme } from "./appearance.ts";
import { startIdiom } from "./idiom.ts";
import { ComposeApp } from "./mail/ComposeApp.tsx";
import { closeWhenAsked } from "./sheet.ts";
import { AppStrings } from "./strings.tsx";

// A compose window (decision 0075): the last appearance applied before the first paint, as
// in the main window.
apply(cached(), systemScheme());
// Touch on iOS and iPadOS, the pointer's on the Mac (decision 0132).
startIdiom(bridge.platform);
// On iOS a sheet of the system's, which asks the page to close (decision 0129).
closeWhenAsked();

const root = document.getElementById("root");
if (root === null) {
  throw new Error("compose.html has no #root");
}
createRoot(root).render(
  <StrictMode>
    <AppStrings>
      <ComposeApp />
    </AppStrings>
  </StrictMode>,
);
