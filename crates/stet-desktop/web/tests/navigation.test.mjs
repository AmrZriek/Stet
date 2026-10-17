import test from "node:test";
import assert from "node:assert/strict";
import { VIEWS, welcomeVisible, initialView, navigationModel, resolveHostView } from "../views/navigation.mjs";
import { inspect } from "./fixtures.mjs";

test("the nav is the frozen five views", () => {
  assert.deepEqual(VIEWS, ["review", "history", "settings", "chat", "about"]);
});

test("settings navigation lists the six frozen sub-views and follows the requested id", () => {
  const model = navigationModel("settings", "writing");
  assert.deepEqual(model.settingsPages.map((page) => page.label), [
    "General", "Shortcuts", "Writing", "Models", "Chat", "About & Diagnostics",
  ]);
  assert.equal(model.settingsPages[2].selected, true);
  assert.equal(model.tabs.find((tab) => tab.view === "settings").selected, true);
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

test("welcome marks no nav item active", () => {
  const model = navigationModel("welcome", "general");
  assert.equal(model.tabs.every((tab) => tab.selected === false), true);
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
