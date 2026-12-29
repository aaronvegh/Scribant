/**
 * What every story renders inside: the bundled fonts, the token stylesheet, and the theme chosen
 * in the toolbar. The tests do not use the toolbar; they render each story in every theme
 * themselves (screenshots.ts).
 */

import "@scribant/tokens/fonts.css";
import "@scribant/tokens/themes.css";
import "./preview.css";

import { builtInThemes, defaultTheme } from "@scribant/tokens";
import { setIdiom } from "./idiom.ts";
import { StringsProvider } from "../src/l10n/Strings.tsx";
import { uiResources } from "../src/l10n/resources.ts";
import type { Decorator, Preview } from "@storybook/react-vite";

/**
 * Sets the theme, and frames the story so that a focus ring or shadow is not cut off. A story
 * that fills the window, such as the shell, sets `frame: false`. A story whose component lives
 * inside a column, such as a list or a table, sets `surface: "tile"` to be shown on one, so that
 * its colours are checked against the surface they will have.
 */
const withTheme: Decorator = (Story, context) => {
  const theme: unknown = context.globals["theme"];
  document.documentElement.dataset["theme"] = typeof theme === "string" ? theme : defaultTheme.id;
  return (
    <div className={context.parameters["frame"] === false ? "cl-story-window" : "cl-story"}>
      {context.parameters["surface"] === "tile" ? (
        <div className="cl-story-tile">
          <Story />
        </div>
      ) : (
        <Story />
      )}
    </div>
  );
};

/** A missing string, or one given the wrong arguments, fails the story that shows it. */
function failOnMissing(error: Error): never {
  throw error;
}

/** Every story reads its strings in English, from the library's own resources (decision 0045). */
const withStrings: Decorator = (Story) => (
  <StringsProvider locales={["en"]} resources={uiResources} onError={failOnMissing}>
    <Story />
  </StringsProvider>
);

const preview: Preview = {
  decorators: [withTheme, withStrings],
  /**
   * The idiom (decision 0132): chosen in the toolbar, or by default that of the size the story
   * plays in, so that a story of the iPhone is drawn under touch. The tests set it again for each
   * size they photograph.
   */
  beforeEach: ({ globals, parameters }) => {
    const chosen: unknown = globals["idiom"];
    const playSize: unknown = parameters["playSize"];
    setIdiom(chosen === "touch" ? "iphone" : chosen === "pointer" ? "mac" : typeof playSize === "string" ? playSize : "mac");
  },
  globalTypes: {
    theme: {
      description: "Theme (spec 9.7)",
      toolbar: {
        title: "Theme",
        icon: "paintbrush",
        items: builtInThemes.map((theme) => ({ value: theme.id, title: theme.name })),
        dynamicTitle: true,
      },
    },
    idiom: {
      description: "Idiom (decision 0132)",
      toolbar: {
        title: "Idiom",
        icon: "mobile",
        items: [
          { value: "auto", title: "As the story's size" },
          { value: "touch", title: "Touch (iPhone, iPad)" },
          { value: "pointer", title: "Pointer (Mac)" },
        ],
        dynamicTitle: true,
      },
    },
  },
  initialGlobals: {
    theme: defaultTheme.id,
    idiom: "auto",
  },
  parameters: {
    layout: "fullscreen",
    // axe runs on every story, and a violation fails its test (spec 9.2).
    a11y: { test: "error" },
  },
};

export default preview;
