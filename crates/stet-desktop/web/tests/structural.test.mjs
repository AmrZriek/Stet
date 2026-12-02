// Structural guards for the shipped shell: CSP safety, control coverage and the
// testable seam between markup, app.js and the frozen contract.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const web = join(here, "..");
const read = (name) => readFileSync(join(web, name), "utf8");
const html = read("index.html");
const app = read("app.js");
const css = read("style.css");
const dev = read("dev.html");
const views = ["format", "history", "chat", "settings", "review", "navigation", "welcome", "actions"].map((name) => read("views/" + name + ".mjs"));
const source = [app, ...views].join("\n");

function values(sourceText, attribute) {
  const re = new RegExp(attribute + '="([^"]+)"', "g");
  return [...sourceText.matchAll(re)].map((match) => match[1]);
}

test("Chat keeps requested, launched, reported and measured launch values apart", () => {
  assert.match(html, /id="chat-context-summary"/);
  assert.match(html, /id="chat-context-source"/);
  assert.ok(app.includes("renderLaunchContext(state)"), "the chat settings panel renders the summary");
  assert.ok(app.includes("launchContextModel"), "the summary uses the pure view model");
  assert.ok(css.includes(".context-summary"), "the summary has its own layout");
});

test("every contract view and settings sub-view has a section", () => {
  for (const view of ["review", "history", "settings", "chat", "about", "welcome"]) {
    assert.match(html, new RegExp('id="view-' + view + '"'), "missing view " + view);
  }
  for (const page of ["general", "shortcuts", "writing", "models", "chat", "about"]) {
    assert.match(html, new RegExp('id="settings-' + page + '"'), "missing settings page " + page);
  }
});

test("no prototype tab strip exists in the shell", () => {
  assert.ok(!/class="[^"]*\btabs?\b[^"]*"/.test(html), "a tab strip class must not ship");
  assert.ok(!html.includes('id="views-nav"'), "the prototype view nav must not ship");
  assert.deepEqual(values(html, "data-view"), [], "data-view screen buttons must not ship");
  assert.ok(!/\.tabs?\b/.test(css), ".tab CSS must not ship");
  assert.ok(!app.includes('querySelectorAll(".tab")'), "app.js must not wire tabs");
  assert.ok(!app.includes('closest("[data-view]")'), "app.js must not handle data-view clicks");
  assert.ok(!app.includes("view-tabs"), "app.js must not render a tab signature");
});

test("settings nav links are exactly the six frozen sub-views", () => {
  assert.deepEqual(values(html, "data-settings"), ["general", "shortcuts", "writing", "models", "chat", "about"]);
});

