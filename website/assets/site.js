// What the documentation's pages do with a script: the search, and on a narrow window the
// list of pages behind its button. Without it the pages read the same, with every page
// listed and no search.

const nav = document.querySelector(".site-docs-nav");
const toggle = nav?.querySelector(".site-docs-toggle");
const narrow = window.matchMedia("(max-width: 760px)");

/** On a narrow window the list of pages starts closed, behind "All pages". */
function setClosed(closed) {
  nav.toggleAttribute("data-closed", closed);
  toggle.setAttribute("aria-expanded", String(!closed));
}

if (nav && toggle) {
  toggle.hidden = false;
  setClosed(narrow.matches);
  narrow.addEventListener("change", () => setClosed(narrow.matches));
  toggle.addEventListener("click", () => setClosed(!nav.hasAttribute("data-closed")));
}

const search = document.querySelector("[data-search]");
const field = search?.querySelector("input");
const results = search?.querySelector(".site-search-results");
const groups = nav?.querySelector(".site-docs-groups");
let finder;
let asked = 0;

/** The search's index, read when someone first uses the field: nothing leaves the site. */
function find() {
  finder ??= import(new URL("../pagefind/pagefind.js", import.meta.url).href).then(async (pagefind) => {
    await pagefind.options({ baseUrl: new URL(search.dataset.root, document.baseURI).pathname });
    await pagefind.init();
    return pagefind;
  });
  return finder;
}

function said(words) {
  const line = document.createElement("p");
  line.textContent = words;
  results.replaceChildren(line);
}

async function show(query) {
  const mine = ++asked;
  if (query.trim() === "") {
    results.hidden = true;
    results.replaceChildren();
    if (groups) {
      groups.hidden = false;
    }
    return;
  }
  results.hidden = false;
  if (groups) {
    groups.hidden = true;
  }
  let found;
  try {
    const pagefind = await find();
    const answer = await pagefind.debouncedSearch(query, {}, 150);
    // A newer search was asked for while this one ran.
    if (answer === null || mine !== asked) {
      return;
    }
    found = await Promise.all(answer.results.slice(0, 8).map((result) => result.data()));
  } catch {
    said("The search could not be loaded.");
    return;
  }
  if (mine !== asked) {
    return;
  }
  if (found.length === 0) {
    said("Nothing found.");
    return;
  }
  results.replaceChildren(
    ...found.map((page) => {
      const link = document.createElement("a");
      link.className = "site-search-result";
      link.href = page.url;
      const title = document.createElement("strong");
      title.textContent = page.meta.title ?? page.url;
      const words = document.createElement("span");
      // The index's own excerpt of the page's words, with what was searched for marked.
      words.innerHTML = page.excerpt;
      link.append(title, words);
      return link;
    }),
  );
}

if (search && field && results) {
  field.addEventListener("focus", () => void find().catch(() => {}), { once: true });
  field.addEventListener("input", () => void show(field.value));
  field.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      field.value = "";
      void show("");
    }
  });
}
