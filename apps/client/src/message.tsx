import "@scribant/tokens/fonts.css";
import "@scribant/tokens/themes.css";
import "./app.css";

import * as bridge from "@scribant/bridge";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { apply, cached, systemScheme } from "./appearance.ts";
import { startIdiom } from "./idiom.ts";
import { MessageApp } from "./mail/MessageApp.tsx";
import { AppStrings } from "./strings.tsx";

// A message window: the last appearance applied before the first paint, as
// in the main window.
apply(cached(), systemScheme());
// Touch on iOS and iPadOS, the pointer's on the Mac (decision 0132).
startIdiom(bridge.platform);

const root = document.getElementById("root");
if (root === null) {
  throw new Error("message.html has no #root");
}
createRoot(root).render(
  <StrictMode>
    <AppStrings>
      <MessageApp />
    </AppStrings>
  </StrictMode>,
);
