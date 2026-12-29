// Execute the shipped event handlers with a small DOM/bridge stand-in. These
// tests exercise dispatch and rejection paths, not browser layout or native input.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import * as actions from "../views/actions.mjs";
import * as format from "../views/format.mjs";
import * as settings from "../views/settings.mjs";
import * as chat from "../views/chat.mjs";
import * as review from "../views/review.mjs";
import * as history from "../views/history.mjs";
import * as navigation from "../views/navigation.mjs";
import * as welcome from "../views/welcome.mjs";
import * as shortcutRecorder from "../views/shortcut-recorder.mjs";
import { inspect } from "./fixtures.mjs";

function harness(invoke = async () => {}) {
  const nodes = new Map();
  function dataKey(attr) {
    return attr.slice(5).replace(/-([a-z])/g, (_, letter) => letter.toUpperCase());
  }
  function findDataChild(root, key, val) {
    for (const child of root.children || []) {
      if (child && child.dataset && String(child.dataset[key]) === val) return child;
      const nested = findDataChild(child, key, val);
      if (nested) return nested;
    }
    return null;
  }
  function node(id) {
    if (!nodes.has(id)) {
      const handlers = new Map();
      const classes = new Set();
      const entry = {
        id, value: "", textContent: "", hidden: true, open: false,
        returnValue: "", dataset: {}, children: [], disabled: false, parentNode: null,
        classList: {
          toggle(name, force) {
            const on = force === undefined ? !classes.has(name) : Boolean(force);
            if (on) classes.add(name); else classes.delete(name);
            return on;
          },
          contains(name) { return classes.has(name); },
        },
        get lastChild() { return this.children[this.children.length - 1] || null; },
        get lastElementChild() {
          for (let i = this.children.length - 1; i >= 0; i -= 1) {
            if (this.children[i] && this.children[i].nodeType !== 3) return this.children[i];
          }
          return null;
        },
        addEventListener(name, handler) { handlers.set(name, handler); },
        async fire(name, event = {}) { return handlers.get(name)?.(event); },
        attributes: {},
        focus(options) { this.focusOptions = options; context.document.activeElement = this; },
        blur() { if (context.document.activeElement === this) context.document.activeElement = null; },
        select() {},
        setAttribute(name, value) { this.attributes[name] = String(value); },
        getAttribute(name) { return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : null; },
        hasAttribute(name) { return Object.prototype.hasOwnProperty.call(this.attributes, name); },
        removeAttribute(name) { delete this.attributes[name]; },
        showModal() { this.open = true; },
        close(value) { this.open = false; if (value !== undefined) this.returnValue = value; return this.fire("close"); },
        append(...values) {
          for (const child of values) {
            if (child && typeof child === "object") child.parentNode = this;
            this.children.push(child);
          }
        },
        insertBefore(newNode, refNode) {
          if (newNode && typeof newNode === "object") newNode.parentNode = this;
          const idx = this.children.indexOf(refNode);
          if (idx === -1) this.children.push(newNode);
          else this.children.splice(idx, 0, newNode);
        },
        remove() {
          if (!this.parentNode) return;
          this.parentNode.children = this.parentNode.children.filter((child) => child !== this);
          this.parentNode = null;
        },
        contains(target) {
          return target === this || this.children.some((child) => child === target
            || (child && typeof child.contains === "function" && child.contains(target)));
        },
        replaceChildren(...values) {
          for (const child of this.children) if (child && typeof child === "object") child.parentNode = null;
          for (const child of values) if (child && typeof child === "object") child.parentNode = this;
          this.children = values;
        },
        querySelectorAll() { return []; },
        querySelector(selector) {
          if (this.queries && this.queries[selector]) return this.queries[selector];
          const match = /^\[(data-[a-z-]+)="([^"]+)"\]$/.exec(selector);
          return match ? findDataChild(this, dataKey(match[1]), match[2]) : null;
        },
      };
      entry.click = function () {
        let prevented = false;
        const result = handlers.get("click")?.({ preventDefault() { prevented = true; } });
        if (!prevented && id === "save") node("editor").close("save");
        return result;
      };
      nodes.set(id, entry);
    }
    return nodes.get(id);
  }
  const calls = [];
  const recordingCalls = [];
  const nativeHandlers = new Map();
  const windowHandlers = new Map();
  const documentHandlers = new Map();
  let windowFocusCount = 0;
  const context = vm.createContext({
    ...actions, ...format, ...settings, ...chat, ...review, ...history, ...navigation, ...welcome, ...shortcutRecorder,
    console, URL, setInterval() {}, setTimeout() {}, clearTimeout() {},
    HTMLTextAreaElement: class {},
    HTMLInputElement: class {},
    NodeFilter: { SHOW_TEXT: 4 },
    window: {
      innerWidth: 760,
      innerHeight: 560,
      focus() { windowFocusCount += 1; },
      getSelection() { return { isCollapsed: true }; },
    },
    addEventListener(name, handler) { windowHandlers.set(name, handler); },
    Option: function (name, value, defaultSelected, selected) {
      return { text: name, value, selected: selected === true || defaultSelected === true };
    },
    document: {
      body: { dataset: {} },
      getElementById: node, activeElement: null,
      createElement() { return node("generated-" + nodes.size); },
      createDocumentFragment() { return node("fragment-" + nodes.size); },
      createTextNode(text) { return { nodeType: 3, textContent: text }; },
      addEventListener(name, handler) { documentHandlers.set(name, handler); },
      querySelectorAll(selector) {
        // Only a bare data-* attribute selector is resolved; class/tag queries stay empty, as
        // they were for the surfaces that do not need them here.
        const attribute = /^\[(data-[a-zA-Z-]+)\]$/.exec(selector);
        if (!attribute) return [];
        const key = attribute[1].slice(5).replace(/-([a-z])/g, (_, letter) => letter.toUpperCase());
        return [...nodes.values()].filter((entry) => entry.dataset && key in entry.dataset);
      },
      querySelector(selector) {
        const action = /^\[data-action="([^"]+)"\]$/.exec(selector);
        return action ? node("action:" + action[1]) : null;
      },
      createTreeWalker(root) {
        const textNodes = [];
        (function walk(entry) {
          if (!entry) return;
          if (entry.nodeType === 3) { textNodes.push(entry); return; }
          for (const child of entry.children || []) walk(child);
        })(root);
        let index = -1;
        return {
          currentNode: null,
          nextNode() {
            index += 1;
            this.currentNode = textNodes[index] || null;
            return this.currentNode !== null;
          },
        };
      },
    },
    __TAURI__: { event: { async listen(name, handler) { nativeHandlers.set(name, handler); } }, core: { async invoke(name, payload) {
      if (name === "inspect") return new Promise(() => {});
      if (name === "shortcut_recording") {
        recordingCalls.push(payload);
        return invoke(name, payload);
      }
      calls.push({ name, payload });
      return invoke(name, payload);
    } } },
  });
  const source = readFileSync(new URL("../app.js", import.meta.url), "utf8")
    .replace(/^import\s+[\s\S]*?from\s+"[^"]+";\r?\n/gm, "");
  vm.runInContext(source + `\n globalThis.testApi = {
    setState(value) { data = value; }, getState() { return data; }, applyStreamEvent,
    sendChat, askConfirm, openEditor, openMenu, pollDelay, buildAboutMount, renderAboutMount, renderReview, render,
    renderChat, renderSettings, renderWelcome, renderHistory, descriptionRow, copy,
    renderBanners, bootFailure, retryBoot, renderRequests,
    showView, windowCommand, focusReviewNeutral, enterOwnedByControl,
    click: CLICK_ACTIONS, setMenu(value) { menuContext = value; },
    selectHistory(id) { historySelection.id = id; }
  };`, context);
  context.testApi.setState(inspect());
  return {
    api: context.testApi, node, calls, documentHandlers, recordingCalls, nativeHandlers, windowHandlers,
    document: context.document, window: context.window, getWindowFocusCount() { return windowFocusCount; },
  };
}

test("the app-bar lamp follows backend availability on every review render", () => {
  const { api, node } = harness();
  for (const [phase, level] of [["Ready", "ok"], ["Error", "bad"], ["Unloaded", "warn"], ["Loading", "info"]]) {
    api.renderReview(inspect({ modelState: phase, availability: phase, busy: phase === "Loading" }));
    assert.equal(node("model-lamp").className, "lamp lamp-" + level);
  }
});

test("the title-bar close button sends the host window command", async () => {
  const { node, calls } = harness();
  await node("app-close").fire("click");
  await new Promise(setImmediate);
  assert.equal(calls[0].name, "window_command");
  assert.equal(calls[0].payload.command, "close");
});

test("a failed close request reports the host error", async () => {
  const { node } = harness(async () => { throw new Error("window hide failed"); });
  await node("app-close").fire("click");
  await new Promise(setImmediate);
  assert.match(node("notice").textContent, /window hide failed/);
});

test("both About surfaces expose donation, release checking and persisted log redaction", async () => {
  const { api, node, calls } = harness();
  for (const id of ["about-mount", "settings-about-mount"]) {
    const mount = node(id);
    api.buildAboutMount(mount);
    const all = (parent) => [parent, ...(parent.children || []).flatMap(all)];
    const controls = all(mount);
    const redact = controls.find((entry) => entry.dataset?.setting === "diagnostics.redact_text");
    assert.ok(redact, id + " needs the persisted redaction control");
    assert.ok(controls.some((entry) => entry.dataset?.action === "project-support"));
    assert.ok(controls.some((entry) => entry.dataset?.action === "project-releases"));
    mount.queries = { '[data-role="diagnostics-redact"]': redact };
    api.renderAboutMount(mount, inspect());
    assert.equal(redact.checked, true, "missing settings default to redaction");
    api.renderAboutMount(mount, inspect({ settings: { diagnostics: { redact_text: false } } }));
    assert.equal(redact.checked, false, "the saved opt-in is displayed");
  }
  assert.equal(calls.length, 0, "building About must not open sites or contact a service");
  await api.click["project-support"]();
  await api.click["project-releases"]();
  assert.deepEqual(calls.map(({ name, payload }) => [name, payload.target]), [
    ["open_project_link", "support"], ["open_project_link", "releases"],
  ]);
});

test("Chat mode can be configured before loading but is locked during a reply or worker failure", () => {
  for (const [extra, disabled] of [
    [{ chat: { available: false, busy: false }, availability: "Unloaded" }, false],
    [{ chat: { available: true, busy: true } }, true],
    [{ workerAlive: false, chat: { busy: false } }, true],
  ]) {
    const { api, node } = harness();
    api.renderSettings(inspect(extra));
    assert.equal(node("chat-settings-mode").disabled, disabled);
  }
});

test("a stale change target with absent segments cannot crash the context menu", () => {
  const { api } = harness();
  api.setState(inspect({ segments: null, eligible: true }));
  assert.doesNotThrow(() => api.openMenu({ dataset: { id: "1" } }, 0, 0));
});

