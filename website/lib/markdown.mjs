// Turns a page's Markdown into the site's HTML (decision 0193).
//
// What it adds to plain Markdown:
// - `{{name}}` and the other words of site.json, written once there and used everywhere;
// - an id on each heading, and the list of second-level headings for "On this page";
// - a note or a warning, written as GitHub writes one: a quotation that begins `[!NOTE]`,
//   `[!TIP]` or `[!WARNING]`;
// - curled quotation marks in place of the plain ones a keyboard types;
// - a picture alone in its paragraph, drawn as a figure with its title as the caption.

import { Marked } from "marked";

import { icon } from "./icons.mjs";

/** Text made safe to put in HTML. */
export function escape(text) {
  return String(text).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
}

/**
 * Puts the site's words in place of `{{key}}`. A key the site does not have is a mistake in
 * the page, and is said, so that no page is published with a hole in it.
 */
export function fill(text, words, where = "the page") {
  return text.replace(/\{\{([a-z_]+)\}\}/g, (_, key) => {
    const word = words[key];
    if (word === undefined || word === null) {
      throw new Error(`${where}: {{${key}}} is not one of the site's words`);
    }
    return word;
  });
}

/** A heading's words as an id: lower case, its words joined with hyphens. */
export function slug(text) {
  return text
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
}

/** The front matter of a page (`key: value` lines between `---` lines) and what follows it. */
export function frontMatter(source, where = "the page") {
  const match = /^---\n([\s\S]*?)\n---\n?/.exec(source);
  if (match === null) {
    return { data: {}, body: source };
  }
  const data = {};
  for (const line of match[1].split("\n")) {
    if (line.trim() === "") {
      continue;
    }
    const colon = line.indexOf(":");
    if (colon < 1) {
      throw new Error(`${where}: the front matter line "${line}" is not "key: value"`);
    }
    data[line.slice(0, colon).trim()] = line.slice(colon + 1).trim();
  }
  return { data, body: source.slice(match[0].length) };
}

const CALLOUTS = {
  NOTE: { tone: "note", glyph: "info" },
  TIP: { tone: "good", glyph: "check" },
  WARNING: { tone: "warning", glyph: "shield-check" },
};

/**
 * Plain quotation marks as the curled ones a printer sets: an apostrophe inside or after a
 * word, and a pair of double marks around words. Code is never passed here.
 */
export function curl(text) {
  return text
    .replace(/(?<=[\p{L}\p{N}])'/gu, "’")
    .replace(/(^|[\s(\[])"(?=\S)/g, "$1“")
    .replace(/"/g, "”");
}

/** The plain words of a run of inline tokens, for a heading's id and the page's list. */
function words(tokens) {
  return tokens.map((token) => (token.tokens ? words(token.tokens) : (token.text ?? ""))).join("");
}

/**
 * A page's Markdown as HTML.
 *
 * `picture(name)` answers for a picture named in the page: its address from this page, and
 * its width and height; `figure` writes it. `link(href)` answers for a link to another page of the site, written
 * from the site's root, with its address from this page.
 */
export function render(markdown, { picture, figure, link }) {
  const headings = [];
  const used = new Map();
  const marked = new Marked({ gfm: true });
  marked.use({
    walkTokens(token) {
      // Words a person reads, not code and not what a link or a picture points at.
      if (token.type === "text" && token.tokens === undefined) {
        token.text = curl(token.text);
      }
    },
    renderer: {
      heading({ tokens, depth }) {
        const text = words(tokens);
        let id = slug(text);
        // Two headings with the same words on one page: the second is numbered.
        const count = used.get(id) ?? 0;
        used.set(id, count + 1);
        if (count > 0) {
          id = `${id}-${count + 1}`;
        }
        if (depth === 2) {
          headings.push({ id, text });
        }
        return `<h${depth} id="${id}">${this.parser.parseInline(tokens)}</h${depth}>\n`;
      },
      code({ text }) {
        return `<pre class="site-code" tabindex="0"><code>${escape(text)}</code></pre>\n`;
      },
      blockquote({ tokens }) {
        const first = tokens[0];
        const marker = first?.type === "paragraph" ? /^\[!([A-Z]+)\]\s*/.exec(first.text) : null;
        if (marker === null) {
          return `<blockquote>${this.parser.parse(tokens)}</blockquote>\n`;
        }
        const callout = CALLOUTS[marker[1]];
        if (callout === undefined) {
          throw new Error(`[!${marker[1]}] is not a kind of note: use NOTE, TIP or WARNING`);
        }
        const lead = first.tokens[0];
        lead.text = lead.text.replace(/^\[![A-Z]+\]\s*/, "");
        lead.raw = lead.text;
        return `<aside class="site-callout" data-tone="${callout.tone}">${icon(callout.glyph, "site-callout-icon")}<div>${this.parser.parse(tokens)}</div></aside>\n`;
      },
      paragraph({ tokens }) {
        if (tokens.length === 1 && tokens[0].type === "image") {
          const { href, title, text } = tokens[0];
          const found = picture(href);
          const caption = title ? `<figcaption>${escape(title)}</figcaption>` : "";
          return `<figure class="site-figure" data-device="${found.device}">${figure({ ...found, alt: text })}${caption}</figure>\n`;
        }
        return `<p>${this.parser.parseInline(tokens)}</p>\n`;
      },
      image() {
        throw new Error("a picture goes alone in its own paragraph");
      },
      link({ href, title, tokens }) {
        const inside = this.parser.parseInline(tokens);
        const hint = title ? ` title="${escape(title)}"` : "";
        return `<a href="${escape(link(href))}"${hint}>${inside}</a>`;
      },
      table(token) {
        const cell = (tag, c) => `<${tag}${c.align ? ` style="text-align: ${c.align}"` : ""}>${this.parser.parseInline(c.tokens)}</${tag}>`;
        const head = `<tr>${token.header.map((c) => cell("th", c)).join("")}</tr>`;
        const rows = token.rows.map((row) => `<tr>${row.map((c) => cell("td", c)).join("")}</tr>`).join("\n");
        // A wide table scrolls by itself, and the keyboard can reach it to scroll it.
        return `<div class="site-table" tabindex="0" role="group" aria-label="Table"><table><thead>${head}</thead><tbody>${rows}</tbody></table></div>\n`;
      },
    },
  });
  const html = marked.parse(markdown);
  return { html, headings };
}
