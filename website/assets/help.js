// The Help page's form (decision 0194). It posts the question to the form's service, which
// sends it to our support mailbox as mail, and says what happened.
//
// The service gives the page a token when the page opens, and takes a post only with a
// token that is some seconds old and not used before: a program that posts without reading
// the page is turned away. So the form needs this script; without it, the page says so.

const form = document.querySelector("[data-help-form]");
const sent = document.querySelector("[data-sent]");

/** How long the service makes a new token wait, with a little more. */
const WAIT = 5000;

/** The largest file the service takes. */
const MAX_FILE = 10 * 1024 * 1024;

if (form && sent) {
  const words = JSON.parse(document.getElementById("help-words").textContent);
  const endpoint = form.dataset.endpoint;
  const status = form.querySelector("[data-status]");
  const button = form.querySelector('button[type="submit"]');
  let token = null;

  /** Asks the service for a token. */
  async function open() {
    const response = await fetch(endpoint, { cache: "no-store" });
    if (!response.ok) {
      throw new Error(`the service answered ${response.status}`);
    }
    token = (await response.json()).token;
  }

  function say(text, tone) {
    status.textContent = text;
    status.dataset.tone = tone;
    status.hidden = text === "";
  }

  /** Marks the field at fault, and puts the cursor in it. */
  function mark(name) {
    for (const control of form.elements) {
      control.removeAttribute?.("aria-invalid");
    }
    const control = name ? form.elements.namedItem(name) : null;
    if (control) {
      control.setAttribute("aria-invalid", "true");
      control.focus();
    }
  }

  /** What the browser itself finds wrong, as the service would say it. */
  function wrong() {
    for (const control of form.elements) {
      if (!control.willValidate || control.validity.valid) {
        continue;
      }
      const v = control.validity;
      const reason = v.valueMissing ? "missing" : v.tooShort ? "too_short" : v.tooLong ? "too_long" : v.typeMismatch ? "email" : "other";
      return { sent: false, reason, field: control.name };
    }
    const file = form.elements.namedItem("file").files[0];
    if (file && file.size > MAX_FILE) {
      return { sent: false, reason: "file_size", field: "file" };
    }
    return null;
  }

  /** Posts the form. A token too new, or one the service no longer knows, is tried once more. */
  async function send(again) {
    try {
      if (token === null) {
        await open();
      }
      const response = await fetch(`${endpoint}?token=${encodeURIComponent(token)}`, { method: "POST", body: new FormData(form) });
      const answer = await response.json();
      if (answer.sent || again || (answer.reason !== "too_soon" && answer.reason !== "expired")) {
        return answer;
      }
      if (answer.reason === "expired") {
        await open();
      }
    } catch {
      return { sent: false, reason: "network" };
    }
    await new Promise((resolve) => setTimeout(resolve, WAIT));
    return send(true);
  }

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    let answer = wrong();
    if (answer === null) {
      button.disabled = true;
      mark(null);
      say(words.sending, "note");
      answer = await send(false);
      button.disabled = false;
    }
    if (answer.sent) {
      sent.querySelector("[data-sent-email]").textContent = form.elements.namedItem("email").value.trim();
      form.hidden = true;
      sent.hidden = false;
      sent.querySelector("h2").focus();
      return;
    }
    // The service used the token up, unless it stopped at what the form itself holds.
    if (!answer.field) {
      token = null;
    }
    say(words[answer.reason] ?? words.other, "warning");
    mark(answer.field);
  });

  // The token is asked for when the page opens, so that it is old enough when the person
  // has written their question.
  open().catch(() => {});
  button.disabled = false;
}
