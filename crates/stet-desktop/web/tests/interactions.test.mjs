// Execute the shipped event handlers with a small DOM/bridge stand-in. These
// tests exercise dispatch and rejection paths, not browser layout or native input.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import * as actions from "../views/actions.mjs";
import * as settings from "../views/settings.mjs";
import * as chat from "../views/chat.mjs";
import * as review from "../views/review.mjs";
import * as history from "../views/history.mjs";
import { inspect } from "./fixtures.mjs";

function harness(invoke = async () => {}) {
  const nodes = new Map();
  function node(id) {
    if (!nodes.has(id)) {
      const handlers = new Map();
      const entry = {
        id, value: "", textContent: "", hidden: true, open: false,
        returnValue: "", dataset: {}, children: [], disabled: false,
        classList: { toggle() {} },
        addEventListener(name, handler) { handlers.set(name, handler); },
        async fire(name, event = {}) { return handlers.get(name)?.(event); },
        focus() {}, select() {}, setAttribute() {}, removeAttribute() {},
        showModal() { this.open = true; },
        close(value) { this.open = false; if (value !== undefined) this.returnValue = value; return this.fire("close"); },
        click() {
          let prevented = false;
          handlers.get("click")?.({ preventDefault() { prevented = true; } });
          if (!prevented && id === "save") node("editor").close("save");
        },
        append(...values) { this.children.push(...values); },
        replaceChildren(...values) { this.children = values; },
        querySelectorAll() { return []; },
        querySelector(selector) { return this.queries?.[selector] || null; },
      };
      nodes.set(id, entry);
    }
    return nodes.get(id);
  }
  const calls = [];
  const documentHandlers = new Map();
  const context = vm.createContext({
    ...actions, ...settings, ...chat, ...review, ...history,
    console, setInterval() {}, setTimeout() {}, clearTimeout() {},
    Option: function (name, value) { return { text: name, value }; },
    document: {
      getElementById: node, activeElement: null,
      createElement() { return node("generated-" + nodes.size); },
      addEventListener(name, handler) { documentHandlers.set(name, handler); },
      querySelectorAll() { return []; },
    },
    __TAURI__: { core: { async invoke(name, payload) {
      if (name === "inspect") return new Promise(() => {});
      calls.push({ name, payload });
      return invoke(name, payload);
    } } },
  });
  const source = readFileSync(new URL("../app.js", import.meta.url), "utf8")
    .replace(/^import\s+[\s\S]*?from\s+"[^"]+";\r?\n/gm, "");
  vm.runInContext(source + `\n globalThis.testApi = {
    setState(value) { data = value; }, sendChat, askConfirm, openEditor, renderAboutMount, copy,
    click: CLICK_ACTIONS, setMenu(value) { menuContext = value; },
    selectHistory(id) { historySelection.id = id; }
  };`, context);
  context.testApi.setState(inspect());
  return { api: context.testApi, node, calls, documentHandlers };
}

test("Escape cannot reuse a previous confirmation result", async () => {
  const { api, node } = harness();
  let accepted = 0;
  api.askConfirm("Clear", "All records", "Clear", () => accepted++);
  await node("confirm-dialog").close("confirm");
  assert.equal(accepted, 1);
  api.askConfirm("Clear again", "All records", "Clear", () => accepted++);
  await node("confirm-dialog").close(); // Escape preserves returnValue in browsers.
  assert.equal(accepted, 1);
});

test("Enter on an empty replacement keeps the editor open", async () => {
  const { api, node, calls } = harness();
  api.openEditor({ id: 1, text: "replacement" });
  node("replacement").value = "  ";
  await node("replacement").fire("keydown", { key: "Enter", preventDefault() {} });
  assert.equal(node("editor").open, true);
  assert.equal(node("editor-error").hidden, false);
  assert.equal(calls.length, 0);
});

test("a rejected chat send preserves the draft", async () => {
  const { api, node } = harness(async () => { throw new Error("worker stopped"); });
  node("chat-input").value = "  Explain this 😀  ";
  await api.sendChat();
  assert.equal(node("chat-input").value, "  Explain this 😀  ");
});

test("Enter while Chat is busy neither dispatches nor erases the draft", async () => {
  const { api, node, calls } = harness();
  api.setState(inspect({ chat: { busy: true } }));
  node("chat-input").value = "next question";
  await api.sendChat();
  assert.equal(calls.length, 0);
  assert.equal(node("chat-input").value, "next question");
});

test("edit submission keeps the job identity from when the editor opened", async () => {
  const { api, node, calls } = harness();
  api.setState(inspect({ job: 7, revision: 4 }));
  api.openEditor({ id: 1, text: "old replacement" });
  api.setState(inspect({ job: 8, revision: 4 }));
  await node("editor").close("save");
  assert.equal(calls[0].payload.job, 7);
});

