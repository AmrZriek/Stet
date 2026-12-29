import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { VIEWS, welcomeVisible, initialView, navigationModel, resolveHostView } from "../views/navigation.mjs";
import { inspect } from "./fixtures.mjs";

const web = join(dirname(fileURLToPath(import.meta.url)), "..");
const html = readFileSync(join(web, "index.html"), "utf8");
const app = readFileSync(join(web, "app.js"), "utf8");

function viewMarkup(view) {
  const start = html.indexOf('id="view-' + view + '"');
  assert.notEqual(start, -1, "missing view section " + view);
  const end = html.indexOf("</section>", start);
  assert.notEqual(end, -1, "unterminated view section " + view);
  return html.slice(start, end);
}

test("the five frozen view ids are unchanged", () => {
  assert.deepEqual(VIEWS, ["review", "history", "settings", "chat", "about"]);
});

test("settings navigation lists the six frozen sub-views and follows the requested id", () => {
  const model = navigationModel("settings", "writing");
  assert.deepEqual(model.settingsPages.map((page) => page.label), [
    "General", "Shortcuts", "Writing", "Models", "Chat", "About & Diagnostics",
  ]);
  assert.deepEqual(model.settingsPages.filter((page) => page.selected).map((page) => page.id), ["writing"]);
});

test("settings About renders the panel instead of redirecting to another surface", () => {
  const settings = viewMarkup("settings");
  assert.match(settings, /id="settings-about-mount"/, "Settings - About owns the full panel");
  assert.ok(!/data-view-target="about"/.test(settings), "Settings - About must not be a redirect stub");
  const appSource = readFileSync(join(web, "app.js"), "utf8");
  assert.match(appSource, /for \(const id of \["about-mount", "settings-about-mount"\]\)/, "both surfaces must render the panel");
});

test("the standalone Help panel opens Settings directly", () => {
  assert.match(viewMarkup("about"), /data-view-target="settings" data-settings-page="general"[^>]*>Open Settings</);
});

test("the navigation model carries no tab strip", () => {
  const model = navigationModel("history", "general");
  assert.equal("tabs" in model, false);
  assert.deepEqual(Object.keys(model), ["settingsPages"]);
  assert.deepEqual(navigationModel("welcome", "general").settingsPages.filter((page) => page.selected), []);
});

test("host view ids map, including settings sub-views and welcome", () => {
  assert.deepEqual(resolveHostView("history"), { view: "history", settingsPage: null });
  assert.deepEqual(resolveHostView("about"), { view: "about", settingsPage: null });
  assert.deepEqual(resolveHostView("welcome"), { view: "welcome", settingsPage: null });
  assert.deepEqual(resolveHostView("settings.writing"), { view: "settings", settingsPage: "writing" });
  assert.deepEqual(resolveHostView("settings.about"), { view: "settings", settingsPage: "about" });
  assert.deepEqual(resolveHostView("settings"), { view: "settings", settingsPage: "general" });
  assert.deepEqual(resolveHostView("design"), { view: "review", settingsPage: null });
  assert.deepEqual(resolveHostView(undefined), { view: "review", settingsPage: null });
});

test("unknown settings pages fall back to general", () => {
  assert.deepEqual(resolveHostView("settings.privacy"), { view: "settings", settingsPage: "general" });
});

test("one app-bar control returns every secondary view to Review", () => {
  assert.ok(html.includes('id="app-back"'), "the app bar needs a back control");
  assert.match(html, /id="app-back"[^>]*data-view-target="review"/, "the back control must target review");
  assert.ok(html.includes('aria-label="Back to review"'), "the back control needs its accessible name");
  assert.ok(html.includes('title="Back to review"'), "the back control needs its title");
  assert.ok(!/id="app-back"[^>]*data-action=/.test(html), "the back control must not dispatch an action that could discard a proof");
  assert.match(app, /setHidden\("app-back", target\.view === "review" \|\| target\.view === "welcome"\)/, "Review and Welcome must hide the back control");
  for (const view of ["history", "settings", "chat", "about"]) {
    assert.ok(!viewMarkup(view).includes('id="close-' + view + '"'), view + " must not repeat a per-view close control");
  }
});

test("product surfaces stay reachable through contextual controls", () => {
  const review = viewMarkup("review");
  assert.match(review, /id="review-model"[^>]*data-view-target="settings" data-settings-page="models"/, "Review must open Settings - Models from the model chip");
  assert.match(review, /id="ask-about-text"[^>]*data-action="ask"/, "Review must carry the Ask control");
  assert.ok(app.includes('"ask": function () { showView("chat"'), "the Ask control must open Chat");
  assert.match(viewMarkup("settings"), /data-view-target="history"[^>]*>Open History</, "Settings - General must open History");
  assert.match(viewMarkup("chat"), /id="chat-model"/, "Chat must keep its model line");
  assert.ok(!viewMarkup("chat").includes('data-view-target="review"'), "Chat must not repeat the app-bar back control");
  assert.ok(!html.includes("Back to proof"), "Chat returns to the review, not to proof");
  assert.ok(app.includes("viewTarget.dataset.viewTarget"), "the data-view-target handler must read its own dataset key");
  assert.ok(!app.includes("viewTarget.dataset.view,"), "the data-view-target handler must not read a missing dataset key");
});

test("welcome shows only while show_welcome is true and it is not dismissed", () => {
  assert.equal(welcomeVisible(inspect(), false), true);
  assert.equal(welcomeVisible(inspect(), true), false);
  assert.equal(welcomeVisible(inspect({ settings: { general: { show_welcome: false } } }), false), false);
  const noSettings = inspect();
  delete noSettings.settings;
  assert.equal(welcomeVisible(noSettings, false), false);
});

test("first view honours a settings sub-view, otherwise welcome, otherwise review", () => {
  assert.deepEqual(initialView(inspect(), false), { view: "welcome", settingsPage: null });
  assert.deepEqual(initialView(inspect(), true), { view: "review", settingsPage: null });
  assert.deepEqual(initialView(inspect({ view: "settings.models" }), false), { view: "settings", settingsPage: "models" });
  assert.deepEqual(initialView(inspect({ view: "history" }), false), { view: "history", settingsPage: null });
  assert.deepEqual(initialView(inspect({ settings: { general: { show_welcome: false } }, view: "about" }), false), { view: "about", settingsPage: null });
});
