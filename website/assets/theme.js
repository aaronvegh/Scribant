// Day or night. A page follows the reader's system until they choose with the button in its
// header; the browser then remembers the choice, and sends it nowhere. This runs before the
// page is drawn, so that a page by night never shows a flash of day.

const root = document.documentElement;
const system = window.matchMedia("(prefers-color-scheme: dark)");

function remembered() {
  try {
    const theme = localStorage.getItem("theme");
    return theme === "day" || theme === "night" ? theme : null;
  } catch {
    // A browser that keeps nothing: the system decides.
    return null;
  }
}

const isNight = () => (root.dataset.theme ?? (system.matches ? "night" : "day")) === "night";

const chosen = remembered();
if (chosen !== null) {
  root.dataset.theme = chosen;
}

document.addEventListener("DOMContentLoaded", () => {
  const button = document.querySelector("[data-theme-button]");
  const show = () => button.setAttribute("aria-pressed", String(isNight()));
  button.hidden = false;
  show();
  system.addEventListener("change", show);
  button.addEventListener("click", () => {
    root.dataset.theme = isNight() ? "day" : "night";
    try {
      localStorage.setItem("theme", root.dataset.theme);
    } catch {
      // The choice lasts for this page.
    }
    show();
  });
});
