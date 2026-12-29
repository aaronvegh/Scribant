// The brand's colours and typefaces for the site (decision 0195), as custom properties. The icon
// and the wordmark are drawn in the same colours by docs/brand/letters.py, and the native apps
// use them from Shared/Brand.swift.

/** What stays the same by day and by night. */
export const BRAND = {
  gold: "#F2A93B",
  cream: "#FFF4DC",
  ink: "#1F1524",
  "heading-font": "Newsreader, Georgia, serif",
  "heading-weight": "600",
  "body-font": "Inter, system-ui, sans-serif",
  "mono-font": "'JetBrains Mono', ui-monospace, monospace",
};

/** The page by day: what each colour is for. */
export const DAY = {
  "color-scheme": "light",
  "--ground": "#FFFCF5",
  "--band": "#F8F0E1",
  "--text": "#1F1524",
  "--link": "#4F2460",
  "--button": "#4F2460",
  "--button-pressed": "#2E1437",
  "--top": "#3A1A45",
  "--foot": "#241029",
  "--code": "#241029",
  "--red": "#C93A2B",
  "--blue": "#2A5A94",
  "--green": "#1F7A4D",
  "--wash": "30%",
};

/** The page by night, in the colours the apps have then. */
export const NIGHT = {
  "color-scheme": "dark",
  "--ground": "#19141C",
  "--band": "#221A27",
  "--text": "#F3EADB",
  "--link": "#D9B2E6",
  "--button": "#7A4390",
  "--button-pressed": "#8E54A5",
  "--top": "#2E1437",
  "--foot": "#100C12",
  "--code": "#100C12",
  "--red": "#EE7D6F",
  "--blue": "#8DB6E8",
  "--green": "#6CC498",
  "--wash": "20%",
};