test("left-clicking a changed word opens the replacement editor and right-clicking opens the dropdown menu", () => {
  const { api, node, documentHandlers } = harness();
  api.setState(inspect({
    job: 4,
    revision: 2,
    corrected: "the text",
    eligible: true,
    segments: [{ id: 1, original: "teh", text: "the" }],
  }));
  node("actions").style = {};
  const changeTarget = {
    dataset: { id: "1" },
    closest: (selector) => (selector === ".change" ? changeTarget : null),
  };
  documentHandlers.get("click")({ detail: 1, target: changeTarget });
  assert.equal(node("editor").open, true);
  assert.equal(node("replacement").value, "the");
  assert.equal(node("actions").hidden, true);
  node("editor").open = false;

  let prevented = false;
  node("review").fire("contextmenu", {
    target: changeTarget,
    clientX: 30,
    clientY: 40,
    preventDefault() { prevented = true; },
  });
  assert.equal(prevented, true);
  assert.equal(node("actions").hidden, false);
});

test("a refused delivery keeps word editing available without enabling replacement", () => {
  const { api, node } = harness();
  const state = inspect({ job: 4, revision: 2, corrected: "the text", eligible: false,
    delivery: {outcome: "refused(target_mismatch)"}, segments: [{id: 1, original: "teh", text: "the"}] });
  api.setState(state);
  node("actions").style = {};
  assert.equal(review.reviewModel(state).actions.replace.available, false);
  api.openMenu({dataset: {id: "1"}}, 30, 40, false);
  assert.equal(node("actions").hidden, false);
  api.click["edit-replacement"]();
  assert.equal(node("editor").open, true);
  assert.equal(node("replacement").value, "the");
});

test("protecting a term from the Review context menu reruns automatically instead of stranding Review", async () => {
  const { api, node, calls } = harness();
  api.setState(inspect({
    job: 4,
    revision: 2,
    corrected: "stretch",
    eligible: true,
    availability: "Ready",
    segments: [{ id: 1, original: "Stet", text: "stretch" }],
  }));
  node("actions").style = {};
  api.openMenu({ dataset: { id: "1" } }, 30, 40, false);
  await api.click["protect-term"]();
  assert.equal(calls.length, 2);
  assert.equal(calls[0].name, "action");
  assert.equal(calls[0].payload.name, "protected_term_add");
  assert.deepEqual({ ...calls[0].payload.args }, { term: "Stet" });
  assert.equal(calls[1].name, "action");
  assert.equal(calls[1].payload.name, "rerun");
  assert.deepEqual({ ...calls[1].payload.args }, { revision: 2 });
  assert.match(node("notice").textContent, /Protected "Stet".*Rerunning/i);
});

test("the document editor sends a whole correction tied to the current revision", async () => {
  const { api, node, calls } = harness();
  api.setState(inspect({job: 4, revision: 9, corrected: "the text", eligible: true}));
  api.click["edit-correction"]();
  node("replacement").value = "the revised text";
  await node("save").click();
  assert.equal(calls[0].name, "save_edit");
  assert.deepEqual({...calls[0].payload.args}, {id: null, whole: true, text: "the revised text", revision: 9});
  assert.equal(node("editor").open, false);
});

test("a refused Save keeps the draft editable through worker settlement", async () => {
  let rejectSave;
  const { api, node, calls } = harness(() => new Promise((_, reject) => { rejectSave = reject; }));
  api.setState(inspect({job: 4, revision: 9, corrected: "The prior correction", eligible: true}));
  api.click["edit-correction"]();
  node("replacement").value = "Keep this draft";
  const saving = node("save").click();
  assert.equal(node("editor").open, true);
  assert.equal(node("save").disabled, true);
  let cancelPrevented = false;
  await node("editor").fire("cancel", { preventDefault() { cancelPrevented = true; } });
  assert.equal(cancelPrevented, true);
  assert.equal(calls.length, 1);
  rejectSave(new Error("The edit changed protected text."));
  await saving;
  assert.equal(node("editor").open, true);
  assert.equal(node("replacement").value, "Keep this draft");
  assert.equal(node("save").disabled, false);
  assert.equal(node("editor-error").textContent, "The edit changed protected text.");
});

test("built-in edits and reset keep the actual default separate from the draft", async () => {
  const { api, node, calls } = harness();
  api.setState(inspect({surfaces: {strengths: [{id: "full", name: "Mine", builtin: true,
    taskId: "full", instructions: "My override.", defaultInstructions: "Shipped body.", defaultName: "Full Correction"}]}}));
  api.click["strength-edit"]({dataset: {id: "full"}});
  assert.equal(node("strength-instructions").disabled, false);
  assert.equal(node("strength-default").hidden, false);
  node("strength-instructions").value = "Unsaved edit.";
  api.click["strength-cancel"]();
  assert.equal(calls.length, 0);
  api.click["strength-edit"]({dataset: {id: "full"}});
  api.click["strength-default"]();
  assert.equal(node("strength-instructions").value, "Shipped body.");
  assert.equal(calls.length, 0);
  await api.click["strength-save"]();
  assert.equal(calls[0].payload.args.instructions, "Shipped body.");
  assert.equal(calls[0].payload.args.name, "Full Correction");
});

test("request inspection renders complete literal messages and clears the prior content", () => {
  const { api, node } = harness();
  const text = "é 👩🏽‍💻 مرحبا <script>literal</script>\n".repeat(300);
  api.renderRequests("requests-writing", [{endpoint: "/v1/chat/completions", body: {messages: [{role: "user", content: text}], temperature: 0}}]);
  const details = node("requests-writing").children[0];
  assert.equal(details.children[2].textContent, text);
  api.renderRequests("requests-writing", null);
  assert.equal(node("requests-writing").children.length, 1);
  assert.match(node("requests-writing").children[0].textContent, /No request/);
});

test("menu arrows enter at the first or last button when focus is outside the menu", async () => {
  const { node } = harness();
  const buttons = [node("keep"), node("edit"), node("copy-change")];
  let focused = null;
  for (const button of buttons) button.focus = () => { focused = button.id; };
  node("actions").querySelectorAll = () => buttons;
  await node("actions").fire("keydown", { key: "ArrowUp", preventDefault() {} });
  assert.equal(focused, "copy-change");
  await node("actions").fire("keydown", { key: "ArrowDown", preventDefault() {} });
  assert.equal(focused, "keep");
  node("actions").querySelectorAll = () => [];
  await assert.doesNotReject(node("actions").fire("keydown", { key: "ArrowUp", preventDefault() {} }));
});

test("a template chip before capture saves the next-capture template", async () => {
  const { api, calls } = harness();
  api.setState(inspect({ job: 0, busy: false, original: "", corrected: null }));
  api.click["apply-template"]({ dataset: { id: "professional" } });
  await Promise.resolve();
  assert.equal(calls.length, 1);
  assert.equal(calls[0].payload.name, "template_select");
  assert.equal(calls[0].payload.args.id, "professional");
});

test("a late stream from the previous generation cannot overwrite a rerun of the same capture", () => {
  const { api } = harness();
  api.setState(inspect({job: 2, revision: 8, busy: true, corrected: null, stream: "new generation"}));
  api.applyStreamEvent({job: 2, revision: 4, stream: "old generation"});
  assert.equal(api.getState().stream, "new generation");
});

test("a refused strength change restores the actual captured strength", async () => {
  const { api, node, calls, documentHandlers } = harness();
  const state = inspect({job: 2, busy: true, corrected: null, capturedStrength: "full", capturedTemplate: null});
  api.setState(state);
  api.renderReview(state);
  const select = node("strength-select");
  assert.equal(select.disabled, true);
  select.value = "rewrite";
  select.matches = (selector) => selector === "#strength-select";
  await documentHandlers.get("change")({ target: select });
  api.renderReview(state);
  assert.equal(select.value, "full");
  assert.equal(calls.length, 0);
});

test("an idle Models page states availability once and hides the empty operation line", () => {
  const { api, node } = harness();
  const ready = inspect({ availability: "Ready", availabilityReason: null, modelState: "Ready", busy: false,
    operationPhase: null, modelStatus: "Model ready." });
  api.setState(ready);
  api.renderSettings(ready);
  assert.equal(node("model-availability-text").textContent, "Model ready");
  assert.equal(node("model-operation-status").hidden, true);
});

test("a load failure reaches the eye once on Models and once as a fact in the app bar", () => {
  const { api, node } = harness();
  const reason = "The selected server does not support this model's architecture (exit code 1).";
  const failure = "Model load failed: " + reason;
  const state = inspect({
    availability: "Error", modelState: "Error", availabilityReason: reason,
    modelStatus: failure, lastFailure: { operation: "model_load", reason: failure },
    settings: { models: { correction: { path: "E:/models/LFM3-1.7B-Q8_0.gguf", unavailable: false } } },
  });
  api.setState(state);
  api.renderSettings(state);
  api.renderReview(state);
  assert.equal(node("model-availability-text").textContent, "Model error");
  assert.equal(node("model-availability-reason").textContent, "", "the badge must not repeat the sentence");
  assert.equal(node("model-operation-status").hidden, true);
  assert.equal(node("model-operation-status").textContent, "");
  assert.equal(node("model-operation-failure").hidden, false);
  assert.equal(node("model-operation-failure").textContent, failure);
  assert.equal(node("model-state-text").textContent, "Model error", "the bar states the fact, not a truncated sentence");
  assert.equal(node("model-state").title, reason, "the whole reason stays reachable on hover");
  assert.equal(node("model-path-state").textContent, "Selected LFM3-1.7B-Q8_0 · the file exists");
});

test("Models shows the current load operation with measured time and offers cancellation", () => {
  const { api, node } = harness();
  const state = inspect({ availability: "Loading", availabilityReason: null, modelState: "Loading", busy: true,
    operationPhase: "Loading model", operationStartedAt: Date.now() - 13000,
    modelStatus: "Loading the selected local model… Cancel is available." });
  api.setState(state);
  api.renderSettings(state);
  assert.match(node("model-operation-status").textContent, /Loading model/);
  assert.match(node("model-operation-status").textContent, /\d+ s/);
  assert.match(node("model-operation-status").textContent, /up to 2 min/);
  assert.equal(node("model-operation-cancel").hidden, false);
  assert.equal(node("model-operation-cancel").disabled, false);
});

