// The Try page (decision 0198): it asks the demo servers' desk for a demo, and shows what the
// app joins it with. The desk gives a token with the demo. It is kept in this browser alone,
// so that the page shows the same demo when it is opened again, and can end it.
//
// Apple's reviewers have a link that ends with `#review=` and a key, which may take a demo
// that is kept for them. A browser never sends what follows the `#` when it asks for a page.

const page = document.querySelector("[data-demo]");

if (page) {
  const words = JSON.parse(document.getElementById("demo-words").textContent);
  const endpoint = page.dataset.endpoint;
  const find = (name) => page.querySelector(`[data-demo-${name}]`);
  const [start, ready, status, button] = ["start", "ready", "status", "button"].map(find);
  const review = new URLSearchParams(location.hash.slice(1)).get("review");
  let token = null;
  /** What waits for the demo to end, or for one to be free. */
  let waiting;

  /** The browser's storage can be shut off: the demo then lasts as long as the page is open. */
  function keep(value) {
    token = value;
    try {
      if (value === null) {
        localStorage.removeItem("demo");
      } else {
        localStorage.setItem("demo", value);
      }
    } catch {}
  }

  try {
    token = localStorage.getItem("demo");
  } catch {}

  async function ask(method, mine) {
    const headers = {};
    if (mine) {
      headers.authorization = `Bearer ${token}`;
    }
    if (review) {
      headers["scribant-review"] = review;
    }
    const response = await fetch(endpoint, { method, headers, cache: "no-store" });
    return { found: response.status !== 404, ...(await response.json()) };
  }

  function say(text, tone) {
    status.textContent = text;
    status.dataset.tone = tone;
    status.hidden = text === "";
  }

  /** A time as a person says it: today at 4:35 PM, or tomorrow; at about, if it is a guess. */
  function when(at, guess = false) {
    const day = (date) => new Date(date.getFullYear(), date.getMonth(), date.getDate());
    const clock = at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    const time = guess ? words.about.replace("TIME", clock) : clock;
    return (day(at) > day(new Date()) ? words.tomorrow : words.today).replace("TIME", time);
  }

  function showStart(text = "", tone = "note") {
    clearTimeout(waiting);
    ready.hidden = true;
    start.hidden = false;
    button.disabled = false;
    say(text, tone);
  }

  function showDemo(demo) {
    const ends = new Date(demo.endsAt);
    find("ends").textContent = words.ends.replace("TIME", when(ends));
    find("link").href = demo.link;
    find("address").textContent = demo.address;
    find("code").textContent = demo.code;
    const qr = find("qr");
    // A code is read with light around it: four squares on each side.
    qr.setAttribute("viewBox", `-4 -4 ${demo.qr.size + 8} ${demo.qr.size + 8}`);
    qr.querySelector("path").setAttribute("d", demo.qr.path);
    start.hidden = true;
    ready.hidden = false;
    clearTimeout(waiting);
    waiting = setTimeout(() => {
      keep(null);
      showStart(words.ended);
    }, Math.max(0, ends - Date.now()));
  }

  /** Nobody can have one now: the page says when to come back, and looks again by itself. */
  function showFull(next) {
    showStart(words.full.replace("TIME", when(new Date(next), true)), "warning");
    button.disabled = true;
    const look = async () => {
      try {
        showAnswer(await ask("GET", false));
      } catch {
        waiting = setTimeout(look, 60_000);
      }
    };
    waiting = setTimeout(look, 60_000);
  }

  function showAnswer(answer) {
    if (answer.demo) {
      if (answer.token) {
        keep(answer.token);
      }
      showDemo(answer.demo);
    } else if (answer.free === false) {
      showFull(answer.next);
    } else if (answer.free) {
      showStart();
    } else {
      showStart(words[answer.reason] ?? words.failed, "warning");
    }
  }

  button.addEventListener("click", async () => {
    button.disabled = true;
    say(words.starting, "note");
    try {
      showAnswer(await ask("POST", false));
    } catch {
      showStart(words.network, "warning");
    }
    if (!ready.hidden) {
      ready.querySelector("h1").focus();
    }
  });

  find("end").addEventListener("click", async () => {
    if (!confirm(words.confirm)) {
      return;
    }
    try {
      await ask("DELETE", true);
      keep(null);
      showStart(words.ended);
    } catch {
      alert(words.network);
    }
  });

  /** As the page opens: the demo this browser has, or whether there is one to start. */
  async function open() {
    if (token !== null) {
      const mine = await ask("GET", true);
      if (mine.demo) {
        showAnswer(mine);
        return;
      }
      if (!mine.found) {
        keep(null);
        showStart(words.ended);
        return;
      }
    }
    showAnswer(await ask("GET", false));
  }

  // The desk did not answer: the button tries again, and says so if it still does not.
  open().catch(() => showStart());
}