test("import uses the consent controls beside the clicked button", () => {
  const { api, node, calls } = harness();
  const mount = { querySelector(selector) {
    return { checked: selector !== '[data-role="import-carry"]' };
  } };
  api.click["import-run"]({ closest() { return mount; } });
  assert.equal(calls[0].payload.args.consent, true);
  assert.equal(calls[0].payload.args.replaceSettings, true);
  assert.equal(calls[0].payload.args.carryHistory, false);
});

test("an accepted chat send clears only the submitted draft and blocks duplicate sends", async () => {
  let resolve;
  const { api, node, calls } = harness(() => new Promise((done) => { resolve = done; }));
  node("chat-input").value = "first question";
  const pending = api.sendChat();
  await api.sendChat();
  assert.equal(calls.length, 1);
  node("chat-input").value = "next question";
  resolve();
  await pending;
  assert.equal(node("chat-input").value, "next question");
});

test("successful chat submission clears the submitted draft", async () => {
  const { api, node, calls } = harness();
  node("chat-input").value = "question";
  await api.sendChat();
  assert.equal(calls.length, 1);
  assert.equal(node("chat-input").value, "");
});

test("a rejected strength selection never claims it was saved", async () => {
  const { api, node } = harness(async () => { throw new Error("disk is read-only"); });
  await api.click["strength-select"]({ dataset: { id: "full" } });
  assert.equal(node("notice").textContent, "disk is read-only");
});

test("a rejected shortcut edit keeps its draft open", async () => {
  const { api, node } = harness(async () => { throw new Error("F9 already registered"); });
  api.click["shortcut-edit"]({ dataset: { id: "review" } });
  await api.click["shortcut-save"]();
  assert.equal(node("shortcut-editor").hidden, false);
  assert.equal(node("shortcut-key").value, "F9");
});

test("History Copy uses the open record even without an active review", async () => {
  const { api, calls, documentHandlers } = harness();
  api.setState(inspect({ job: 0, history: { detail: { id: "saved", original: "teh", corrected: "the" } } }));
  api.selectHistory("saved");
  const control = { dataset: { historyCopy: "corrected" } };
  await documentHandlers.get("click")({ target: { closest(selector) {
    return selector === "[data-history-copy]" ? control : null;
  } } });
  assert.equal(calls[0].name, "clipboard_copy");
  assert.equal(calls[0].payload.source, "history-corrected");
  assert.equal(calls[0].payload.historyId, "saved");
  assert.equal(calls[0].payload.selection, null);
});

test("a rejected History Copy reports an error outside the hidden Review view", async () => {
  const { api, node } = harness(async () => { throw new Error("Application state changed"); });
  await api.copy("history-corrected", undefined, { job: 0, revision: 0 }, "saved");
  assert.equal(node("notice").textContent, "Application state changed");
  assert.equal(node("notice").hidden, false);
});

test("Keep all dispatches with the current job and proof revision", () => {
  const { api, calls } = harness();
  api.setState(inspect({ job: 7, revision: 9 }));
  api.click["keep-all"]();
  assert.equal(calls[0].payload.name, "keep_all");
  assert.equal(calls[0].payload.job, 7);
  assert.equal(calls[0].payload.args.revision, 9);
});

test("changing import source resets consent, replacement and history choices", () => {
  const { api, node } = harness();
  const mount = node("mount");
  const controls = ["import-consent", "import-carry", "import-replace"];
  mount.queries = Object.fromEntries(controls.map((role) => ['[data-role="' + role + '"]', node(role)]));
  api.renderAboutMount(mount, inspect({ import: { sourcePath: "C:/profile-a" } }));
  for (const role of controls) node(role).checked = true;
  api.renderAboutMount(mount, inspect({ import: { sourcePath: "C:/profile-a" } }));
  assert.equal(node("import-consent").checked, true);
  api.renderAboutMount(mount, inspect({ import: { sourcePath: "C:/profile-b" } }));
  for (const role of controls) assert.equal(node(role).checked, false);
});

test("a rejected protected-term save preserves its draft", async () => {
  const { api, node } = harness(async () => { throw new Error("list full"); });
  node("term-input").value = "  My term  ";
  await api.click["protected-term-add"]();
  assert.equal(node("term-input").value, "  My term  ");
});

test("pending editor saves do not duplicate writes or close a newer editor", async () => {
  for (const kind of ["shortcut", "strength", "template"]) {
    let resolve;
    const { api, node, calls } = harness(() => new Promise((done) => { resolve = done; }));
    const open = () => {
      if (kind === "shortcut") api.click["shortcut-edit"]({ dataset: { id: "review" } });
      else {
        api.click[kind + "-new"]();
        node(kind + "-name").value = "custom name";
        node(kind + "-task").value = "full";
      }
    };
    open();
    const pending = api.click[kind + "-save"]();
    await api.click[kind + "-save"]();
    assert.equal(calls.length, 1, kind);
    api.click[kind + "-cancel"]();
    open();
    resolve();
    await pending;
    assert.equal(node(kind + "-editor").hidden, false, kind);
  }
});