test("a fresh load can be cancelled on both model surfaces, and a stopped worker shows recovery", () => {
  const { api, node } = harness();
  const loading = inspect({availability: "Loading", modelState: "Loading", busy: true, cancelled: false,
    operationPhase: "Loading model", operationStartedAt: Date.now(),
    modelStatus: "Loading; Cancel is available"});
  api.setState(loading);
  api.renderSettings(loading);
  api.renderWelcome(loading);
  for (const id of ["model-operation-cancel", "welcome-model-cancel"]) {
    assert.equal(node(id).hidden, false, id);
    assert.equal(node(id).disabled, false, id);
  }
  const stopped = {...loading, availability: "Error", modelState: "Error", workerStopped: true, busy: false,
    operationPhase: null, modelStatus: "The operation worker stopped. The next action starts a fresh worker."};
  api.setState(stopped);
  api.renderSettings(stopped);
  api.renderWelcome(stopped);
  api.renderBanners(stopped);
  assert.equal(node("worker-stopped").hidden, false);
  assert.match(node("worker-stopped-text").textContent, /captured text stays on screen/);
  assert.match(node("worker-stopped-text").textContent, /next action starts a fresh worker/);
  assert.match(node("worker-stopped-text").textContent, /Export diagnostics/);
  api.renderBanners(loading);
  assert.equal(node("worker-stopped").hidden, true);
  for (const id of ["model-operation-status", "welcome-model-status"]) {
    assert.match(node(id).textContent, /next action starts a fresh worker/, id);
  }
  for (const id of ["model-operation-cancel", "welcome-model-cancel"]) assert.equal(node(id).hidden, true, id);
});

test("an idle Review never explains a replacement that cannot exist yet", () => {
  const { api, node } = harness();
  const state = inspect({ job: 0, busy: false, corrected: null, availability: "Ready", modelState: "Ready", availabilityReason: null });
  api.setState(state);
  api.renderReview(state);
  assert.equal(node("action-reason").hidden, true, "an empty review must not print a Replace-unavailable line");
  assert.equal(node("action-reason").textContent, "");
});

test("a refused correction keeps its output labelled and cannot be copied or replaced", () => {
  const { api, node } = harness();
  const state = inspect({ job: 3, busy: false, corrected: null,
    availability: "Ready", modelState: "Ready", availabilityReason: null,
    rejected: { job: 3, code: "target_mismatch", reason: "The selection changed before the correction finished.", text: "teh package" } });
  api.setState(state);
  api.renderReview(state);
  const pane = node("review");
  assert.equal(pane.classList.contains("is-evidence"), true, "refused output is laid out as a document");
  assert.equal(pane.classList.contains("is-placeholder"), false, "refused output is not a centred message");
  const fragment = pane.children[0];
  assert.equal(fragment.children[0].className, "pane-head");
  assert.equal(fragment.children[0].children[0].className, "pane-label");
  assert.equal(fragment.children[0].children[1].id, "copy-provisional");
  assert.equal(fragment.children[1].className, "rejected-preview");
  assert.equal(fragment.children[1].textContent, "teh package");
  assert.equal(node("copy-all").disabled, true, "refused output is not the correction to copy");
  assert.equal(node("replace").disabled, true, "refused output must not be applied");
  assert.equal(node("review-refusal").hidden, false);
  assert.equal(node("review-refusal-title").textContent, "Nothing was applied");
  assert.match(node("review-refusal-reason").textContent, /selection changed/);
  assert.equal(node("status").textContent, "Correction refused", "the banner carries the reason; the footer states only the outcome");
  assert.equal(node("review-refusal-lines").hidden, true, "line recovery is only offered for a multiline layout refusal");
  assert.equal(node("action-reason").hidden, true, "the banner already explains why nothing can be applied");
});

test("a settled delivery does not repeat Replace-unavailable", () => {
  const { api, node } = harness();
  const state = inspect({ job: 3, busy: false, eligible: false, corrected: "Hello there.",
    delivery: { outcome: "uncertain(verify_unavailable)", clipboard: "deferred_unobserved", events: 4 },
    availability: "Ready", modelState: "Ready", availabilityReason: null });
  api.setState(state);
  api.renderReview(state);
  assert.equal(node("action-reason").hidden, true, "the delivery line already explains the state");
  const ineligible = inspect({ ...state, delivery: null });
  api.setState(ineligible);
  api.renderReview(ineligible);
  assert.equal(node("action-reason").hidden, false, "an ineligible proof without a delivery still explains itself");
});

test("a refused capture with no correction states its reason on Review", () => {
  const { api, node } = harness();
  // The press selects Review before it knows whether the selection can be captured, so a
  // refusal must explain itself where the owner is looking.
  const state = inspect({ job: 0, busy: false, corrected: null, availability: "Ready", modelState: "Ready",
    lastFailure: { operation: "capture", reason: "No text is selected. Select the passage you want corrected." } });
  api.setState(state);
  api.renderReview(state);
  assert.equal(node("review-refusal").hidden, false);
  assert.equal(node("review-refusal-title").textContent, "Nothing was applied");
  assert.match(node("review-refusal-reason").textContent, /No text is selected/);
  assert.match(node("status").textContent, /No text is selected/, "a capture refusal keeps its reason in the status strip too");
  // Another host failure (a model load) never paints the empty review as refused.
  api.renderReview(inspect({ job: 0, busy: false, corrected: null, availability: "Error", modelState: "Error",
    lastFailure: { operation: "model_load", reason: "The server exited." } }));
  assert.equal(node("review-refusal").hidden, true);
});

test("a failed read states the failure once and leaves a retry", () => {
  const { api, node } = harness();
  api.bootFailure("the host did not answer");
  assert.equal(node("boot-error").hidden, false);
  assert.match(node("boot-error-text").textContent, /could not read its own state/);
  assert.equal(node("boot-state").hidden, true);
  api.click["boot-retry"]();
  assert.equal(node("boot-error").hidden, true);
  assert.equal(node("boot-state").hidden, false);
  assert.match(node("boot-state").textContent, /Reconnecting/);
});

test("Load refuses unsaved file edits instead of running a different model identity", () => {
  const { api, node, calls } = harness();
  const state = inspect({server: "saved-server.exe", model: "saved-model.gguf", busy: false});
  api.setState(state);
  node("model-server").value = "saved-server.exe";
  node("model-path").value = "unsaved-model.gguf";
  api.click.load();
  assert.equal(calls.length, 0);
  assert.match(node("notice").textContent, /save.*paths/i);
});

test("streamed text stays plain until the correction completes and offers no fake changes", () => {
  const { api, node } = harness();
  const state = inspect({job: 2, busy: true, corrected: null, stream: "the package ",
    streamSegments: [
      {changed: true, original: "teh", text: "the"}, {text: " package "},
      {pending: true, text: "arrived."},
    ],
  });
  api.setState(state);
  node("diff-key").hidden = false;
  api.renderReview(state);
  const fragment = node("review").children[0];
  // Plain text, with no change id, no del/ins and nothing to act on.
  assert.equal(fragment.children[0].nodeType, 3);
  assert.equal(fragment.children[0].textContent, "the package ");
  assert.equal(fragment.children[0].dataset, undefined);
  assert.equal(fragment.children[1].className, "pending-source");
  assert.equal(fragment.children[1].textContent, "arrived.");
  assert.equal(node("diff-key").hidden, true);
  for (const id of ["replace", "copy-all", "keep-all"]) assert.equal(node(id).disabled, true, id);
});

test("provisional output reads as a document, not a centred message", () => {
  const { api, node } = harness();
  const review = node("review");
  const cases = {
    streaming: inspect({ job: 2, busy: true, corrected: null, stream: "the package " }),
    empty: inspect({ job: 0 }),
    incomplete: inspect({ job: 4, busy: false, corrected: null }),
    cancelled: inspect({ job: 4, busy: false, cancelled: true, corrected: null, original: "text" }),
    rejected: inspect({ job: 4, busy: false, corrected: null,
      rejected: { job: 4, code: "target_mismatch", reason: "The selection changed.", text: "teh" } }),
  };
  for (const [kind, state] of Object.entries(cases)) {
    api.setState(state);
    api.renderReview(state);
    const message = kind === "empty" || kind === "incomplete";
    assert.equal(review.classList.contains("is-placeholder"), message,
      kind + " must " + (message ? "" : "not ") + "be centred as a message");
    const evidence = kind === "rejected" || kind === "cancelled";
    assert.equal(review.classList.contains("is-evidence"), evidence,
      kind + " must " + (evidence ? "" : "not ") + "be laid out as a document");
  }
});

test("a stream event repaints only the current job and never revives a stale frame", () => {
  const { api, node } = harness();
  const busy = inspect({ job: 2, revision: 3, busy: true, corrected: null, stream: "the ",
    streamSegments: [{ text: "the " }, { pending: true, text: "package arrived." }] });
  api.setState(busy);
  api.renderReview(busy);
  const review = node("review");
  assert.equal(review.children[0].children[1].className, "pending-source");

  api.applyStreamEvent({ job: 1, revision: 99, stream: "stale output" });
  assert.equal(api.getState().stream, "the ");
  assert.equal(review.children[0].children[0].textContent, "the ");

  api.applyStreamEvent({ job: 2, revision: 4, stream: "the package " });
  assert.equal(api.getState().stream, "the package ");
  assert.equal(review.children[0].children[0].textContent, "the package ");
  // The host segments describe the older text, so the old tail is not shown as current.
  assert.equal(review.children[0].children.length, 1);

  api.applyStreamEvent({ job: 2, revision: 2, stream: "the" });
  assert.equal(api.getState().stream, "the package ");
});

test("a manually edited change renders blue and says so in its accessible name", () => {
  const { api, node } = harness();
  const state = inspect({ job: 5, revision: 2, corrected: "Hello there.", eligible: true, segments: [
    { text: "Hello " },
    { id: 1, text: "there", original: "their", restored: false, edited: true },
    { text: "." },
  ] });
  api.setState(state);
  api.renderReview(state);
  const change = node("review").children[0].children[1];
  assert.equal(change.className, "change is-edited");
  assert.match(change.attributes["aria-label"], /their changed to there, manually edited/);
  assert.equal(change.children[0].textContent, "their");
  assert.equal(change.children[1].textContent, "there");
  assert.equal(node("diff-key").hidden, false);
});

test("the Review controls name the proof on screen, not the saved defaults", () => {
  const { api, node } = harness();
  const state = inspect({ job: 5, revision: 2, corrected: "Hello there.", eligible: true,
    capturedStrength: "spelling", capturedTemplate: null });
  state.surfaces.strengths = state.surfaces.strengths.map(function (row) {
    return Object.assign({}, row, { selected: row.id === "full" });
  });
  api.setState(state);
  api.renderReview(state);
  const options = node("strength-select").children;
  assert.equal(options.find(function (row) { return row.value === "spelling"; }).selected, true);
  assert.equal(options.find(function (row) { return row.value === "full"; }).selected, false);
  assert.equal(node("template-chips").children.some(function (chip) { return /selected/.test(chip.className); }), false);
});

test("changing the Review strength applies it to the proof on screen", () => {
  const { api, calls, documentHandlers } = harness();
  api.setState(inspect({ job: 3, revision: 4, corrected: "Hello there.", eligible: true, capturedStrength: "full" }));
  documentHandlers.get("change")({ target: {
    id: "strength-select", value: "spelling",
    matches(selector) { return selector === "#strength-select"; },
  } });
  assert.equal(calls[0].payload.name, "rerun");
  assert.equal(calls[0].payload.args.strengthId, "spelling");
});

