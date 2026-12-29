/**
 * The idiom a story is drawn in (decision 0132): touch at an iPhone's or an iPad's size, as the
 * app is on iOS and iPadOS, and the pointer's at the Mac's. Apart from the screenshots, so that
 * the Storybook page itself can use it without the test runner.
 */

/**
 * The idiom a size is drawn in (decision 0132): every size but the Mac's is an iPhone's or an
 * iPad's, and so touch, with iOS's text sizes, margins and 44 px controls.
 */
export function idiomOf(size: string): "touch" | "pointer" {
  return size === "mac" ? "pointer" : "touch";
}

/** Puts the idiom of `size` on the page, as the app does on iOS. */
export function setIdiom(size: string): void {
  if (idiomOf(size) === "touch") {
    document.documentElement.dataset["idiom"] = "touch";
  } else {
    delete document.documentElement.dataset["idiom"];
  }
}
