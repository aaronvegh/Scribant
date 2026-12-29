// The home page's tour of the apps, and the larger view of a picture. Without a script the
// tour shows its first picture, and a picture's link opens the picture itself.

/** The one of a picture's two images, by day and by night, that shows now. */
function showing(element) {
  return [...element.querySelectorAll("img")].find((image) => image.offsetParent !== null);
}

/* The tour: a tab for each app. It moves on by itself until the reader chooses a tab or
   pauses it. The line under a tab is the clock: when its animation ends, the next tab comes. */
const tour = document.querySelector("[data-tour]");
if (tour) {
  const list = tour.querySelector('[role="tablist"]');
  const tabs = [...list.querySelectorAll('[role="tab"]')];
  const panels = [...tour.querySelectorAll('[role="tabpanel"]')];
  const pause = tour.querySelector("[data-tour-pause]");
  const still = window.matchMedia("(prefers-reduced-motion: reduce)");

  const play = (playing) => {
    tour.toggleAttribute("data-playing", playing);
    pause.setAttribute("aria-label", playing ? "Pause the tour" : "Play the tour");
  };

  const choose = (index) => {
    tabs.forEach((tab, i) => {
      tab.setAttribute("aria-selected", String(i === index));
      tab.tabIndex = i === index ? 0 : -1;
      panels[i].toggleAttribute("data-current", i === index);
    });
    const tab = tabs[index];
    // On a narrow window the tabs scroll sideways: the chosen one is brought into sight,
    // without moving the page.
    list.scrollTo({ left: tab.offsetLeft - (list.clientWidth - tab.offsetWidth) / 2, behavior: still.matches ? "auto" : "smooth" });
  };

  const current = () => tabs.findIndex((tab) => tab.getAttribute("aria-selected") === "true");

  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => {
      play(false);
      choose(index);
    });
  });
  list.addEventListener("keydown", (event) => {
    const to = { ArrowRight: current() + 1, ArrowLeft: current() - 1, Home: 0, End: tabs.length - 1 }[event.key];
    if (to === undefined) {
      return;
    }
    event.preventDefault();
    const index = (to + tabs.length) % tabs.length;
    play(false);
    choose(index);
    tabs[index].focus();
  });
  list.addEventListener("animationend", () => {
    if (tour.hasAttribute("data-playing")) {
      choose((current() + 1) % tabs.length);
    }
  });
  pause.addEventListener("click", () => play(!tour.hasAttribute("data-playing")));

  // It waits while it is out of sight.
  new IntersectionObserver(([entry]) => tour.toggleAttribute("data-away", !entry.isIntersecting), { threshold: 0.25 }).observe(tour);

  list.hidden = false;
  // Someone who asked for less motion moves it themselves.
  pause.hidden = still.matches;
  play(!still.matches);
}

/* The larger view: the whole picture, with the others a step away. */
const viewer = document.querySelector("[data-viewer]");
if (viewer) {
  const links = [...document.querySelectorAll("[data-larger]")];
  const image = viewer.querySelector("img");
  const caption = viewer.querySelector("[data-viewer-caption]");
  let index = 0;

  const show = (to) => {
    index = (to + links.length) % links.length;
    const small = showing(links[index]);
    image.src = small.currentSrc || small.src;
    image.alt = small.alt;
    caption.textContent = small.alt;
    // Where the picture is wider than the window, it opens at the part the page showed.
    const frame = image.parentElement;
    frame.scrollTo((Number(links[index].style.getPropertyValue("--x")) / 100) * frame.scrollWidth, 0);
  };

  links.forEach((link, i) => {
    link.addEventListener("click", (event) => {
      // A click that asks for a new tab or window gets one.
      if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
        return;
      }
      event.preventDefault();
      viewer.showModal();
      show(i);
    });
  });
  viewer.querySelector("[data-viewer-back]").addEventListener("click", () => show(index - 1));
  viewer.querySelector("[data-viewer-next]").addEventListener("click", () => show(index + 1));
  viewer.querySelector("[data-viewer-close]").addEventListener("click", () => viewer.close());
  viewer.addEventListener("keydown", (event) => {
    if (event.key === "ArrowLeft") {
      show(index - 1);
    } else if (event.key === "ArrowRight") {
      show(index + 1);
    }
  });
  // A click on the dark around the picture closes it.
  viewer.addEventListener("click", (event) => {
    if (event.target === viewer) {
      viewer.close();
    }
  });
}