test("without a proof the Review strength select saves the next-capture default", () => {
  const { api, calls, documentHandlers } = harness();
  api.setState(inspect({ job: 0 }));
  documentHandlers.get("change")({ target: {
    id: "strength-select", value: "tighten",
    matches(selector) { return selector === "#strength-select"; },
  } });
  assert.equal(calls[0].payload.name, "strength_select");
  assert.equal(calls[0].payload.args.id, "tighten");
  assert.ok(!calls.some(function (call) { return call.payload.name === "rerun"; }));
});

test("a captured original can be rerun after a failed correction", () => {
  const { api, calls } = harness();
  api.setState(inspect({ job: 8, revision: 3, busy: false, corrected: null }));
  api.click["apply-strength"]({ dataset: { id: "spelling" } });
  assert.equal(calls[0].payload.name, "rerun");
  assert.equal(calls[0].payload.args.strengthId, "spelling");
});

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

test("Enter on the review sends the Replace control's own request", async () => {
  const { api, node, calls, documentHandlers } = harness();
  api.render(readyReview());
  let prevented = false;
  documentHandlers.get("keydown")({ key: "Enter", target: node("review"), preventDefault() { prevented = true; } });
  await new Promise(setImmediate);
  assert.equal(prevented, true, "the review owns the key and must not also open a control");
  assert.equal(calls.length, 1);
  assert.equal(calls[0].payload.name, "replace");
  assert.deepEqual(calls[0].payload.args, { revision: 7 });
  api.click["replace"]();
  await new Promise(setImmediate);
  assert.deepEqual(calls[1].payload.args, calls[0].payload.args, "the pointer sends the identical request");
  assert.equal(calls[1].payload.name, calls[0].payload.name);
});

test("Enter keeps its owner inside a field, a changed word or an open editor", async () => {
  const { api, node, calls, documentHandlers } = harness();
  api.render(readyReview());
  const keydown = documentHandlers.get("keydown");
  const field = { closest: (selector) => (/input|textarea/.test(selector) ? node("replacement") : null) };
  const changedWord = { closest: (selector) => (/\.change/.test(selector) ? node("change-1") : null) };
  keydown({ key: "Enter", target: field, preventDefault() {} });
  keydown({ key: "Enter", target: changedWord, preventDefault() {} });
  keydown({ key: "Enter", target: node("review"), shiftKey: true, preventDefault() {} });
  node("editor").open = true;
  keydown({ key: "Enter", target: node("review"), preventDefault() {} });
  node("editor").open = false;
  assert.equal(calls.length, 0, "no owned key may replace the selection");
});

test("Enter while the correction is arriving replaces once when it lands", async () => {
  const { api, node, calls, documentHandlers } = harness();
  const arriving = readyReview({ busy: true, corrected: null, eligible: false, revision: 8,
    operationName: "capture", operationPhase: "Correcting", stream: "the fi" });
  api.render(arriving);
  documentHandlers.get("keydown")({ key: "Enter", target: node("review"), preventDefault() {} });
  assert.equal(calls.length, 0, "nothing may be applied before the correction exists");
  assert.match(node("status").textContent, /Enter will replace/);
  api.render(arriving);
  assert.equal(calls.length, 0, "the press waits instead of being dropped");
  api.render(readyReview({ revision: 9 }));
  await new Promise(setImmediate);
  assert.equal(calls.length, 1, "the one press replaces as soon as the correction lands");
  assert.deepEqual(calls[0].payload.args, { revision: 9 });
  api.render(readyReview({ revision: 9 }));
  assert.equal(calls.length, 1, "one press can never replace twice");
});

test("Enter on a correction that cannot be replaced states the reason", async () => {
  const { api, node, calls, documentHandlers } = harness();
  api.render(readyReview({ corrected: null, eligible: false, revision: 3 }));
  documentHandlers.get("keydown")({ key: "Enter", target: node("review"), preventDefault() {} });
  assert.equal(calls.length, 0);
  assert.match(node("status").textContent, /No complete correction/);
});

function readyReview(overrides = {}) {
  return inspect({
    view: "review",
    settings: { general: { show_welcome: false } },
    job: 4, revision: 7, corrected: "the fixed text", eligible: true, segments: [],
    ...overrides,
  });
}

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
  await node("save").click();
  assert.equal(calls[0].payload.job, 7);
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

