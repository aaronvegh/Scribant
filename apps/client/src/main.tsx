import "@scribant/tokens/fonts.css";
import "@scribant/tokens/themes.css";
import "./app.css";

import * as bridge from "@scribant/bridge";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App.tsx";
import { apply, cached, systemScheme } from "./appearance.ts";
import { startIdiom } from "./idiom.ts";
import { startMeasuring } from "./measure.ts";
import { AppStrings } from "./strings.tsx";

// The last appearance applied, before the first paint; the core's own copy follows (decision 0046).
apply(cached(), systemScheme());
// Touch on iOS and iPadOS, the pointer's on the Mac (decision 0132).
startIdiom(bridge.platform);
// Timings for the performance budgets, only when the app was started to take them (decision 0089).
startMeasuring();

const root = document.getElementById("root");
if (root === null) {
  throw new Error("index.html has no #root");
}
createRoot(root).render(
  <StrictMode>
    <AppStrings>
      <App />
    </AppStrings>
  </StrictMode>,
);
