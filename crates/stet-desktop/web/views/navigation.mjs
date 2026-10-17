// View ids shared by the nav, the tray protocol and inspect.view (UI-CONTRACT
// sections 1, 6, 15). Pure mapping; no DOM.
export const VIEWS = ["review", "history", "settings", "chat", "about"];
export const SETTINGS_PAGES = [
  { id: "general", label: "General" },
  { id: "shortcuts", label: "Shortcuts" },
  { id: "writing", label: "Writing" },
  { id: "models", label: "Models" },
  { id: "chat", label: "Chat" },
  { id: "about", label: "About & Diagnostics" },
];
const TAB_LABELS = { review: "Review", history: "History", settings: "Settings", chat: "Chat", about: "About" };

export function resolveHostView(requested) {
  var text = typeof requested === "string" ? requested.trim() : "";
  if (!text) return { view: "review", settingsPage: null };
  if (text === "welcome") return { view: "welcome", settingsPage: null };
  if (text.indexOf("settings.") === 0) {
    var page = text.slice("settings.".length);
    var known = SETTINGS_PAGES.some(function (entry) { return entry.id === page; });
    return { view: "settings", settingsPage: known ? page : "general" };
  }
  if (VIEWS.includes(text)) {
    return { view: text, settingsPage: text === "settings" ? "general" : null };
  }
  return { view: "review", settingsPage: null };
}

export function welcomeVisible(state, dismissed) {
  if (dismissed === true) return false;
  var settings = state && state.settings;
  return Boolean(settings && typeof settings === "object" && settings.general && settings.general.show_welcome === true);
}

export function initialView(state, dismissed) {
  var requested = state && typeof state.view === "string" ? state.view : "";
  var explicit = requested !== "" && requested !== "review";
  if (explicit) return resolveHostView(requested);
  if (welcomeVisible(state, dismissed)) return { view: "welcome", settingsPage: null };
  return { view: "review", settingsPage: null };
}

export function navigationModel(activeView, activeSettingsPage) {
  // Welcome is a real first-run view outside the nav; no tab may look active while
  // it is displayed.
  var view = activeView;
  var pageId = SETTINGS_PAGES.some(function (page) { return page.id === activeSettingsPage; })
    ? activeSettingsPage
    : "general";
  return {
    activeView: view,
    tabs: VIEWS.map(function (entry) {
      return { view: entry, label: TAB_LABELS[entry], selected: VIEWS.includes(view) && entry === view };
    }),
    settingsPages: SETTINGS_PAGES.map(function (page) {
      return { id: page.id, label: page.label, selected: view === "settings" && page.id === pageId };
    }),
  };
}