test("review template and correction controls rerun the current proof without changing defaults", () => {
  const { api, calls } = harness();
  api.setState(inspect({ job: 3, revision: 4, corrected: "Hello there.", eligible: true }));
  api.click["apply-template"]({ dataset: { id: "memo" } });
  api.click["apply-strength"]({ dataset: { id: "spelling" } });
  assert.equal(calls.length, 2);
  assert.equal(calls[0].payload.name, "rerun");
  assert.equal(calls[0].payload.args.templateId, "memo");
  assert.equal(calls[1].payload.name, "rerun");
  assert.equal(calls[1].payload.args.strengthId, "spelling");
  assert.ok(!calls.some((call) => call.payload.name === "template_select" || call.payload.name === "strength_select"));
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

test("shortcut key presses and registered native hotkeys record drafts until Save", async () => {
  const { api, node, calls, recordingCalls, nativeHandlers } = harness();
  api.click["shortcut-edit"]({ dataset: { id: "review" } });
  await new Promise(setImmediate);
  const session = recordingCalls.find((call) => call.active).session;
  await node("shortcut-key").fire("keydown", { key: "K", code: "KeyK", ctrlKey: true, shiftKey: true,
    preventDefault() {}, stopPropagation() {} });
  assert.equal(node("shortcut-key").value, "Ctrl+Shift+K");
  assert.equal(calls.length, 0);
  nativeHandlers.get("stet://shortcut-recorded")({ payload: { session, binding: "F10" } });
  assert.equal(node("shortcut-key").value, "F10");
  assert.equal(calls.length, 0, "recording F10 never dispatches correction or cancellation");
  await api.click["shortcut-save"]();
  assert.equal(calls[0].payload.name, "shortcut_set");
  assert.equal(calls[0].payload.args.binding, "F10");
  assert.equal(recordingCalls.at(-1).active, false);
});

test("shortcut blur and cancel ignore late native presses and preserve the saved binding", async () => {
  const { api, node, calls, recordingCalls, nativeHandlers, windowHandlers } = harness();
  api.click["shortcut-edit"]({ dataset: { id: "review" } });
  await new Promise(setImmediate);
  const first = recordingCalls.find((call) => call.active).session;
  await node("shortcut-key").fire("blur");
  nativeHandlers.get("stet://shortcut-recorded")({ payload: { session: first, binding: "F11" } });
  assert.equal(node("shortcut-key").value, "F9");
  await node("shortcut-key").fire("focus");
  const second = recordingCalls.at(-1).session;
  nativeHandlers.get("stet://shortcut-recorded")({ payload: { session: first, binding: "F12" } });
  assert.equal(node("shortcut-key").value, "F9");
  windowHandlers.get("blur")();
  nativeHandlers.get("stet://shortcut-recorded")({ payload: { session: second, binding: "F10" } });
  api.click["shortcut-cancel"]();
  assert.equal(calls.length, 0);
  assert.equal(api.getState().shortcuts[0].binding, "F9");
});

test("unsupported and modifier-only presses leave the shortcut draft unchanged", async () => {
  const { api, node } = harness();
  api.click["shortcut-edit"]({ dataset: { id: "review" } });
  await new Promise(setImmediate);
  for (const key of ["Control", "Delete"]) await node("shortcut-key").fire("keydown", { key, preventDefault() {}, stopPropagation() {} });
  assert.equal(node("shortcut-key").value, "F9");
  assert.match(node("shortcut-recording-status").textContent, /Use F1/);
});

test("a recording acknowledgement after Cancel cannot arm or change the next editor", async () => {
  let release;
  const { api, node, recordingCalls, nativeHandlers } = harness((name, payload) => {
    if (name === "shortcut_recording" && payload.active) return new Promise((resolve) => { release = resolve; });
  });
  api.click["shortcut-edit"]({ dataset: { id: "review" } });
  await Promise.resolve(); await Promise.resolve();
  await new Promise(setImmediate);
  const session = recordingCalls[0].session;
  api.click["shortcut-cancel"]();
  release();
  await Promise.resolve(); await Promise.resolve();
  nativeHandlers.get("stet://shortcut-recorded")({ payload: { session, binding: "F11" } });
  assert.equal(node("shortcut-editor").hidden, true);
  assert.equal(node("shortcut-key").value, "F9");
  assert.equal(recordingCalls.at(-1).active, false);
});

test("the shortcut editor offers custom strengths/templates and dispatches the chosen id", async () => {
  const { api, node, calls } = harness();
  api.click["shortcut-edit"]({ dataset: { id: "silent" } });
  const options = node("shortcut-task").children;
  const byValue = (value) => options.find((option) => option.value === value);
  assert.ok(byValue("full"), "built-in task ids remain available");
  assert.equal(byValue("tighten").text, "Tighten (custom strength)");
  assert.equal(byValue("memo").text, "Memo (custom template)");
  node("shortcut-task").value = "tighten";
  await api.click["shortcut-save"]();
  assert.equal(calls[0].name, "action");
  assert.equal(calls[0].payload.name, "shortcut_set");
  assert.equal(calls[0].payload.args.taskId, "tighten");
  assert.equal(node("shortcut-editor").hidden, true);
});

test("a deleted stored shortcut target stays visible and unavailable in the editor", () => {
  const { api, node } = harness();
  api.setState(inspect({ shortcuts: [
    { id: "review", binding: "F9", mode: "panel", taskId: "gone",
      taskName: "gone", taskKind: "missing", taskAvailable: false,
      taskReason: "The correction gone is not a task, strength or template in this profile.", conflict: null },
  ] }));
  api.click["shortcut-edit"]({ dataset: { id: "review" } });
  const options = node("shortcut-task").children;
  const fallback = options.find((option) => option.value === "gone");
  assert.ok(fallback, "the stored id is not silently replaced");
  assert.equal(fallback.disabled, true);
  assert.match(fallback.text, /unavailable/);
  assert.equal(node("shortcut-task").value, "gone");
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

test("a rejected protected-term save preserves its draft", async () => {
  const { api, node } = harness(async () => { throw new Error("list full"); });
  node("term-input").value = "  My term  ";
  await api.click["protected-term-add"]();
  assert.equal(node("term-input").value, "  My term  ");
});

test("History off still renders the retained count/cap and states the off rule once", () => {
  const { api, node } = harness();
  const state = inspect({ history: { enabled: false, count: 0, cap: 200, entries: [], detail: null } });
  api.setState(state);
  api.renderHistory(state);
  assert.equal(node("history-total").textContent, "0 of 200 stored");
  const listEmpty = node("history-list").children[0];
  const detailEmpty = node("history-detail").children[0];
  assert.match(listEmpty.children[0].textContent, /off/i);
  assert.match(listEmpty.children[1].textContent, /nothing is stored/i);
  assert.doesNotMatch(detailEmpty.children[1].textContent, /off/i);
  assert.match(detailEmpty.children[1].textContent, /when a record is open/i);
});

test("empty Chat is compact and does not repeat its reason in the composer", () => {
  const { api, node } = harness();
  const unavailable = inspect({ chat: {
    available: false, disabledReason: "Load the local model before asking Stet.",
    messages: [], busy: false, modelState: "Unloaded",
  } });
  api.setState(unavailable);
  api.renderChat(unavailable);
  assert.equal(node("chat-input").placeholder, "");
  assert.equal(node("chat-input").title, "Load the local model before asking Stet.");
  assert.equal(node("chat-surface").classList.contains("compact-empty"), true);
  const empty = node("chat-surface").children[0];
  assert.equal(empty.children[1].textContent, "Load the local model before asking Stet.");
  const withTurn = { ...unavailable, chat: { ...unavailable.chat, messages: [{ role: "user", text: "Explain this." }] } };
  api.setState(withTurn);
  api.renderChat(withTurn);
  assert.equal(node("chat-surface").classList.contains("compact-empty"), false);
});

test("Settings Chat states unmeasured sampling once and keeps measured values per field", () => {
  const { api, node } = harness();
  const unmeasured = inspect();
  api.setState(unmeasured);
  api.renderSettings(unmeasured);
  assert.equal(node("sampling-chat-note").hidden, false);
  assert.match(node("sampling-chat-note").textContent, /No request sent yet/i);
  assert.equal(node("sampling-chat").children.length, 4);
  for (const label of node("sampling-chat").children) {
    const effective = label.children.find((child) => child.dataset && child.dataset.effective === "1");
    assert.equal(effective.hidden, true);
  }
  const measuredHarness = harness();
  const measured = inspect({ sampling: { chat: {
    requested: { temperature: 0.8, top_k: 40, top_p: 0.95, min_p: 0.05 },
    effective: { temperature: 0.2, top_k: 40, top_p: 0.95, min_p: 0.05 },
  } } });
  measuredHarness.api.setState(measured);
  measuredHarness.api.renderSettings(measured);
  assert.equal(measuredHarness.node("sampling-chat-note").hidden, true);
  const effective = measuredHarness.node("sampling-chat").children[0].children
    .find((child) => child.dataset && child.dataset.effective === "1");
  assert.equal(effective.hidden, false);
  assert.match(effective.textContent, /Last sent: 0\.2/);
});

test("stored model paths expose their full value as a tooltip", () => {
  const { api, node } = harness();
  const state = inspect({
    settings: {
      backend: { executable: { path: "C:/llama/llama-server.exe", unavailable: false } },
      models: {
        correction: { path: "C:/models/correction-model.gguf", unavailable: false },
        chat: { path: "C:/models/chat-model.gguf", unavailable: false },
      },
    },
    chat: { modelPath: "C:/models/chat-model.gguf" },
  });
  api.setState(state);
  api.renderSettings(state);
  assert.equal(node("model-server").title, "C:/llama/llama-server.exe");
  assert.equal(node("model-path").title, "C:/models/correction-model.gguf");
  assert.equal(node("chat-settings-model").title, "C:/models/chat-model.gguf");
});

test("unloading releases the model-file controls even while a refused review is open", () => {
  const { api, node } = harness();
  const base = {
    job: 3, revision: 7, busy: false,
    settings: {
      backend: { executable: { path: "C:/llama/llama-server.exe", unavailable: false } },
      models: {
        correction: { path: "C:/models/current.gguf", unavailable: false },
        recents: [
          { path: "C:/models/current.gguf", unavailable: false },
          { path: "C:/models/other.gguf", unavailable: false },
        ],
      },
    },
  };
  // A loaded model owns the process, so every file control waits for Unload.
  const loaded = inspect({ ...base, availability: "Ready", modelState: "Ready" });
  api.renderSettings(loaded);
  for (const id of ["model-path", "model-server", "model-active-select"]) {
    assert.equal(node(id).disabled, true, id + " waits for Unload");
  }
  for (const action of ["choose-model", "choose-server", "paths-save"]) {
    assert.equal(node("action:" + action).disabled, true, action + " waits for Unload");
  }
  assert.equal(node("action:model-unload").disabled, false, "Unload must release those controls");

  // The reported defect: a refused correction stays open (job 3), so the old shared lock kept
  // every file control grey even after Unload. Choosing a file only stores the next path.
  const unloaded = inspect({ ...base, availability: "Unloaded", modelState: "Unloaded" });
  api.renderSettings(unloaded);
  for (const id of ["model-path", "model-server", "model-active-select"]) {
    assert.equal(node(id).disabled, false, id + " must work after Unload");
  }
  for (const action of ["choose-model", "choose-server", "paths-save"]) {
    assert.equal(node("action:" + action).disabled, false, action + " must work after Unload");
    assert.equal(node("action:" + action).title, "", action + " has no refusal to explain");
  }
  assert.equal(node("action:load").disabled, false, "Load can recover the refused review");

  const gpu = node("hardware-fields").children
    .map((label) => label.children[1])
    .find((input) => input.dataset.hardwareKey === "gpu_layers");
  assert.equal(gpu.disabled, false, "an ineligible review can choose launch settings");
  api.renderSettings({ ...unloaded, corrected: "An admitted correction" });
  assert.equal(node("action:load").disabled, true, "an admitted review still owns its model settings");
  assert.equal(gpu.disabled, true, "an admitted review locks hardware");
});

test("GPU layers shows Auto when empty; refusal reasons lead with their concise text", () => {
  const { api, node } = harness();
  const state = inspect({ settings: { models: { shared_hardware: { gpu_layers: null } } } });
  api.setState(state);
  api.renderSettings(state);
  const gpu = node("hardware-fields").children
    .map((label) => label.children[1])
    .find((input) => input.dataset.hardwareKey === "gpu_layers");
  assert.equal(gpu.placeholder, "Auto");

  const reason = "Exact reconstruction admits in-place edits only: structural note generation is refused by the frozen contract (measured MarkerMismatch) and this pass adds no second admission mode.";
  const row = settings.strengthRows(inspect({ surfaces: { strengths: [{
    id: "notes", name: "Notes from Prose", builtin: true, taskId: "notes_prose",
    instructions: "Convert prose into notes.", available: false, reason,
  }] } }))[0];
  const described = api.descriptionRow(row);
  assert.equal(described.detail.children[0].className, "row-unavailable");
  assert.match(described.detail.children[0].textContent, /^Unavailable: Exact reconstruction admits in-place edits only\.$/);
  assert.equal(described.detail.children[0].title, reason);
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

test("clearing GPU layers requests Auto rather than silently selecting CPU-only", async () => {
  const { calls, documentHandlers } = harness();
  await documentHandlers.get("change")({target: {
    value: "", dataset: {hardwareKey: "gpu_layers"},
    matches(selector) { return selector === "[data-hardware-key]"; },
  }});
  assert.equal(calls[0].payload.name, "hardware_set");
  assert.equal(calls[0].payload.args.value, null);
});

test("header settings button navigates directly to general settings and hides inside settings", () => {
  const { api, node } = harness();
  api.showView("review");
  assert.equal(node("app-settings").hidden, false);
  api.showView("settings", "general");
  assert.equal(node("app-settings").hidden, true);
  assert.equal(node("app-back").hidden, false);
});

test("keep-loaded button syncs models.correction.keep_loaded and disables idle timeout while active", () => {
  const { api, node, calls } = harness();
  const state = inspect({
    availability: "Ready",
    settings: { models: { correction: { autoload: true, keep_loaded: true, idle_seconds: 300 } } },
  });
  api.setState(state);
  api.renderSettings(state);
  assert.equal(node("model-keep-loaded-btn").textContent, "Keep loaded: On");
  assert.equal(node("model-keep-loaded-btn").getAttribute("aria-pressed"), "true");
  assert.equal(node("correction-idle").disabled, true);

  api.click["toggle-keep-loaded"]();
  assert.equal(calls[0].payload.name, "settings_set");
  assert.deepEqual(calls[0].payload.args, { path: "models.correction.keep_loaded", value: false });

  const offState = inspect({
    availability: "Ready",
    settings: { models: { correction: { autoload: true, keep_loaded: false, idle_seconds: 120 } } },
  });
  api.setState(offState);
  api.renderSettings(offState);
  assert.equal(node("model-keep-loaded-btn").textContent, "Keep loaded: Off");
  assert.equal(node("model-keep-loaded-btn").getAttribute("aria-pressed"), "false");
  assert.equal(node("correction-idle").disabled, false);
});

test("download controls dispatch only the chosen catalog ID", async () => {
  const { api, node, calls } = harness();
  api.setState(inspect({job:0,availability:"Unloaded"}));
  node("download-model").value = "stetlm-1.7b-q8";
  await api.click["download-model"]();
  assert.equal(calls[0].payload.name,"download_start");
  assert.deepEqual(calls[0].payload.args,{kind:"model",id:"stetlm-1.7b-q8"});
});

test("download catalog marks the first-run recommendation without hiding alternatives", () => {
  const { api, node } = harness();
  const state = inspect({job:0,availability:"Unloaded",downloadCatalog:{
    models:[{id:"stetlm-1.7b-q4",name:"StetLM-1.7B-UD-Q4_K_XL.gguf",recommended:true,bytes:1349311840},
      {id:"stetlm-1.7b-q8",name:"StetLM-1.7B-Q8_0.gguf",recommended:false,bytes:1846243712}],
    backends:[{id:"llama-b13368-cuda-12.4-x64",name:"NVIDIA CUDA 12 (GPU)",recommended:true,bytes:780986837},
      {id:"llama-b13368-cpu-x64",name:"CPU",recommended:false,bytes:27446602}]}});
  api.setState(state);
  api.renderSettings(state);
  const choices=node("download-model").children;
  assert.equal(choices.length,2);
  assert.match(choices[0].text,/StetLM-1\.7B-UD-Q4_K_XL.*Recommended/);
  assert.doesNotMatch(choices[1].text,/Recommended/);
  const backends=node("download-backend").children;
  assert.equal(backends.length,2);
  assert.match(backends[0].text,/NVIDIA CUDA 12 \(GPU\).*Recommended/);
  assert.doesNotMatch(backends[1].text,/Recommended/);
});

test("missing-model setup dialog auto-opens once on Welcome, auto-expands downloads, and dispatches catalog IDs", async () => {
  const { api, node, calls, nativeHandlers } = harness();
  const missingState = inspect({
    job: 0, availability: "Missing", availabilityReason: "no server path", view: "welcome",
    downloadCatalog: {
      backends: [
        { id: "llama-b13368-cuda-12.4-x64", name: "NVIDIA CUDA 12 (GPU)", recommended: true, bytes: 780986837 },
        { id: "llama-b13368-cpu-x64", name: "CPU", recommended: false, bytes: 27446602 },
      ],
      models: [
        { id: "stetlm-1.7b-q4", name: "StetLM-1.7B-UD-Q4_K_XL.gguf", recommended: true, bytes: 1717836864 },
      ],
    },
  });
  api.render(missingState);
  assert.equal(node("setup-dialog").open, true, "setup dialog auto-opens on Welcome when model is missing");
  assert.equal(node("model-downloads").open, true, "model-downloads auto-expands when model is missing");
  assert.equal(node("setup-backend").value, "llama-b13368-cuda-12.4-x64");

  await api.click["setup-download-backend"]();
  assert.equal(calls.at(-1).payload.name, "download_start");
  assert.deepEqual(calls.at(-1).payload.args, { kind: "backend", id: "llama-b13368-cuda-12.4-x64" });

  await api.click["setup-close"]();
  assert.equal(node("setup-dialog").open, false);

  // Subsequent polls on Welcome do not reopen once dismissed in this session.
  api.render(missingState);
  assert.equal(node("setup-dialog").open, false);

  // Host setup-required event (e.g. capture hotkey while missing) reopens the dialog.
  nativeHandlers.get("stet://setup-required")();
  assert.equal(node("setup-dialog").open, true);

  await api.click["setup-open-models"]();
  assert.equal(node("setup-dialog").open, false);
  assert.equal(calls.at(-1).payload.name, "open_view");
  assert.deepEqual(calls.at(-1).payload.args, { view: "settings.models" });
});

test("the active model selector shows the model in use and adopts a recent one", async () => {
  const { api, node, calls, documentHandlers } = harness();
  const state = inspect({
    availability: "Ready",
    settings: {
      backend: { executable: { path: "C:/llama/llama-server.exe", unavailable: false } },
      models: {
        correction: { path: "C:/models/in-use.gguf", unavailable: false },
        recents: [
          { path: "C:/models/in-use.gguf", unavailable: false },
          { path: "C:/models/older.gguf", unavailable: false },
          { path: "C:/models/gone.gguf", unavailable: true },
        ],
      },
    },
  });
  api.setState(state);
  api.renderSettings(state);
  const select = node("model-active-select");
  const [placeholder, current, older, gone] = select.children;
  assert.equal(placeholder.text, "Choose a model\u2026");
  assert.equal(placeholder.selected, false, "a model in use is the visible choice, not the placeholder");
  assert.equal(current.text, "in-use \u00b7 in use");
  assert.equal(current.selected, true);
  assert.equal(current.disabled, true, "the model in use is not offered as a switch");
  assert.equal(older.disabled, false);
  assert.equal(gone.text, "gone \u00b7 missing");
  assert.equal(gone.disabled, true, "a missing file cannot be adopted");
  assert.match(node("model-active-note").textContent, /Switching here changes the model/);
  await documentHandlers.get("change")({target: {
    value: "C:/models/older.gguf",
    matches(selector) { return selector === "#model-active-select"; },
  }});
  assert.equal(calls[0].payload.name, "recents_use");
  assert.deepEqual(calls[0].payload.args, {path: "C:/models/older.gguf", kind: "correction"});
});

test("the model dropdown placeholder opens the GGUF picker instead of doing nothing", async () => {
  const { api, calls, documentHandlers } = harness();
  const state = inspect({
    availability: "Unloaded",
    settings: {
      models: {
        correction: { path: "C:/models/in-use.gguf", unavailable: false },
        recents: [{ path: "C:/models/in-use.gguf", unavailable: false }],
      },
    },
  });
  api.setState(state);
  api.renderSettings(state);
  await documentHandlers.get("change")({ target: {
    value: "",
    matches(selector) { return selector === "#model-active-select"; },
  }});
  assert.equal(calls.length, 1);
  assert.equal(calls[0].payload.name, "choose_model");
});

test("a profile with no known model still explains how to choose one", () => {
  const { api, node } = harness();
  const state = inspect({availability: "Unloaded"});
  api.setState(state);
  api.renderSettings(state);
  const select = node("model-active-select");
  assert.equal(select.children.length, 1);
  assert.equal(select.children[0].text, "No models yet \u2014 choose a GGUF file");
  assert.equal(select.children[0].selected, true);
  assert.equal(select.disabled, true);
  assert.match(node("model-active-note").textContent, /No other model is known yet/);
});

test("model sampling is an explicit writing-only catalog request", async () => {
  const { api, node, calls } = harness();
  api.setState(inspect({job:0,availability:"Unloaded"}));
  node("download-model").value = "stetlm-1.7b-q4";
  await api.click["model-sampling-preset"]();
  assert.equal(calls[0].payload.name,"sampling_preset");
  assert.deepEqual(calls[0].payload.args,{scope:"writing",id:"stetlm-1.7b-q4"});
});

test("closing via app-close blurs stale focus and review navigation restores Enter-to-replace", async () => {
  const { api, node, calls, nativeHandlers, documentHandlers, document } = harness();
  api.setState(inspect({ job: 7, revision: 3, eligible: true, corrected: "Clean text.", busy: false }));
  const closeBtn = node("app-close");
  closeBtn.closest = (sel) => (sel.includes("button") ? closeBtn : null);
  closeBtn.focus();
  assert.equal(document.activeElement, closeBtn);

  await api.windowCommand("close");
  assert.equal(document.activeElement, null, "closing blurs titlebar button so reopen does not re-activate Close");

  nativeHandlers.get("stet://navigate")({ payload: { view: "review" } });
  assert.equal(document.activeElement, node("review"));

  let prevented = false;
  documentHandlers.get("keydown")({
    key: "Enter",
    target: document.activeElement,
    preventDefault() { prevented = true; },
  });
  assert.equal(prevented, true);
  const actionCalls = calls.filter((c) => c.name === "action");
  assert.equal(actionCalls.at(-1).payload.name, "replace");
  assert.deepEqual(actionCalls.at(-1).payload.args, { revision: 3 });
});

test("navigating into Review neutralizes stale nav button focus without stealing focus off other views", () => {
  const { api, node, nativeHandlers, documentHandlers, calls, document } = harness();
  api.setState(inspect({ job: 4, revision: 1, eligible: true, corrected: "Done.", busy: false }));

  const welcomeBtn = node("welcome-review");
  welcomeBtn.closest = (sel) => (sel.includes("button") ? welcomeBtn : null);
  api.showView("welcome", null, { dispatch: false });
  welcomeBtn.focus();

  api.showView("review", null, { dispatch: false });
  assert.equal(document.activeElement, node("review"));

  let prevented = false;
  documentHandlers.get("keydown")({
    key: "Enter",
    target: document.activeElement,
    preventDefault() { prevented = true; },
  });
  assert.equal(prevented, true);
  assert.equal(calls.at(-1).payload.name, "replace");

  api.showView("settings", "general", { dispatch: false });
  const settingBtn = node("setting-nav-btn");
  settingBtn.focus();
  assert.equal(document.activeElement, settingBtn, "opening Settings does not pull focus back to Review");
});

test("neutral focus never asks the review pane for a focus ring", () => {
  const { api, node, document } = harness();
  api.setState(inspect({ job: 4, revision: 1, eligible: true, corrected: "Done.", busy: false }));
  const review = node("review");
  review.focusOptions = null;
  assert.equal(api.focusReviewNeutral(), true);
  assert.equal(document.activeElement, review);
  assert.ok(review.focusOptions, "focus must be called with options");
  assert.equal(review.focusOptions.preventScroll, true);
  assert.equal(review.focusOptions.focusVisible, false,
    "the browser must not paint the accent ring around the whole document pane");
});

test("first paint never focuses the review, so opening the app does not outline the document", () => {
  const { api, document, node } = harness();
  api.setState(inspect({ job: 7, revision: 3, eligible: true, corrected: "Done.", busy: false }));
  assert.equal(document.activeElement, null);
  assert.notEqual(document.activeElement, node("review"));
});

test("strength change, template chip, rerun, and correct-each-line neutralize focus to #review", async () => {
  const { api, node, calls, documentHandlers, document } = harness();

  // Active job: strength change triggers rerun and moves focus off <select>.
  api.setState(inspect({ job: 9, revision: 2, eligible: true, corrected: "Ready.", busy: false }));
  const select = node("strength-select");
  select.closest = (sel) => (sel.includes("select") ? select : null);
  select.focus();
  await documentHandlers.get("change")({
    target: {
      value: "gentle",
      matches(selector) { return selector === "#strength-select"; },
    },
  });
  assert.equal(calls.at(-1).payload.name, "rerun");
  assert.equal(document.activeElement, node("review"));

  // Job 0: strength change saves default and still moves focus off <select>.
  api.setState(inspect({ job: 0, busy: false }));
  select.focus();
  await documentHandlers.get("change")({
    target: {
      value: "medium",
      matches(selector) { return selector === "#strength-select"; },
    },
  });
  assert.equal(calls.at(-1).payload.name, "strength_select");
  assert.equal(document.activeElement, node("review"));

  // Template chip click moves focus off the chip to #review, then Enter arms accept while busy and replaces on ready.
  api.render(readyReview({ job: 10, revision: 1, eligible: true, corrected: "Draft", busy: false }));
  const chip = node("template-chip-1");
  chip.closest = (sel) => (sel.includes("button") ? chip : null);
  chip.focus();
  await api.click["apply-template"]({ dataset: { id: "polite" } });
  assert.equal(calls.at(-1).payload.name, "rerun");
  assert.equal(document.activeElement, node("review"));

  api.render(readyReview({ job: 10, revision: 1, busy: true, corrected: null, stream: "Polishing", eligible: false, delivery: null }));
  let busyPrevented = false;
  documentHandlers.get("keydown")({
    key: "Enter",
    target: document.activeElement,
    preventDefault() { busyPrevented = true; },
  });
  assert.equal(busyPrevented, true, "Enter during busy calls preventDefault alongside armAccept");
  assert.equal(calls.filter((c) => c.payload?.name === "replace").length, 0);

  api.render(readyReview({ job: 10, revision: 2, busy: false, corrected: "Polished.", eligible: true, delivery: null }));
  assert.equal(calls.at(-1).payload.name, "replace");
  assert.deepEqual(calls.at(-1).payload.args, { revision: 2 });

  // Rerun & correct-each-line neutralize focus.
  const rerunBtn = node("rerun");
  rerunBtn.focus();
  await api.click["rerun"]();
  assert.equal(document.activeElement, node("review"));

  const linesBtn = node("correct-each-line");
  linesBtn.focus();
  await api.click["correct-each-line"]();
  assert.equal(document.activeElement, node("review"));
});

test("new captured job neutralizes stale control focus while same-job polls preserve Tab focus", () => {
  const { api, node, document } = harness();
  api.render(readyReview({ job: 1, revision: 1, busy: false, corrected: "First", eligible: true }));

  const copyBtn = node("copy-original");
  copyBtn.focus();
  assert.equal(document.activeElement, copyBtn);

  // Streaming/polling update for the SAME job must NOT steal Tab focus.
  api.render(readyReview({ job: 1, revision: 1, busy: false, corrected: "First updated", eligible: true }));
  assert.equal(document.activeElement, copyBtn);

  // Arrival of a NEW job resets focus back to neutral #review.
  api.render(readyReview({ job: 2, revision: 1, busy: true, corrected: null, stream: "Second", eligible: false }));
  assert.equal(document.activeElement, node("review"));
});

test("enterOwnedByControl skips disabled/hidden/inactive controls while preserving enabled Tab targets and .change", () => {
  const { api, node, documentHandlers, calls } = harness();
  api.showView("review", null, { dispatch: false });
  api.setState(inspect({ job: 12, revision: 4, busy: false, corrected: "Clean.", eligible: true }));

  const enabledBtn = {
    disabled: false,
    hasAttribute() { return false; },
    getAttribute() { return null; },
    closest(sel) {
      if (sel.includes("button")) return this;
      return null;
    },
  };
  assert.equal(api.enterOwnedByControl(enabledBtn), true, "enabled visible button owns Enter");

  const disabledBtn = {
    disabled: true,
    hasAttribute(n) { return n === "disabled"; },
    getAttribute() { return null; },
    closest(sel) { return sel.includes("button") ? this : null; },
  };
  assert.equal(api.enterOwnedByControl(disabledBtn), false, "disabled button does not swallow Enter");

  const ariaDisabledBtn = {
    disabled: false,
    hasAttribute() { return false; },
    getAttribute(n) { return n === "aria-disabled" ? "true" : null; },
    closest(sel) { return sel.includes("button") ? this : null; },
  };
  assert.equal(api.enterOwnedByControl(ariaDisabledBtn), false, "aria-disabled button does not swallow Enter");

  const inactiveViewBtn = {
    disabled: false,
    hasAttribute() { return false; },
    getAttribute() { return null; },
    closest(sel) {
      if (sel.includes("button")) return this;
      if (sel.includes(".view:not(.active)")) return { id: "view-welcome" };
      return null;
    },
  };
  assert.equal(api.enterOwnedByControl(inactiveViewBtn), false, "button inside inactive view does not swallow Enter");

  const changeWord = {
    disabled: false,
    hasAttribute() { return false; },
    getAttribute() { return null; },
    closest(sel) { return sel.includes(".change") ? this : null; },
  };
  assert.equal(api.enterOwnedByControl(changeWord), true, "visible .change span keeps its own Enter");

  let prevented = false;
  documentHandlers.get("keydown")({
    key: "Enter",
    target: inactiveViewBtn,
    preventDefault() { prevented = true; },
  });
  assert.equal(prevented, true);
  assert.equal(calls.at(-1).payload.name, "replace");
});

test("focusReviewNeutral does not steal focus from open modals, open actions menu, or chat composer", () => {
  const { api, node, document } = harness();
  api.showView("review", null, { dispatch: false });

  const editInput = node("editor-input");
  editInput.focus();
  node("editor").open = true;
  assert.equal(api.focusReviewNeutral(), false);
  assert.equal(document.activeElement, editInput);
  node("editor").open = false;

  node("confirm-dialog").open = true;
  assert.equal(api.focusReviewNeutral(), false);
  assert.equal(document.activeElement, editInput);
  node("confirm-dialog").open = false;

  node("actions").hidden = false;
  assert.equal(api.focusReviewNeutral(), false);
  assert.equal(document.activeElement, editInput);
  node("actions").hidden = true;

  node("chat-input").focus();
  assert.equal(api.focusReviewNeutral(), false);
  assert.equal(document.activeElement, node("chat-input"));
});

test("host stet://navigate before initial poll boot completes stays on Review and keeps #review focused", () => {
  const { api, node, nativeHandlers, document } = harness();
  nativeHandlers.get("stet://navigate")({ payload: { view: "review" } });
  api.render(inspect({ job: 3, revision: 1, busy: false, corrected: "Clean.", eligible: true }));
  assert.equal(node("app-view-label").textContent, "Review");
  assert.equal(node("app-back").hidden, true);
  assert.equal(document.activeElement, node("review"));
});

test("streaming on Review skips off-screen renders and flushes on view switch or completion", () => {
  const { api, node } = harness();
  const streaming = readyReview({
    job: 21,
    revision: 1,
    busy: true,
    corrected: null,
    eligible: false,
    stream: "Drafting",
    modelRequests: {
      writing: [{ endpoint: "/v1/chat/completions", body: { messages: [{ role: "user", content: "hi" }] } }],
      chat: [],
    },
  });
  api.render(streaming);
  assert.equal(node("review").children[0].children[0].textContent, "Drafting");
  assert.equal(node("about-mount").dataset.built, undefined, "About mount is deferred while streaming on Review");
  assert.equal(node("requests-writing").children.length, 0, "Request inspection is deferred while streaming on Review");

  // Unchanged stream frame keeps the existing DOM node instead of rebuilding it.
  const firstChild = node("review").children[0];
  api.render(streaming);
  assert.equal(node("review").children[0], firstChild);

  // Navigating away from Review flushes deferred off-screen views immediately.
  api.showView("settings", "models", { dispatch: false });
  assert.equal(node("about-mount").dataset.built, "1");
  assert.equal(node("requests-writing").children.length, 1);

  // Returning to Review, another streaming update defers off-screen updates until completion.
  api.showView("review", null, { dispatch: false });
  api.render(readyReview({
    job: 22,
    revision: 1,
    busy: true,
    corrected: null,
    eligible: false,
    stream: "Second",
    modelRequests: { writing: [], chat: [] },
  }));
  assert.equal(node("requests-writing").children.length, 1, "Off-screen request list stays untouched during streaming");

  api.render(readyReview({
    job: 22,
    revision: 2,
    busy: false,
    corrected: "Second.",
    eligible: true,
    modelRequests: { writing: [], chat: [] },
  }));
  assert.match(node("requests-writing").children[0].textContent, /No request/);
});

test("load phase skips offscreenStale deferral, stays on idle poll delay, and blocks Enter armAccept", async () => {
  const { api, node, documentHandlers } = harness();
  const loadingOnCapture = inspect({
    job: 23,
    revision: 1,
    busy: true,
    corrected: null,
    original: "Captured text",
    availability: "Loading",
    operationName: "load_on_capture",
    operationPhase: "Loading model",
    operationStartedAt: 1000,
    settings: { backend: { device: "auto" }, models: { correction: { path: "C:/models/a.gguf" } } },
  });
  api.render(loadingOnCapture);
  assert.equal(api.pollDelay(loadingOnCapture), 400);
  assert.equal(node("about-mount").dataset.built, "1", "offscreen settings/about still render during model load");
  assert.equal(node("review").textContent, "Loading the local model\u2026");

  await documentHandlers.get("keydown")({
    key: "Enter",
    target: node("review"),
    preventDefault() {},
  });
  assert.doesNotMatch(node("status").textContent, /will replace automatically/i);
});

test("requestListKey distinguishes equal-length requests and sets dir=auto on request text", () => {
  const { api, node } = harness();
  api.renderRequests("requests-writing", [{
    endpoint: "/v1/chat/completions",
    body: { messages: [{ role: "user", content: "alpha" }] },
    rendered_prompt: "prompt-1",
  }]);
  const firstChild = node("requests-writing").children[0];
  assert.equal(firstChild.children[2].dir, "auto");

  api.renderRequests("requests-writing", [{
    endpoint: "/v1/chat/completions",
    body: { messages: [{ role: "user", content: "omega" }] },
    rendered_prompt: "prompt-2",
  }]);
  assert.notEqual(node("requests-writing").children[0], firstChild, "equal-length mutation must repaint requests");
});

test("applyStreamEvent preserves monotonic pending-source tail across interleaved polls without flicker", () => {
  const { api, node } = harness();
  const original = "the package arrived.";
  const initial = inspect({
    job: 22,
    revision: 3,
    busy: true,
    corrected: null,
    original,
    stream: "the ",
    streamSequence: 1,
    streamSegments: [{ text: "the " }, { text: "package arrived.", pending: true }],
  });
  api.render(initial);
  const review = node("review");
  assert.equal(review.children[0].children[1].className, "pending-source");
  assert.equal(review.children[0].children[1].textContent, "package arrived.");

  api.applyStreamEvent({
    job: 22,
    revision: 3,
    streamSequence: 2,
    stream: "the package ",
    streamSegments: [{ text: "the package " }, { text: "arrived.", pending: true }],
  });
  assert.equal(review.children[0].children[0].textContent, "the package ");
  assert.equal(review.children[0].children[1].className, "pending-source");
  assert.equal(review.children[0].children[1].textContent, "arrived.");

  // Stale poll with older streamSequence must not flash the longer tail back.
  api.render(inspect({
    job: 22,
    revision: 3,
    busy: true,
    corrected: null,
    original,
    stream: "the ",
    streamSequence: 1,
    streamSegments: [{ text: "the " }, { text: "package arrived.", pending: true }],
  }));
  assert.equal(review.children[0].children[0].textContent, "the package ");
  assert.equal(review.children[0].children[1].textContent, "arrived.");

  // Newer poll and next stream event continue monotonically without dropping pending-source.
  api.render(inspect({
    job: 22,
    revision: 3,
    busy: true,
    corrected: null,
    original,
    stream: "the package arr",
    streamSequence: 3,
    streamSegments: [{ text: "the package arr" }, { text: "ived.", pending: true }],
  }));
  assert.equal(review.children[0].children[1].textContent, "ived.");
});

test("applyStreamEvent syncs newer rerun revision before poll clears prior corrected diff", () => {
  const { api, node } = harness();
  api.render(readyReview({ job: 30, revision: 5, busy: true, corrected: "old result", stream: "", operationPhase: "Correcting" }));
  api.applyStreamEvent({ job: 30, revision: 6, streamSequence: 1, stream: "new stream" });
  assert.equal(api.getState().revision, 6);
  assert.equal(api.getState().corrected, null);
  assert.equal(node("review").children[0].children[0].textContent, "new stream");
});

test("History preserves focused row button across selection changes and Chat updates stream in place with dir=auto", () => {
  const { api, node, document } = harness();
  const baseHistory = {
    enabled: true,
    count: 2,
    cap: 200,
    entries: [
      { id: "h1", ts: 1000, taskId: "full", strengthId: "full", delivery: "verified", preview: "First", undone: false },
      { id: "h2", ts: 2000, taskId: "full", strengthId: "full", delivery: "verified", preview: "Second", undone: false },
    ],
  };
  api.renderHistory(inspect({ history: baseHistory }));
  const firstRow = node("history-list").children[0];
  firstRow.focus();
  api.selectHistory("h1");
  api.renderHistory(inspect({ history: baseHistory }));
  assert.equal(document.activeElement, firstRow);
  assert.equal(firstRow.getAttribute("aria-current"), "true");

  const chatBase = inspect({
    chat: { available: true, busy: true, messages: [{ role: "user", text: "Hello?" }], stream: "One", modelState: "Ready" },
  });
  api.renderChat(chatBase);
  const surface = node("chat-surface");
  const committedTurn = surface.children[0];
  assert.equal(committedTurn.children[1].dir, "auto");
  const streamingTurn = surface.querySelector('[data-streaming="1"]');
  assert.ok(streamingTurn);
  assert.equal(streamingTurn.children[1].dir, "auto");

  api.renderChat({ ...chatBase, chat: { ...chatBase.chat, stream: "One two" } });
  assert.equal(surface.children[0], committedTurn, "committed turns are not rebuilt while streaming");
  assert.equal(streamingTurn.children[1].textContent, "One two");
});

test("Tab on actions context menu restores focus and CPU-degraded Ready renders amber Ready (CPU)", () => {
  const { api, node, document } = harness();
  const anchor = node("menu-anchor");
  anchor.focus();
  node("actions").hidden = false;
  api.setMenu({ id: 1, original: "teh", returnFocus: anchor });
  node("actions").fire("keydown", { key: "Tab", preventDefault() {} });
  assert.equal(document.activeElement, anchor);

  const degraded = readyReview({
    availability: "Ready",
    availabilityReason: null,
    settings: {
      backend: { device: "auto", executable: { path: "C:/llama/llama-server.exe" } },
      models: { correction: { path: "C:/models/qwen.gguf" } },
    },
    hardware: {
      requested: { device: "auto" },
      observed: { status: "observed", placement: "cpu", fell_back_to_cpu: true, live_gpu_active: false },
    },
  });
  api.renderReview(degraded);
  api.renderSettings(degraded);
  assert.equal(node("model-lamp").className, "lamp lamp-warn");
  assert.equal(node("model-state-text").textContent, "Ready (CPU)");
  assert.equal(node("review-model-lamp").className, "lamp lamp-warn");
  assert.match(node("review-model-name").textContent, /ready \(CPU\)/);
  assert.equal(node("model-availability-lamp").className, "lamp lamp-warn");
  assert.equal(node("model-availability-text").textContent, "Ready (CPU)");
  assert.equal(node("model-operation-failure").hidden, false);
  assert.match(node("model-operation-failure").textContent, /CPU instead of your GPU/);
});

test("template chips remain enabled during active correction and rerun immediately on click", async () => {
  const { api, node, calls, documentHandlers } = harness();
  const correcting = readyReview({
    job: 12,
    revision: 3,
    busy: true,
    availability: "Ready",
    modelState: "Ready",
    corrected: null,
    original: "Teh quick brown fox",
    stream: "The quick",
    operationName: "capture",
    operationPhase: "Correcting",
    capturedStrength: "full",
    capturedTemplate: null,
    delivery: null,
  });
  api.render(correcting);
  assert.equal(node("strength-select").disabled, true);
  const chips = node("template-chips").children;
  assert.ok(chips.length > 0);
  assert.ok(chips.every((chip) => chip.disabled === false));

  // Arm Enter accept while busy, then switch template; clicking a template clears armedAccept and sends rerun.
  documentHandlers.get("keydown")({
    key: "Enter",
    target: node("review"),
    preventDefault() {},
  });
  await api.click["apply-template"]({ dataset: { id: "professional" } });
  assert.equal(calls.at(-1).payload.name, "rerun");
  assert.equal(calls.at(-1).payload.job, 12);
  assert.deepEqual(calls.at(-1).payload.args, { templateId: "professional" });
  assert.match(node("notice").textContent, /Stopping and applying the selected template/);

  // Even if job 12 finished in the meantime, switching templates cleared armedAccept so replace is not fired automatically.
  api.render(readyReview({ job: 12, revision: 4, busy: false, corrected: "The quick brown fox.", eligible: true, delivery: null }));
  assert.equal(calls.filter((call) => call.payload?.name === "replace").length, 0);

  // During model loading phase or before capture (job 0), template chips stay locked.
  api.render(readyReview({
    job: 0,
    busy: true,
    operationName: "load_on_capture",
    operationPhase: "Loading model",
    original: "",
  }));
  assert.ok(node("template-chips").children.every((chip) => chip.disabled === true));
});

test("model-active-select snaps back on cancelled pick or failed switch, and preserves focus during polls", async () => {
  let failSwitch = false;
  const { api, node, calls, documentHandlers, document } = harness(async (name, payload) => {
    if (name === "action" && payload.name === "recents_use" && failSwitch) {
      throw new Error("Model file missing");
    }
  });
  const currentPath = "C:/models/active.gguf";
  const otherPath = "C:/models/other.gguf";
  const state = inspect({
    availability: "Unloaded",
    settings: {
      models: {
        correction: { path: currentPath },
        recent: [{ path: otherPath }],
      },
    },
  });
  api.setState(state);
  api.renderSettings(state);
  const select = node("model-active-select");
  assert.equal(select.value, currentPath);

  // While focused, a background poll must not overwrite the user's in-progress keyboard selection.
  select.focus();
  select.value = otherPath;
  api.renderSettings(state);
  assert.equal(select.value, otherPath, "background poll must not fight focused select");

  // Selecting the placeholder sends choose_model; if cancelled (model unchanged), select snaps back even while focused.
  select.value = "";
  select.matches = (sel) => sel === "#model-active-select";
  await documentHandlers.get("change")({ target: select });
  assert.equal(calls.at(-1).payload.name, "choose_model");
  assert.equal(select.value, currentPath, "cancelled picker snaps select back to active model");

  // Failed recents_use also snaps select back to the active model.
  failSwitch = true;
  select.value = otherPath;
  await documentHandlers.get("change")({ target: select });
  assert.equal(calls.at(-1).payload.name, "recents_use");
  assert.equal(select.value, currentPath, "failed switch snaps select back to active model");
  select.blur();
  assert.equal(document.activeElement, null);
});

test("Ctrl+C inside rejected-preview copies via provisional source and skips pane chrome", async () => {
  const { api, node, calls, documentHandlers, window } = harness();
  const review = node("review");
  const rejectedText = { nodeType: 3, textContent: "Draft model text", parentElement: { closest() { return null; } } };
  const rejectedPane = {
    className: "rejected-preview",
    children: [rejectedText],
    contains(target) { return target === this || target === rejectedText; },
  };
  review.queries = { ".rejected-preview": rejectedPane };
  review.replaceChildren(rejectedPane);
  api.setState(inspect({
    job: 9,
    revision: 2,
    busy: false,
    corrected: null,
    rejected: { job: 9, text: "Draft model text", reason: "Too long" },
  }));
  const range = {
    startContainer: rejectedText,
    startOffset: 0,
    endContainer: rejectedText,
    endOffset: "Draft model text".length,
    intersectsNode(target) { return target === rejectedPane || target === rejectedText; },
  };
  window.getSelection = () => ({
    rangeCount: 1,
    anchorNode: rejectedText,
    focusNode: rejectedText,
    getRangeAt() { return range; },
  });
  let prevented = false;
  documentHandlers.get("copy")({ preventDefault() { prevented = true; } });
  assert.equal(prevented, true);
  assert.equal(calls.at(-1).name, "clipboard_copy");
  assert.equal(calls.at(-1).payload.source, "provisional");
  assert.equal(calls.at(-1).payload.selection, "Draft model text");
});

test("Review hides boilerplate status on a complete review and collapses duplicate copy during clipboard recovery", () => {
  const { api, node } = harness();
  const complete = inspect({
    job: 4,
    busy: false,
    corrected: "Clean output.",
    delivery: null,
    clipboardRecovery: false,
    status: "Correction complete. Review, copy or replace the captured selection once.",
    availability: "Ready",
    modelState: "Ready",
  });
  api.setState(complete);
  api.renderReview(complete);
  assert.equal(node("status-bar").hidden, true, "complete review suppresses redundant bottom boilerplate");
  assert.equal(node("clipboard-recovery").hidden, true);

  const recovery = inspect({
    job: 4,
    busy: false,
    corrected: "Clean output.",
    delivery: { outcome: "uncertain(verify_unavailable)", clipboard: "deferred_unobserved", events: 4, proofConsumed: true },
    clipboardRecovery: true,
    status: "Check the result in your editor before starting another replacement.",
    availability: "Ready",
    modelState: "Ready",
  });
  api.setState(recovery);
  api.renderReview(recovery);
  assert.equal(node("clipboard-recovery").hidden, false, "inline clipboard recovery bar is shown");
  assert.equal(node("delivery").hidden, true, "footer delivery does not repeat clipboard recovery");
  assert.equal(node("status-bar").hidden, true, "bottom status bar does not repeat clipboard recovery");

  const keepOnly = inspect({
    job: 4,
    busy: false,
    corrected: "Clean output.",
    delivery: { outcome: "refused(publication_unverified)", clipboard: "failed(publication_unverified); original retained in memory", events: 0, proofConsumed: false },
    clipboardRecovery: true,
    clipboardRecoveryRestorable: false,
    status: "Keep current clipboard to clear the recovery notice.",
    availability: "Ready",
    modelState: "Ready",
  });
  api.setState(keepOnly);
  api.renderReview(keepOnly);
  assert.equal(node("clipboard-recovery").hidden, false, "keep-only recovery bar is shown");
  assert.equal(node("clipboard-restore").hidden, true, "Restore is hidden when no retry guard exists");
  assert.equal(node("clipboard-restore").disabled, true, "Restore is disabled when no retry guard exists");
  assert.match(node("clipboard-recovery-text").textContent, /Clipboard restore failed/);
});

test("Help About surfaces render configured keyboard shortcuts instead of Review footer", () => {
  const { api, node } = harness();
  for (const id of ["about-mount", "settings-about-mount"]) {
    const mount = node(id);
    api.buildAboutMount(mount);
    const all = (parent) => [parent, ...(parent.children || []).flatMap(all)];
    const shortcutsBox = all(mount).find((entry) => entry.dataset?.role === "help-shortcuts");
    assert.ok(shortcutsBox, id + " must build a keyboard shortcuts reference container");
    mount.queries = { '[data-role="help-shortcuts"]': shortcutsBox };
    api.renderAboutMount(mount, inspect({
      shortcuts: [
        { id: "review", binding: "F9", mode: "panel", taskId: "full", conflict: null },
        { id: "silent", binding: "F10", mode: "silent", taskId: "spelling", conflict: null },
      ],
    }));
    assert.equal(shortcutsBox.children.length, 2, id + " renders each configured shortcut");
    assert.equal(shortcutsBox.children[0].children[0].textContent, "F9");
    assert.equal(shortcutsBox.children[1].children[0].textContent, "F10");
  }
});

test("Cancel button sends numeric operation id rather than operationName", async () => {
  const { api, calls } = harness();
  api.setState(inspect({
    job: 4,
    busy: true,
    operation: 7,
    operationName: "capture",
    operationPhase: "Correcting",
    availability: "Ready",
    modelState: "Ready",
  }));
  api.click.cancel();
  await new Promise(setImmediate);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].name, "action");
  assert.equal(calls[0].payload.name, "cancel");
  assert.equal(calls[0].payload.args.operation, 7);
});