test("every click action in the markup is dispatched by app.js", () => {
  const actions = values(html, "data-action");
  assert.ok(actions.length >= 30, "expected product controls, found " + actions.length);
  for (const name of actions) {
    assert.ok(app.includes('"' + name + '"'), name + " has no dispatcher string in app.js");
    const handlers = [...app.matchAll(/^\s{2}"([a-z-]+)": (?:async )?function \(/gm)].map((match) => match[1]);
    assert.ok(handlers.includes(name), name + " is not in CLICK_ACTIONS");
  }
});

test("every id app.js reads exists in the markup", () => {
  const ids = new Set();
  for (const match of app.matchAll(/byId\("([^"]+)"\)/g)) ids.add(match[1]);
  for (const match of app.matchAll(/getElementById\("([^"]+)"\)/g)) ids.add(match[1]);
  assert.ok(ids.size > 40, "expected the shell to be addressed by id, found " + ids.size);
  for (const id of ids) assert.ok(html.includes('id="' + id + '"'), "app.js reads missing id " + id);
});

test("the minimum controls per surface exist (contract section 8)", () => {
  const required = [
    "replace", "copy-corrected", "copy-original", "rerun", "retry", "undo", "discard", "cancel",
    "history-clear", "reset-section", "shortcut-save", "shortcut-cancel",
    "strength-new", "strength-save", "template-new", "template-save",
    "protected-term-add", "additional-instructions-save",
    "choose-server", "choose-model", "paths-save", "load", "model-unload", "model-restart",
    "chat-send", "chat-cancel", "chat-clear", "welcome-dismiss",
    "update-check", "update-stage", "update-install", "update-restart", "update-rollback", "update-recover", "open-logs", "export-diagnostics",
    "open-help",
  ];
  for (const name of required) assert.ok(app.includes('"' + name + '"'), "missing control " + name);
});

test("CSP: no inline style, script or handlers, no external assets", () => {
  assert.ok(!/<style[\s>]/i.test(html), "inline <style> is blocked by style-src self");
  assert.ok(!/\sstyle\s*=/i.test(html), "inline style attributes are blocked");
  assert.ok(!/\son[a-z]+\s*=/i.test(html), "inline event handlers are blocked");
  assert.ok(!/<script(?![^>]*\bsrc=)[^>]*>/i.test(html), "inline <script> is blocked");
  assert.ok(!/\beval\s*\(/.test(source), "eval is blocked by CSP");
  assert.ok(!/new\s+Function/.test(source), "new Function is blocked by CSP");
  assert.ok(!/\binnerHTML\b|\binsertAdjacentHTML\b|document\.write/.test(source), "user text must use textContent");
  assert.ok(!/(src|href)="(https?:)?\/\//i.test(html), "no external assets allowed");
  assert.ok(!/https?:\/\//.test(html + source + css), "no http(s) string may ship; support text stays local");
  assert.ok(!/@import|url\(\s*['"]?https?:/i.test(css), "no external CSS assets allowed");
});

test("dev harness cannot leak into the shipped page", () => {
  assert.ok(!html.includes("dev.html"), "index.html must not reference dev.html");
  assert.ok(!html.includes("dev-mock.js"), "index.html must not reference the mock");
  const normalized = dev.replace(/\r\n/g, "\n")
    .replace('<script src="dev-mock.js"></script>\n', "")
    .replace("<title>Stet V2 \u2014 design preview</title>", "<title>Stet V2</title>");
  assert.equal(normalized, html.replace(/\r\n/g, "\n"), "dev.html drifted from index.html; regenerate it");
});

test("events and polling follow contract section 6", () => {
  assert.ok(app.includes('"stet://navigate"'));
  assert.ok(app.includes('"stet://notice"'));
  assert.ok(app.includes('"stet://stream"'), "the host's stream event must be consumed");
  assert.match(app, /POLL_STREAM_MS = 50/);
  assert.match(app, /POLL_IDLE_MS = 400/);
  assert.match(app, /setTimeout\(runPoll,\s*delay\)/);
  assert.ok(!/setInterval\(poll/.test(app), "the fixed 400 ms tick must be gone");
});

test("app modules are local ES modules only", () => {
  for (const match of app.matchAll(/from\s+"([^"]+)"/g)) {
    assert.ok(match[1].startsWith("./"), "non-local import " + match[1]);
  }
});

test("built-in editors explain profile overrides and a saved reset", () => {
  assert.ok(html.includes("Reset to default restores the shipped text in the editor; Save applies it."));
  assert.ok(html.includes('id="strength-default"'));
  assert.ok(html.includes('id="template-default"'));
});

test("draft-only controls never ship", () => {
  for (const banned of ["toggle-clean", "clean-view", "Clean view", "System states", "Components", "Tray menu", "prototype tab"]) {
    assert.ok(!html.includes(banned) && !source.includes(banned), "draft-only control present: " + banned);
  }
});

test("the diff legend is true: blue marks manual edits and streaming fakes no diff", () => {
  assert.ok(css.includes(".change del{color:var(--red)"), "removed text is red");
  assert.ok(!css.includes(".change.is-edited del{color:var(--blue)"), "manual edits do not turn removed text blue");
  assert.ok(css.includes(".change.is-edited ins{color:var(--blue)"), "a manual edit's replacement is blue");
  assert.ok(app.includes('segment.edited ? "change is-edited" : "change"'), "the edited flag must reach the DOM");
  assert.ok(!css.includes(".stream-change"), "provisional streaming text must not wear diff colours");
  assert.ok(!app.includes("stream-change"), "app.js must not render streaming as a diff");
});

test("welcome sample renders through the inline diff wrapper", () => {
  assert.ok(app.includes('el("span", "change light")'), "the sample must use the red/green diff wrapper");
  assert.ok(!app.includes('holder.append(el("del"'), "a bare del/ins pair is not the approved diff rendering");
});

test("the review pane never paints the accent focus ring around the document", () => {
  // Focus lands on the pane after every capture, so a document-sized accent outline reads as
  // a yellow border around the window.
  assert.match(css, /\.review-document:focus-visible\s*\{[^}]*outline:\s*none/);
  assert.match(app, /focus\(\{ preventScroll: true, focusVisible: false \}\)/,
    "neutral focus must not request a visible focus ring");
});

test("user text is rendering-safe and direction-isolated", () => {
  assert.ok(html.includes('id="review" tabindex="0"'));
  assert.match(html, /id="review"[^>]*dir="auto"/);
  assert.match(html, /id="original-panel"[^>]*dir="auto"/);
  assert.match(html, /id="replacement"[^>]*dir="auto"/);
  assert.ok(app.includes('documentBox.dir = "auto"'));
});

test("history count and unavailable-surface reasons have single rendering sources", () => {
  assert.ok(app.includes('setText("history-total", model.summary)'));
  assert.ok(app.includes('setText("history-summary", filteredLabel)'));
  assert.ok(!app.includes('model.count + " of " + model.cap + " stored"'));
  assert.ok(html.includes('id="surface-unavailable"'));
  assert.ok(app.includes("unavailableSurfaces(state)"));
  assert.ok(app.includes("hardwareDisplayValue(row.key, row.value)"));
  assert.ok(app.includes("splitReadonly(rows)"));
});

test("history detail is opened and closed through the frozen actions", () => {
  assert.ok(app.includes('"history_open"'));
  assert.ok(app.includes('"history_close"'));
});

test("review keeps its keyboard menu and focus return behaviour", () => {
  assert.ok(app.includes("event.shiftKey") && app.includes('"F10"'));
  assert.ok(app.includes("ContextMenu"));
  assert.ok(app.includes("ArrowDown") && app.includes("ArrowUp"));
  assert.ok(app.includes("menuContext.returnFocus.focus()"));
});

test("the request-disclosure cap matches the card that owns it", () => {
  // Regression: this rule was `.view > .model-requests[open]`, but every disclosure is a
  // grandchild of .view (inside .window), so it matched nothing. Computed max-height stayed
  // `none` and a real payload pushed Rerun/Discard below a viewport that has no scroll
  // container, leaving them unreachable.
  const rule = css.match(/([^{}\n]+)\{[^}]*max-height:30vh[^}]*\}/);
  assert.ok(rule, "the tall-payload cap must exist");
  const selector = rule[1].trim();
  assert.ok(!/\.view\s*>/.test(selector), "the disclosure is a grandchild of .view, so a child combinator cannot match");
  assert.match(selector, /^\.window\s*>\s*\.model-requests\[open\]$/);
  assert.match(rule[0], /overflow:auto/, "a capped payload must scroll instead of pushing the footer away");
  const about = html.slice(html.indexOf('<section class="view" id="view-about"'), html.indexOf('<section class="view" id="view-welcome"'));
  assert.match(about, /<details class="model-requests request-diagnostics">/);
  assert.match(about, /id="requests-writing"/);
  assert.match(about, /id="requests-chat"/);
  const review = html.slice(html.indexOf('<section class="view" id="view-review"'), html.indexOf('<section class="view" id="view-history"'));
  const chat = html.slice(html.indexOf('<section class="view" id="view-chat"'), html.indexOf('<section class="view" id="view-about"'));
  assert.doesNotMatch(review + chat, /Model request inspection/);
});

test("download menus are a collapsed submenu below the model in use", () => {
  // The Models page opens on the active model; downloads must not read as a second model
  // chooser directly under it. Both shipped and preview markup carry the same details block.
  for (const [name, markup] of [["index.html", html], ["dev.html", dev]]) {
    const at = markup.indexOf('id="model-downloads"');
    assert.ok(at > 0, name + " is missing the downloads section");
    const open = markup.lastIndexOf("<details", at);
    assert.ok(open > 0 && open < at, name + ": model-downloads must be a <details> element");
    assert.ok(!markup.slice(open, at).includes(" open"), name + ": downloads must start collapsed");
    assert.match(markup.slice(at, at + 120), /<summary>[^<]+<\/summary>/, name + ": details needs a summary");
    const modelInUse = markup.indexOf("Model in use");
    assert.ok(modelInUse > 0 && modelInUse < at, name + ": Model in use must precede downloads");
  }
});

test("Review card and field-rows remain bounded and wrappable at small viewports", () => {
  assert.match(css, /\.field-row\{[^}]*flex-wrap:wrap/);
  assert.match(css, /\.review-toolbar\{[^}]*flex-wrap:wrap/);
  assert.match(css, /\.review-document\{[^}]*min-height:96px/);
  assert.match(css, /\.window\{[^}]*overflow-y:auto/);
});
