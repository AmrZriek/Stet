"use strict";
// Stet V2 frontend: renders the inspect document (UI-CONTRACT sections 3-4) and
// dispatches frozen action names. No file access, no native API outside the bridge,
// no delivery verdicts computed here.
import { actionRequest } from "./views/actions.mjs";
import { isLoadPhase } from "./views/format.mjs";
import { reviewModel, reviewSegments, protectableTerm, mergeReviewSnapshot } from "./views/review.mjs";
import { historyModel } from "./views/history.mjs";
import {
  availabilityModel, modelFileName, shortcutRows, shortcutChoices, strengthRows, templateRows, protectedTerms,
  unavailableSurfaces, hardwareDisplayValue, flashAttentionPayload, splitReadonly,
  additionalInstructions, samplingRows, samplingNote, hardwareRows, backendDeviceModel, hardwareCpuDegraded, cpuDegradedReason,
  modelPaths, modelControlState, hasAdmittedReview, MODEL_CONTROL_ACTIONS, readonlyRows,
  isSettable, generalModel, chatSettingsModel, lifecycleModel, IDLE_SECONDS_RANGE, updateModel, downloadModel, downloadSize, downloadOptionLabel, setupMissing, modelNotices,
  diagnosticsModel, aboutModel, currentStrengthId, currentTemplateId,
} from "./views/settings.mjs";
import { chatModel, shouldSendOnEnter, launchContextModel } from "./views/chat.mjs";
import { resolveHostView, initialView, navigationModel } from "./views/navigation.mjs";
import { welcomeModel } from "./views/welcome.mjs";
import { recordedShortcut } from "./views/shortcut-recorder.mjs";

const byId = function (id) { return document.getElementById(id); };
const IS_MAC = /Mac/i.test((globalThis.navigator && (globalThis.navigator.userAgent || globalThis.navigator.platform)) || "");
function stateIsMac(state) {
  return state?.platform === "macos" || (state?.platform === undefined && IS_MAC);
}
const native = globalThis.__TAURI__ || {};
const invokeNative = typeof native.core?.invoke === "function" ? native.core.invoke : null;
const listenNative = typeof native.event?.listen === "function" ? native.event.listen : null;

function messageOf(error) {
  if (error && typeof error === "object" && "message" in error) return String(error.message);
  return String(error);
}

function setText(id, text) {
  const node = byId(id);
  if (node && node.textContent !== text) node.textContent = text;
}

function setHidden(id, hidden) {
  const node = byId(id);
  if (node) node.hidden = hidden;
}

function ensureChecked(input, checked) {
  if (input && input.checked !== checked) input.checked = checked;
}

function ensureValue(input, value) {
  if (input && document.activeElement !== input && input.value !== value) input.value = value;
}

function ensureTitle(node, text) {
  if (node) node.title = text || "";
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

/* ------------------------------------------------------------------ state */

let data = null;
let booted = false;
let pollInFlight = false;
let pollDirty = false;
let currentView = "review";
let settingsPage = "general";
let welcomeDismissedLocally = false;
let setupDialogAutoOpened = false;
let lastSetupPromptNonce = 0;
let downloadsAutoExpandedForMissing = false;
let navigationTouched = false;
let renderedRevision = null;
let streamRendered = { job: 0, revision: 0 };
let localStatus = null;
let noticeTimer = null;
let pendingConfirm = null;
let menuContext = null;
let editorContext = null;
let historySelection = { id: null, query: "" };
let shortcutEditing = null;
let shortcutRecording = null;
let shortcutSession = Date.now() * 1000;

/**
 * Open the shortcut editor for an existing row, or an unsaved one when the id is null.
 * The host assigns the id on save, so no surface invents one the build cannot read.
 */
function openShortcutEditor(row) {
  stopShortcutRecording();
  shortcutEditing = { ...row };
  setText("shortcut-editor-title", row.id ? "Edit shortcut" : "Add shortcut");
  byId("shortcut-key").value = row.binding;
  byId("shortcut-mode").value = row.mode;
  const taskSelect = byId("shortcut-task");
  taskSelect.replaceChildren();
  let current = false;
  for (const choice of shortcutChoices(data)) {
    const suffix = choice.kind === "strength" ? " (custom strength)" : (choice.kind === "template" ? " (custom template)" : "");
    const option = new Option(choice.name + suffix + (choice.available ? "" : " - unavailable"), choice.id);
    option.disabled = !choice.available;
    if (choice.reason) option.title = choice.reason;
    if (choice.id === row.taskId) current = true;
    taskSelect.append(option);
  }
  if (!current) {
    // A deleted or ambiguous stored selection stays visible instead of silently
    // becoming the first option.
    const option = new Option(row.taskName + " - unavailable", row.taskId);
    option.disabled = true;
    if (row.taskReason) option.title = row.taskReason;
    taskSelect.append(option);
  }
  taskSelect.value = row.taskId;
  byId("shortcut-editor").hidden = false;
  byId("shortcut-key").focus();
  startShortcutRecording();
}

let strengthEditing = null;
let templateEditing = null;
let chatSubmitting = false;
let offscreenStale = false;
let lastStreamPreview = null;
const signatures = {};

function signature(key, value) {
  const next = JSON.stringify(value);
  if (signatures[key] === next) return false;
  signatures[key] = next;
  return true;
}

function tell(text) {
  localStatus = { text: text, serverStatus: data ? data.status : null };
  setText("status", text);
}

function notice(text, kind) {
  const node = byId("notice");
  if (!node) return;
  if (node.dataset.dismissWired !== "1") {
    node.dataset.dismissWired = "1";
    node.title = "Click to dismiss";
    node.addEventListener("click", function () {
      clearTimeout(noticeTimer);
      node.hidden = true;
    });
  }
  node.textContent = text;
  node.classList.toggle("error", kind === "error");
  node.classList.toggle("success", kind === "success");
  node.setAttribute("role", kind === "error" ? "alert" : "status");
  node.hidden = false;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(function () { node.hidden = true; }, kind === "error" ? 9000 : 4500);
}

/* ----------------------------------------------------------------- bridge */

async function send(name, args, options) {
  const quiet = Boolean(options && options.quiet);
  if (!invokeNative) {
    if (!quiet) notice("This page is a design preview; the native bridge is unavailable.", "error");
    return false;
  }
  try {
    const snapshot = options && options.snapshot ? options.snapshot : data;
    const request = actionRequest(name, snapshot, args || {});
    await invokeNative("action", request);
    await poll();
    return true;
  } catch (error) {
    if (!quiet) notice(messageOf(error), "error");
    return false;
  }
}

async function command(name, payload) {
  if (!invokeNative) {
    notice("This page is a design preview; the native bridge is unavailable.", "error");
    return null;
  }
  try {
    return await invokeNative(name, payload || {});
  } catch (error) {
    notice(messageOf(error), "error");
    return null;
  }
}

async function copy(source, selection, snapshot, historyId, messageIndex) {
  if (!invokeNative) return;
  try {
    const count = await invokeNative("clipboard_copy", {
      source: source,
      selection: selection === undefined ? null : selection,
      job: snapshot ? snapshot.job : (data ? data.job : 0),
      revision: snapshot ? snapshot.revision : (data ? data.revision : 0),
      historyId: historyId === undefined ? null : String(historyId),
      messageIndex: typeof messageIndex === "number" && Number.isInteger(messageIndex) && messageIndex >= 0 ? messageIndex : null,
    });
    tell(count ? "Copied " + Number(count).toLocaleString() + " characters to the clipboard." : "No text selected. Clipboard unchanged.");
  } catch (error) {
    tell(messageOf(error));
    notice(messageOf(error), "error");
  }
}

function formatReplacementChecks(checks) {
  if (!checks || typeof checks !== "object") return "";
  return Object.entries(checks).map(function ([key, value]) {
    const label = key.replace(/[_-]+/g, " ").replace(/([a-z])([A-Z])/g, "$1 $2");
    const pretty = label.charAt(0).toUpperCase() + label.slice(1);
    const status = value === true ? "Pass" : value === false ? "Fail" : String(value);
    return pretty + ": " + status;
  }).join("\n");
}

/* ------------------------------------------------------------- navigation */

function activeViewId(target) {
  return target.settingsPage ? "settings." + target.settingsPage : target.view;
}

const VIEW_TITLES = {
  review: "Review",
  history: "History",
  settings: "Settings",
  chat: "Chat",
  about: "About & Diagnostics",
  welcome: "Welcome",
};

function focusReviewNeutral() {
  if (currentView !== "review") return false;
  const editor = byId("editor");
  const confirmDialog = byId("confirm-dialog");
  const setupDialog = byId("setup-dialog");
  const actions = byId("actions");
  if ((editor && editor.open) || (confirmDialog && confirmDialog.open) || (setupDialog && setupDialog.open)) return false;
  if (actions && actions.hidden === false) return false;
  const chatInput = byId("chat-input");
  if (chatInput && document.activeElement === chatInput) return false;
  const review = byId("review");
  if (!review || typeof review.focus !== "function") return false;
  try {
    // Moving focus here is bookkeeping, not keyboard navigation: the pane is a reading
    // surface, and letting the browser paint its focus ring around the whole document
    // reads as a yellow edge on the window. A real Tab into the pane still gets the
    // pane's own focus treatment.
    review.focus({ preventScroll: true, focusVisible: false });
  } catch {
    review.focus();
  }
  return true;
}

function showView(view, page, options) {
  const dispatch = !options || options.dispatch !== false;
  const target = view === "settings"
    ? { view: "settings", settingsPage: page || settingsPage || "general" }
    : { view: view, settingsPage: null };
  if (target.view !== "settings" || target.settingsPage !== "shortcuts") stopShortcutRecording();
  if (currentView === "history" && target.view !== "history") closeHistoryDetail();
  currentView = target.view;
  if (target.settingsPage) settingsPage = target.settingsPage;
  document.querySelectorAll(".view").forEach(function (section) {
    section.classList.toggle("active", section.id === "view-" + target.view);
  });
  if (target.view === "settings") selectSettingsPage(settingsPage);
  setText("app-view-label", VIEW_TITLES[target.view] || "Stet");
  setHidden("app-back", target.view === "review" || target.view === "welcome");
  setHidden("app-settings", target.view === "settings");
  if (target.view !== "review" && offscreenStale && data) {
    offscreenStale = false;
    renderOffscreen(data);
  }
  if (target.view === "review" && (!options || options.focus !== false)) focusReviewNeutral();
  if (dispatch && data) send("open_view", { view: activeViewId(target) }, { quiet: true });
}

function selectSettingsPage(page) {
  const model = navigationModel("settings", page);
  document.querySelectorAll(".setting-page").forEach(function (section) {
    section.classList.toggle("active", section.id === "settings-" + page);
  });
  document.querySelectorAll(".setting-link").forEach(function (link) {
    if (link.dataset.settings === page) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  });
  return model;
}

/* --------------------------------------------------------------- history */

async function openHistoryDetail(id) {
  historySelection.id = id;
  const accepted = await send("history_open", { id: id });
  if (!accepted && historySelection.id === id) {
    historySelection.id = null;
    if (data) renderHistory(data);
  }
}

function closeHistoryDetail(dispatch) {
  if (historySelection.id === null) return;
  historySelection.id = null;
  if (dispatch !== false) send("history_close", {});
}

/* ------------------------------------------------------------ confirm UI */

function askConfirm(title, text, acceptLabel, onAccept, onCancel) {
  const dialog = byId("confirm-dialog");
  if (!dialog) return;
  setText("confirm-title", title);
  setText("confirm-text", text);
  byId("confirm-accept").textContent = acceptLabel || "Confirm";
  dialog.returnValue = "";
  pendingConfirm = { onAccept: onAccept, onCancel: onCancel };
  dialog.showModal();
  byId("confirm-accept").focus();
}

function openSetupDialog() {
  const dialog = byId("setup-dialog");
  if (!dialog || dialog.open) return;
  if (byId("editor")?.open || byId("confirm-dialog")?.open) return;
  if (data) renderSetupDialog(data);
  dialog.returnValue = "";
  dialog.showModal();
  const focusTarget = (byId("setup-load") && !byId("setup-load").hidden && !byId("setup-load").disabled)
    ? byId("setup-load")
    : (byId("setup-backend-start") && byId("setup-backend-start").classList.contains("primary") && !byId("setup-backend-start").disabled)
      ? byId("setup-backend-start")
      : (byId("setup-model-start") && !byId("setup-model-start").disabled)
        ? byId("setup-model-start")
        : byId("setup-close");
  if (focusTarget && typeof focusTarget.focus === "function") focusTarget.focus();
}

function closeSetupDialog() {
  const dialog = byId("setup-dialog");
  if (dialog && dialog.open) dialog.close("dismiss");
}

/* ------------------------------------------------------------ the editor */

function openEditor(segment) {
  if (byId("editor").open) return;
  editorContext = {
    id: segment.id,
    job: data.job,
    revision: data.revision,
    returnFocus: document.activeElement,
    saving: false,
  };
  byId("replacement").value = segment.text;
  setText("editor-title", segment.id === null ? "Edit correction" : "Edit replacement");
  byId("editor-error").hidden = true;
  byId("editor").returnValue = "";
  byId("editor").showModal();
  byId("replacement").focus();
  byId("replacement").select();
}

/* -------------------------------------------------------------- the menu */

function closeMenu(focus) {
  const menu = byId("actions");
  if (!menu || menu.hidden) return;
  menu.hidden = true;
  if (focus !== false && menuContext && menuContext.returnFocus && menuContext.returnFocus.isConnected) {
    menuContext.returnFocus.focus();
  }
  menuContext = null;
}

function openMenu(target, x, y, focus) {
  const model = reviewModel(data);
  if (!model.actions.edit.available) return;
  const id = target.dataset.id ? Number(target.dataset.id) : null;
  const segment = id === null ? { original: data.original, text: data.corrected } : (Array.isArray(data.segments) ? data.segments : []).find(function (item) { return item && item.id === id; });
  if (!segment) return;
  menuContext = {
    id: id,
    job: data.job,
    revision: data.revision,
    returnFocus: target,
  };
  const menu = byId("actions");
  const protect = byId("protect-term");
  if (protect) protect.hidden = id === null || protectableTerm(segment.original) === null;
  menu.hidden = false;
  menu.style.left = Math.max(4, Math.min(x, window.innerWidth - menu.offsetWidth - 4)) + "px";
  menu.style.top = Math.max(4, Math.min(y, window.innerHeight - menu.offsetHeight - 4)) + "px";
  if (focus !== false) byId("keep").focus();
}

/* ------------------------------------------------------------- rendering */

function applyButton(model, id) {
  const button = byId(id);
  if (!button) return;
  button.hidden = !model.visible;
  button.disabled = !model.available;
  button.title = model.reason || "";
}

function streamPendingTail(state) {
  const segments = state && state.streamSegments;
  if (!Array.isArray(segments)) return "";
  let rendered = "";
  let pending = "";
  for (const segment of segments) {
    if (!segment) continue;
    if (segment.pending === true) pending = String(segment.text || "");
    else rendered += String(segment.text || "");
  }
  // The tail is only honest while the host's segments describe exactly the text on
  // screen; a newer stream event makes the previous tail stale, so it is not shown.
  return pending !== "" && rendered === String(state.stream || "") ? pending : "";
}

function renderReview(state) {
  const model = reviewModel(state, Date.now());
  const availability = availabilityModel(state);
  const cpuDegraded = !state.busy && availability.level === "ok" && hardwareCpuDegraded(state);
  const cpuNotice = cpuDegraded ? cpuDegradedReason(state) : "";
  // The app bar carries one fact: the measured phase while busy, otherwise the model. A full
  // reason sentence never fits here — it was cut to "Model error \u00b7 The selected server does
  // not sup..." — so the sentence stays on Models and this strip keeps the state word, with the
  // whole reason available on hover.
  setText("model-state-text", state.busy ? model.statusLine : (cpuDegraded ? "Ready (CPU)" : availability.text));
  if (byId("model-state")) byId("model-state").title = cpuNotice || availability.reason || "";
  const modelLamp = byId("model-lamp");
  if (modelLamp) modelLamp.className = "lamp lamp-" + (state.busy ? "info" : (cpuDegraded ? "warn" : availability.level));
  // The main screen names the model that will actually correct, not just whether one is up:
  // "ready" alone never told anyone which GGUF was in use.
  const modelName = modelFileName(state?.settings?.models?.correction?.path);
  const reviewLamp = byId("review-model-lamp");
  if (reviewLamp) reviewLamp.className = "lamp lamp-" + (state.busy ? "info" : (cpuDegraded ? "warn" : availability.level));
  setText("review-model-name", (modelName || "No model selected") + " \u00b7 " + (cpuDegraded ? "ready (CPU)" : availability.text.replace(/^Model /, "").toLowerCase()));
  if (byId("review-model")) byId("review-model").title = cpuNotice || "Which model is in use \u2014 open model settings";
  setText("document-label", model.documentLabel);

  setText("changes", model.headline);
  setText("chunk-note", [model.captureNote, model.chunkNote].filter(Boolean).join(" \u00b7 "));
  const recoveryActive = state.clipboardRecovery === true;
  const recoveryRestorable = state.clipboardRecoveryRestorable !== false;
  // When the inline clipboard-recovery bar is shown, it already states the unverified
  // recovery outcome once - avoid repeating the same sentence in the footer or below.
  const deliveryText = recoveryActive ? "" : model.delivery;
  setText("delivery", deliveryText);
  setHidden("delivery", deliveryText === "");
  setText("size", state.original ? [...String(state.original)].length.toLocaleString() + " characters" : "");
  // Keep the bottom strip strictly non-redundant: show it for local feedback, active work,
  // refusals, retry guidance, idle instructions, or non-recovery delivery outcomes, and hide
  // boilerplate once a normal complete review is already on screen.
  const local = localStatus && localStatus.serverStatus === state.status ? localStatus.text : "";
  const hostStatus = state.status || "";
  const reviewStatus = model.refusal
    ? (Number(state.job) === 0 ? model.refusal.reason : model.statusLine)
    : hostStatus;
  const hint = !state.busy && Number(state.job) === 0 && !model.refusal ? model.hint : "";
  const suppressBoilerplate = !local && !state.busy && !model.refusal && !state.retryArmed && (
    recoveryActive
    || (Number(state.job) !== 0 && state.corrected !== null && !state.delivery)
  );
  const statusText = suppressBoilerplate ? "" : (local || hint || reviewStatus);
  setText("status", statusText);
  setHidden("status", statusText === "");
  setHidden("native-state", state.nativeReady !== false);
  setText("native-state", state.nativeReady === false ? "Capture unavailable: " + (state.nativeError || "starting") : "");
  setHidden("status-bar", statusText === "" && state.nativeReady !== false);
  setHidden("diagnostic-error", !state.diagnosticError);
  setText("diagnostic-error", state.diagnosticError || "");
  setHidden("clipboard-recovery", !recoveryActive);
  setText("clipboard-recovery-text", recoveryRestorable
    ? "Paste unverified - clipboard held for recovery."
    : "Clipboard restore failed - keep current clipboard to clear this notice.");
  const clipboardRestore = byId("clipboard-restore");
  if (clipboardRestore) {
    clipboardRestore.hidden = !recoveryRestorable;
    clipboardRestore.disabled = state.busy === true || !recoveryRestorable;
  }
  const clipboardKeep = byId("clipboard-keep");
  if (clipboardKeep) clipboardKeep.disabled = state.busy === true;
  for (const button of document.querySelectorAll('#clipboard-recovery button')) {
    button.disabled = state.busy === true || (button === clipboardRestore && !recoveryRestorable);
  }

  applyButton(model.actions.replace, "replace");
  applyButton(model.actions.copyCorrected, "copy-all");
  applyButton(model.actions.copyOriginal, "copy-original");
  applyButton(model.actions.retry, "retry");
  applyButton(model.actions.undo, "undo");
  applyButton(model.actions.rerun, "rerun");
  applyButton(model.actions.discard, "discard");
  applyButton(model.actions.cancel, "cancel");
  applyButton(model.actions.ask, "ask-about-text");
  applyButton(model.actions.edit, "edit-correction");
  setHidden("replacement-checks", !state.delivery?.checks);
  setText("replacement-checks-text", state.delivery?.checks ? formatReplacementChecks(state.delivery.checks) : "");
  const keepAll = byId("keep-all");
  if (keepAll) keepAll.disabled = !model.actions.edit.available || model.changes === 0;

  // An empty review has nothing to explain; the first-run hint already says what to
  // do. A reason line belongs to a correction that exists and cannot be replaced.
  const reason = byId("action-reason");
  if (reason) {
    // The refusal banner already explains why nothing can be applied; a second
    // "Replace unavailable" line under it is noise, not information. A settled
    // delivery explains itself in the footer, so it suppresses the line too.
    const showReason = Number(state.job) !== 0 && !model.actions.replace.available && !model.refusal && !state.delivery;
    reason.hidden = !showReason;
    reason.textContent = showReason ? "Replace unavailable: " + model.actions.replace.reason : "";
  }

  const originalPanel = byId("original-panel");
  const toggle = byId("original-toggle");
  if (originalPanel && toggle) {
    const hasJob = Number(state.job) !== 0;
    toggle.hidden = !hasJob;
    if (!hasJob) originalPanel.hidden = true;
    toggle.setAttribute("aria-expanded", String(!originalPanel.hidden));
    toggle.textContent = originalPanel.hidden ? "Captured original" : "Hide captured original";
    if (originalPanel.textContent !== String(state.original || "")) originalPanel.textContent = state.original || "";
  }

  const documentNode = byId("review");
  // Centring is for a message in the paper, not for a document. Provisional streamed text
  // is the correction arriving; centring it put the reader's eye in the middle and then
  // snapped it left when the diff took over. A refused attempt is evidence text, so it is
  // laid out as a document too.
  documentNode.classList.toggle("is-placeholder",
    model.documentKind === "empty" || model.documentKind === "incomplete");
  documentNode.classList.toggle("is-evidence",
    model.documentKind === "rejected" || model.documentKind === "cancelled");
  if (model.documentKind === "diff") {
    lastStreamPreview = null;
    const identity = String(state.job) + ":" + String(state.revision);
    const segments = reviewSegments(state);
    if (renderedRevision !== identity) {
      closeMenu(false);
      const fragment = document.createDocumentFragment();
      for (const segment of segments) {
        if (segment.kind === "text") {
          fragment.append(document.createTextNode(segment.text));
          continue;
        }
        const span = el("span", segment.edited ? "change is-edited" : "change");
        span.dataset.id = String(segment.id);
        span.tabIndex = 0;
        span.setAttribute("role", "button");
        span.setAttribute("aria-haspopup", "menu");
        span.setAttribute("aria-label", segment.ariaLabel);
        const formatWsCue = function (s) { return s.replace(/ /g, "\u2423").replace(/\t/g, "\u21e5").replace(/\r?\n/g, "\u21b5"); };
        const removed = el("del", null, segment.original);
        const added = el("ins", null, segment.text);
        if (segment.original !== "" && /^\s+$/.test(segment.original)) removed.dataset.wsCue = formatWsCue(segment.original);
        if (segment.text !== "" && /^\s+$/.test(segment.text)) added.dataset.wsCue = formatWsCue(segment.text);
        span.append(removed, added);
        fragment.append(span);
      }
      documentNode.replaceChildren(fragment);
      renderedRevision = identity;
    } else {
      const changes = {};
      for (const segment of segments) if (segment.kind === "change") changes[segment.id] = segment;
      const formatWsCue = function (s) { return s.replace(/ /g, "\u2423").replace(/\t/g, "\u21e5").replace(/\r?\n/g, "\u21b5"); };
      documentNode.querySelectorAll(".change").forEach(function (span) {
        const segment = changes[Number(span.dataset.id)];
        if (!segment) return;
        if (span.getAttribute("aria-label") !== segment.ariaLabel) span.setAttribute("aria-label", segment.ariaLabel);
        if (span.classList.contains("is-edited") !== segment.edited) span.classList.toggle("is-edited", segment.edited);
        const added = span.querySelector("ins");
        const removed = span.querySelector("del");
        if (added) {
          if (added.textContent !== segment.text) added.textContent = segment.text;
          if (segment.text !== "" && /^\s+$/.test(segment.text)) added.dataset.wsCue = formatWsCue(segment.text);
          else delete added.dataset.wsCue;
        }
        if (removed) {
          if (removed.textContent !== segment.original) removed.textContent = segment.original;
          if (segment.original !== "" && /^\s+$/.test(segment.original)) removed.dataset.wsCue = formatWsCue(segment.original);
          else delete removed.dataset.wsCue;
        }
      });
    }
    setHidden("diff-key", false);
  } else if (model.documentKind === "streaming") {
    renderedRevision = null;
    const stream = String(state.stream || "");
    const pending = streamPendingTail(state);
    const waiting = stream === "" && pending === "";
    const held = waiting ? model.documentText : stream;
    const jobId = Number(state.job || 0);
    const revision = Number(state.revision || 0);
    // Provisional output carries no change ids and nothing to act on, so it is read
    // as plain text until the correction completes. Only the not-yet-regenerated
    // tail keeps a muted marker; there is no diff to key while text is still arriving.
    if (
      !lastStreamPreview
      || lastStreamPreview.job !== jobId
      || lastStreamPreview.revision !== revision
      || lastStreamPreview.held !== held
      || lastStreamPreview.pending !== pending
    ) {
      lastStreamPreview = { job: jobId, revision, held, pending };
      const fragment = document.createDocumentFragment();
      if (held !== "") fragment.append(document.createTextNode(held));
      if (pending !== "") fragment.append(el("span", "pending-source", pending));
      documentNode.replaceChildren(fragment);
    }
    setHidden("diff-key", true);
  } else if (model.documentKind === "rejected" || model.documentKind === "cancelled") {
    // A refused or cancelled attempt keeps the model's text on screen as evidence of
    // what was refused, clearly labelled and never merged into the diff. It is read as a
    // document: the compact banner above states the outcome, and this pane shows the
    // model's own words at reading size with one scrollbar, never a clipped strip.
    renderedRevision = null;
    lastStreamPreview = null;
    if (signature("refusal-pane", [state.job, state.revision, model.documentKind, model.documentPreview])) {
      const fragment = document.createDocumentFragment();
      if (model.documentPreview !== "") {
        const head = el("div", "pane-head");
        head.append(el("div", "pane-label", model.documentKind === "cancelled" ? "Model output before you cancelled" : "Model output that was refused"));
        // Refused output is not admitted, but it is still the model's work and the only copy
        // the owner has. Copying it is plain clipboard text, never a replacement authority.
        const copyProvisional = el("button", "btn compact", "Copy model output");
        copyProvisional.type = "button";
        copyProvisional.id = "copy-provisional";
        copyProvisional.dataset.action = "copy-provisional";
        head.append(copyProvisional);
        fragment.append(head);
        fragment.append(el("div", "rejected-preview", model.documentPreview));
      } else if (model.documentText !== "") {
        fragment.append(el("p", "pane-note", model.documentText));
      }
      documentNode.replaceChildren(fragment);
    }
    setHidden("diff-key", true);
  } else {
    renderedRevision = null;
    lastStreamPreview = null;
    const missing = model.documentKind === "empty" && setupMissing(state).missing;
    if (missing) {
      if (signature("review-empty-missing", [true])) {
        const fragment = document.createDocumentFragment();
        fragment.append(el("p", "pane-note", "No local model is set up yet. Download the local server and StetLM 1.7B to start correcting text."));
        const button = el("button", "btn compact primary pane-action", "Set up local model");
        button.type = "button";
        button.dataset.action = "open-setup";
        fragment.append(button);
        documentNode.replaceChildren(fragment);
      }
    } else {
      signatures["review-empty-missing"] = "";
      if (documentNode.textContent !== model.documentText) documentNode.textContent = model.documentText;
    }
    setHidden("diff-key", true);
  }
  renderRefusal(model);
  renderReviewControls(state);
}

// The refusal block states the outcome and available recovery paths.
function renderRefusal(model) {
  const panel = byId("review-refusal");
  if (!panel) return;
  const refusal = model.refusal;
  panel.hidden = !refusal;
  if (!refusal) {
    setText("review-refusal-reason", "");
    return;
  }
  panel.classList.toggle("is-cancelled", refusal.kind === "cancelled");
  setText("review-refusal-title", "Nothing was applied");
  setText("review-refusal-reason", refusal.reason);
  // Rerun, Copy original and Discard live once, in the footer. The banner carries only
  // the recovery path the footer does not have, so the same three buttons never appear
  // twice on one screen.
  const line = byId("review-refusal-lines");
  if (line) {
    line.hidden = !model.actions.correctEachLine.visible;
    line.disabled = !model.actions.correctEachLine.available;
    line.title = model.actions.correctEachLine.reason;
  }
  setHidden("review-line-note", !model.actions.correctEachLine.visible);
}

function canSwitchTemplateWhileBusy(state) {
  if (!state || state.busy !== true || state.chat?.busy === true) return false;
  if (Number(state.job) === 0 || (state.delivery !== null && state.delivery !== undefined)) return false;
  if (state.availability !== "Ready") return false;
  if (!state.original) return false;
  return !isLoadPhase(state.operationPhase)
    && state.operationPhase === "Correcting"
    && ["capture", "retry_capture", "rerun", "correct_each_line", "load_on_capture"].includes(state.operationName);
}

function renderReviewControls(state) {
  // A proof on screen owns its own strength and template: the controls must describe
  // what produced this correction, not the default saved for the next capture.
  const hasProof = Number(state.job) !== 0;
  const controlsLocked = state.busy === true || state.chat?.busy === true || (hasProof && state.delivery !== null && state.delivery !== undefined);
  const templateSwitchWhileBusy = canSwitchTemplateWhileBusy(state);
  const templatesLocked = controlsLocked && !templateSwitchWhileBusy;
  const capturedStrength = hasProof && typeof state.capturedStrength === "string" ? state.capturedStrength : null;
  const proofTemplate = hasProof ? (typeof state.capturedTemplate === "string" ? state.capturedTemplate : null) : undefined;
  const applied = proofTemplate ? templateRows(state).find(function (row) {return row.id === proofTemplate;})
    : ((state.surfaces?.tasks || []).find(function (row) {return row.id === state.capturedTask;}) || strengthRows(state).find(function (row) {return row.id === capturedStrength;}));
  setText("applied-instructions", hasProof && applied ? "Using: " + applied.name : "");
  const strengths = strengthRows(state).map(function (row) {
    return capturedStrength === null ? row : Object.assign({}, row, { selected: row.id === capturedStrength });
  });
  const strength = byId("strength-select");
  if (strength) {
    strength.setAttribute("aria-label", capturedStrength === null
      ? "Correction strength for the next capture"
      : "Correction strength for this correction; changing it reruns the correction");
    const rows = strengths.map(function (row) { return { id: row.id, name: row.name + (row.selected ? " \u00b7 selected" : "") }; });
    if (signature("strength-options", rows)) {
      strength.replaceChildren();
      for (const row of strengths) {
        const option = new Option(row.name + (row.available ? "" : " (unavailable)"), row.id, false, row.selected);
        option.disabled = !row.available;
        strength.append(option);
      }
      if (strengths.length === 0) strength.append(new Option("Host reports no strengths", "", true, true));
    }
    const selected = strengths.find(function (row) { return row.selected; });
    if (selected) strength.value = selected.id;
    strength.disabled = strengths.length === 0 || controlsLocked;
  }

  const unavailable = unavailableSurfaces(state);
  const unavailableLine = byId("surface-unavailable");
  if (unavailableLine) {
    const text = unavailable.map(function (item) {
      return item.name + " (" + item.kind + ") — " + item.reason;
    }).join("; ");
    const label = text ? "Unavailable: " + text : "";
    if (unavailableLine.textContent !== label) unavailableLine.textContent = label;
    unavailableLine.hidden = label === "";
  }

  const templates = templateRows(state).map(function (row) {
    return proofTemplate === undefined ? row : Object.assign({}, row, { selected: row.id === proofTemplate });
  });
  if (signature("templates", [templatesLocked, templateSwitchWhileBusy, templates.map(function (row) { return [row.id, row.name, row.selected]; })])) {
    const holder = byId("template-chips");
    if (holder) {
      holder.replaceChildren();
      for (const row of templates) {
        const chip = el("button", "template-chip" + (row.selected ? " selected" : ""), row.name);
        chip.type = "button";
        chip.dataset.action = "apply-template";
        chip.dataset.id = row.id;
        chip.disabled = !row.available || templatesLocked;
        chip.title = !row.available
          ? "Unavailable: " + (row.reason || "the host reports this template cannot run")
          : (templateSwitchWhileBusy ? "Stop current correction and apply this template to the captured original" : "");
        chip.setAttribute("aria-pressed", String(row.selected));
        holder.append(chip);
      }
      if (templates.length === 0) holder.append(el("span", "helper", "The host reports no templates."));
    }
  }
}

function renderHistory(state) {
  const model = historyModel(state, { selectedId: historySelection.id, query: historySelection.query });
  ensureChecked(byId("history-enabled"), model.enabled);
  setText("history-total", model.summary);
  const filteredLabel = historySelection.query.trim() !== "" ? model.entries.length + " shown" : "";
  setText("history-summary", filteredLabel);
  setHidden("history-summary", filteredLabel === "");
  setText("history-consent-text", model.consentText);
  setText("history-disable-note", model.disableNote);
  setText("history-note", model.undoAuthorityNote);
  const clear = byId("history-clear");
  if (clear) {
    clear.disabled = !model.canClear;
    clear.title = model.canClear ? model.clearNote : "No records to clear.";
  }
  if (byId("history-search") && document.activeElement !== byId("history-search") && byId("history-search").value !== historySelection.query) {
    byId("history-search").value = historySelection.query;
  }

  const structureSignature = model.entries.map(function (row) {
    return [row.id, row.timestamp, row.meta, row.preview];
  });
  const list = byId("history-list");
  if (list && signature("history-rows", structureSignature)) {
    const focusedId = document.activeElement && document.activeElement.dataset && list.contains(document.activeElement)
      ? document.activeElement.dataset.historyId
      : null;
    let refocusButton = null;
    list.replaceChildren();
    if (model.entries.length === 0) {
      const empty = el("div", "empty");
      empty.append(el("h3", null, model.emptyTitle), el("p", null, model.emptyReason));
      list.append(empty);
    }
    for (const row of model.entries) {
      const button = el("button", "history-row");
      button.type = "button";
      button.dataset.historyId = row.id;
      button.setAttribute("aria-current", String(row.selected));
      button.append(el("span", "rule-label", row.timestamp));
      const snippet = el("span", "snippet", row.preview || "(no preview stored)");
      snippet.dir = "auto";
      button.append(snippet);
      button.append(el("span", "meta", row.meta));
      if (focusedId && row.id === focusedId) refocusButton = button;
      list.append(button);
    }
    if (refocusButton) refocusButton.focus({ preventScroll: true });
  } else if (list) {
    const selectedById = new Map(model.entries.map(function (row) { return [String(row.id), row.selected]; }));
    for (const child of list.children) {
      if (!child || !child.dataset || !child.dataset.historyId) continue;
      const selected = String(Boolean(selectedById.get(child.dataset.historyId)));
      if (child.getAttribute("aria-current") !== selected) child.setAttribute("aria-current", selected);
    }
  }

  const detailSignature = JSON.stringify([model.detail, model.pendingDetail, model.detailNote, model.detailEmpty, model.entries.length, model.count]);
  if (signature("history-detail", detailSignature)) {
    const holder = byId("history-detail");
    holder.replaceChildren();
    if (model.detail) {
      holder.append(el("h2", null, model.detail.timestamp));
      const detailMeta = [model.detail.taskName];
      if (model.detail.strengthName !== "-") detailMeta.push(model.detail.strengthName);
      detailMeta.push(model.detail.deliveryText);
      if (model.detail.undone) detailMeta.push("undone");
      holder.append(el("p", "meta", detailMeta.join(" \u00b7 ")));
      const actions = el("div", "btn-row");
      const copyOriginal = el("button", "btn compact", "Copy original");
      copyOriginal.type = "button";
      copyOriginal.dataset.historyCopy = "original";
      copyOriginal.disabled = !model.detail.canCopyOriginal;
      copyOriginal.title = model.detail.copyReason;
      const copyCorrected = el("button", "btn compact", "Copy corrected");
      copyCorrected.type = "button";
      copyCorrected.dataset.historyCopy = "corrected";
      copyCorrected.disabled = !model.detail.canCopyCorrected;
      copyCorrected.title = model.detail.copyReason;
      actions.append(copyOriginal, copyCorrected);
      holder.append(actions);
      const documentBox = el("div", "history-document");
      documentBox.dir = "auto";
      documentBox.append(el("div", "rule-label", "Original"));
      documentBox.append(el("div", null, model.detail.original || "(the host returned no original text)"));
      documentBox.append(el("div", "rule-label", "Corrected"));
      documentBox.append(el("div", null, model.detail.corrected || "(the host returned no corrected text)"));
      holder.append(documentBox);
      holder.append(el("p", "helper", model.detail.note));
      holder.append(el("p", "helper", model.detail.undoText));
    } else if (model.pendingDetail) {
      holder.append(el("h2", null, "Loading stored text\u2026"));
      holder.append(el("p", "meta", model.detailNote));
    } else {
      holder.append(el("div", "empty"));
      holder.lastChild.append(el("h3", null, model.entries.length || model.count > 0 ? "Choose an entry" : "No entry open"));
      holder.lastChild.append(el("p", null, model.detailEmpty));
    }
  }
}

// Long prompt bodies are clamped to two lines with an explicit disclosure; the
// built-in badge and the selected state stay on the first line.
function descriptionRow(row) {
  const detail = el("div", "row-detail");
  // The refusal reason comes first so it stays visible at the shipped window
  // size; the full host text stays in the tooltip and Review's unavailable line.
  if (!row.available) {
    const full = row.reason || "the host reports this entry cannot run";
    const unavailable = el("span", "row-unavailable", "Unavailable: " + (row.reasonShort || full));
    unavailable.title = full;
    unavailable.setAttribute("aria-label", "Unavailable: " + full);
    detail.append(unavailable);
  }
  const text = row.taskName && row.taskName !== "Unknown task"
    ? row.taskName + " \u00b7 " + (row.instructions || "(no instructions published)")
    : (row.instructions || "(no instructions published)");
  const clamped = text.length > 90;
  detail.append(el("span", "row-desc" + (clamped ? " clamped" : ""), text));
  return { detail: detail, clamped: clamped };
}

function buildSampling(containerId, scope, noteId) {
  const container = byId(containerId);
  if (!container || !data) return;
  const note = samplingNote(data, scope);
  setText(noteId, note);
  setHidden(noteId, note === "");
  if (container.dataset.built === "1") return;
  container.dataset.built = "1";
  for (const row of samplingRows(data, scope)) {
    const label = el("label", "param");
    label.append(el("small", null, row.label));
    const input = el("input", "field");
    input.type = "number";
    input.step = "any";
    input.placeholder = "Model default";
    input.dataset.samplingScope = scope;
    input.dataset.samplingKey = row.key;
    label.append(input);
    // Kept in the DOM so a later completed run can reveal the measured value;
    // hidden while the group note already says no run has measured anything.
    const effective = el("small", null, row.effectiveText);
    effective.dataset.effective = "1";
    effective.hidden = note !== "";
    label.append(effective);
    container.append(label);
  }
}

function buildHardware(containerId = "hardware-fields") {
  const container = byId(containerId);
  if (!container || container.dataset.built === "1" || !data) return;
  container.dataset.built = "1";
  // No device control: Stet asks the server for a GPU and falls back to CPU, so the
  // shared device is not a user-facing choice. The launch and observed facts stay
  // visible in the backend-device line and the measured-state disclosure.
  for (const row of hardwareRows(data)) {
    const label = el("label", "param");
    label.append(el("small", null, row.label));
    let input;
    if (row.key === "flash_attn") {
      input = el("select", "field");
      for (const value of ["auto", "on", "off"]) {
        const option = new Option(value, value);
        input.append(option);
      }
    } else {
      input = el("input", "field");
      input.type = "number";
      input.step = "1";
      if (row.key === "gpu_layers") input.placeholder = "Auto";
    }
    input.dataset.hardwareKey = row.key;
    label.append(input);
    if (row.note) label.append(el("small", null, row.note));
    container.append(label);
  }
}

function renderReadonly(containerId, prefixes) {
  const container = byId(containerId);
  if (!container) return;
  const rows = readonlyRows(data).filter(function (row) {
    return prefixes.some(function (prefix) { return row.path.indexOf(prefix) === 0; });
  });
  const split = splitReadonly(rows);
  const signatureValue = [rows.length, split.present.map(function (row) { return [row.path, row.value]; }), split.absent.map(function (row) { return row.path; })];
  if (!signature("readonly-" + containerId, signatureValue)) return;
  container.replaceChildren();
  if (rows.length === 0) {
    container.append(el("p", "helper", "The host published no read-only settings in this group."));
    return;
  }
  const groups = new Map();
  for (const row of split.present) {
    if (!groups.has(row.group)) groups.set(row.group, []);
    groups.get(row.group).push(row);
  }
  groups.forEach(function (groupRows, group) {
    const block = el("div", "readonly-group");
    block.append(el("p", "rule-label", group));
    for (const row of groupRows) {
      const line = el("div", "readonly-row");
      line.append(el("span", null, row.label));
      line.append(el("span", "value", row.value === null ? "(not in the document)" : String(row.value)));
      line.append(el("span", "reason", row.reason));
      block.append(line);
    }
    container.append(block);
  });
  if (split.absent.length > 0) {
    const disclosure = el("details", "readonly-absent");
    disclosure.append(el("summary", null, split.absent.length + " preserved " + (split.absent.length === 1 ? "key is" : "keys are") + " absent from this document (not an error)"));
    const list = el("ul", "readonly-absent-list");
    for (const row of split.absent) list.append(el("li", null, row.path));
    disclosure.append(list);
    container.append(disclosure);
  }
}

function renderSettings(state) {
  const pages = navigationModel(currentView, settingsPage);
  document.querySelectorAll(".setting-link").forEach(function (link) {
    const page = pages.settingsPages.find(function (entry) { return entry.id === link.dataset.settings; });
    if (page && page.selected) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  });

  const general = generalModel(state);
  const showWelcome = byId("general-show-welcome");
  if (showWelcome) {
    ensureChecked(showWelcome, general.showWelcome);
    showWelcome.disabled = !isSettable(state, "general.show_welcome");
    showWelcome.title = showWelcome.disabled ? "The host has not published general.show_welcome as settable." : "";
  }
  const generalAutoload = byId("general-autoload-model");
  if (generalAutoload) {
    const correctionLifecycle = lifecycleModel(state, "correction");
    ensureChecked(generalAutoload, correctionLifecycle.autoload);
    generalAutoload.disabled = state.busy === true || !correctionLifecycle.autoloadSettable;
    generalAutoload.title = generalAutoload.disabled
      ? (state.busy === true ? "Wait for the current operation to finish." : "The host has not published this setting as settable.")
      : "";
  }
  const startup = byId("general-startup");
  if (startup) {
    ensureChecked(startup, general.startupChecked);
    startup.disabled = !general.startupSettable;
    startup.title = general.startupReason;
  }
  setText("general-startup-status", general.startupReason);
  // macOS registers a per-user LaunchAgent; use the platform's login-item wording.
  if (stateIsMac(state)) {
    const startupLabel = byId("general-startup-label");
    if (startupLabel) startupLabel.textContent = "Start Stet at login";
  }
  const startupReplace = byId("general-startup-replace");
  if (startupReplace) {
    startupReplace.hidden = !general.startupCanReplace;
    startupReplace.disabled = !general.startupCanReplace;
  }
  setText("general-history-summary", general.historySummary);

  const rows = shortcutRows(state);
  if (signature("shortcut-rows", rows.map(function (row) { return [row.id, row.binding, row.modeLabel, row.taskName, row.conflict]; }))) {
    const container = byId("shortcut-rows");
    container.replaceChildren();
    for (const row of rows) {
      const line = el("div", "shortcut-row");
      line.append(el("strong", null, row.binding || "(unset)"));
      line.append(el("span", null, row.modeLabel));
      const kind = row.taskKind === "strength" ? " \u00b7 custom strength" : (row.taskKind === "template" ? " \u00b7 custom template" : "");
      line.append(el("span", null, row.taskName + kind));
      const actions = el("div", "btn-row");
      const edit = el("button", "btn compact", "Edit");
      edit.type = "button";
      edit.dataset.action = "shortcut-edit";
      edit.dataset.id = row.id;
      // Built-in bindings are part of the product and can only be re-bound; an owner-added
      // one can be removed outright.
      const custom = /^custom-\d+$/.test(row.id || "");
      const secondary = el("button", "btn compact", custom ? "Remove" : "Reset");
      secondary.type = "button";
      secondary.dataset.action = custom ? "shortcut-remove" : "shortcut-reset";
      secondary.dataset.id = row.id;
      actions.append(edit, secondary);
      line.append(actions);
      // A saved binding that the OS will not give Stet is inactive, not unapplied: the row
      // keeps the key the owner chose and the retry loop keeps asking for it.
      if (row.conflict) line.append(el("p", "conflict", "Inactive: " + row.conflict + "."));
      if (row.taskReason) line.append(el("p", "conflict", "Unavailable: " + row.taskReason));
      container.append(line);
    }
  }
  const conflicts = rows.filter(function (row) { return row.conflict; });
  // Each inactive row already names its own reason; repeating the list here only added noise.
  setHidden("shortcuts-mac-fn-note", !stateIsMac(state));
  setHidden("shortcuts-mac-permission-note", !stateIsMac(state));
  setHidden("shortcut-conflict", true);
  setText("shortcut-conflict", "");

  if (signature("strength-rows", strengthRows(state))) {
    const container = byId("strength-list");
    container.replaceChildren();
    for (const row of strengthRows(state)) {
      const item = el("div", "row-item" + (row.selected ? " selected" : ""));
      const name = el("div", "row-name-line");
      name.append(el("span", "row-name", row.name));
      if (row.builtin) name.append(el("span", "row-tag", "built-in"));
      if (row.builtin && ((row.defaultName !== null && row.name !== row.defaultName) || (row.defaultInstructions !== null && row.instructions !== row.defaultInstructions))) name.append(el("span", "row-tag", "edited"));
      if (row.selected) name.append(el("span", "row-tag", "selected"));
      const described = descriptionRow(row);
      const detail = described.detail;
      const actions = el("div", "btn-row");
      if (described.clamped) {
        const more = el("button", "btn compact", "View instructions");
        more.type = "button";
        more.dataset.rowToggle = "1";
        more.setAttribute("aria-expanded", "false");
        actions.append(more);
      }
      const select = el("button", "btn compact", row.selected ? "Selected" : "Use");
      select.type = "button";
      select.dataset.action = "strength-select";
      select.dataset.id = row.id;
      select.disabled = row.selected || !row.available;
      select.title = row.selected ? "This strength is already selected." : (row.available ? "" : (row.reason || "This strength is unavailable."));
      actions.append(select);
      const edit = el("button", "btn compact", "Edit");
      edit.type = "button";
      edit.dataset.action = "strength-edit";
      edit.dataset.id = row.id;
      actions.append(edit);
      item.append(name, detail, actions);
      container.append(item);
    }
  }

  if (signature("template-rows", templateRows(state))) {
    const container = byId("template-list");
    container.replaceChildren();
    for (const row of templateRows(state)) {
      const item = el("div", "row-item" + (row.selected ? " selected" : ""));
      const name = el("div", "row-name-line");
      name.append(el("span", "row-name", row.name));
      if (row.builtin) name.append(el("span", "row-tag", "built-in"));
      if (row.builtin && ((row.defaultName !== null && row.name !== row.defaultName) || (row.defaultInstructions !== null && row.instructions !== row.defaultInstructions))) name.append(el("span", "row-tag", "edited"));
      if (row.selected) name.append(el("span", "row-tag", "selected"));
      const described = descriptionRow(row);
      const detail = described.detail;
      const actions = el("div", "btn-row");
      if (described.clamped) {
        const more = el("button", "btn compact", "View instructions");
        more.type = "button";
        more.dataset.rowToggle = "1";
        more.setAttribute("aria-expanded", "false");
        actions.append(more);
      }
      const select = el("button", "btn compact", row.selected ? "Selected" : "Use");
      select.type = "button";
      select.dataset.action = "template-select";
      select.dataset.id = row.id;
      select.disabled = row.selected || !row.available;
      select.title = row.selected ? "This template is already selected." : (row.available ? "" : (row.reason || "This template is unavailable."));
      actions.append(select);
      if (row.editable) {
        const edit = el("button", "btn compact", "Edit");
        edit.type = "button";
        edit.dataset.action = "template-edit";
        edit.dataset.id = row.id;
        actions.append(edit);
      }
      item.append(name, detail, actions);
      container.append(item);
    }
  }

  const terms = protectedTerms(state);
  if (signature("terms", terms)) {
    const list = byId("term-list");
    list.replaceChildren();
    for (const term of terms) {
      const item = el("li");
      item.append(el("span", null, term));
      const remove = el("button", "btn compact", "Remove " + term);
      remove.type = "button";
      remove.dataset.action = "protected-term-remove";
      remove.dataset.term = term;
      remove.textContent = "\u00d7";
      remove.setAttribute("aria-label", "Remove protected term " + term);
      item.append(remove);
      list.append(item);
    }
    if (terms.length === 0) list.append(el("li", "helper", "No protected terms. Stet may change any word."));
  }

  ensureValue(byId("additional-instructions"), additionalInstructions(state));

  buildSampling("sampling-writing", "writing", "sampling-writing-note");
  buildSampling("sampling-chat", "chat", "sampling-chat-note");
  for (const input of document.querySelectorAll("[data-sampling-key]")) {
    const scope = input.dataset.samplingScope === "chat" ? "chat" : "writing";
    const row = samplingRows(state, scope).find(function (entry) { return entry.key === input.dataset.samplingKey; });
    if (!row) continue;
    ensureValue(input, row.value === null ? "" : String(row.value));
    input.disabled = !isSettable(state, scope + ".sampling." + row.key) && !isSettable(state, scope + ".sampling");
    input.title = input.disabled ? "This value cannot be changed here." : (row.measured ? "Requested vs last sent." : "Not sent yet.");
    const effective = input.parentElement ? input.parentElement.querySelector("[data-effective]") : null;
    if (effective) {
      effective.textContent = row.effectiveText;
      effective.hidden = samplingNote(state, scope) !== "";
    }
  }

  const paths = modelPaths(state);
  ensureValue(byId("model-server"), paths.server);
  ensureValue(byId("model-path"), paths.model);
  ensureTitle(byId("model-server"), paths.server);
  ensureTitle(byId("model-path"), paths.model);
  setText("model-server-state", paths.server ? (paths.serverUnavailable ? "The stored server path does not exist." : "Server path stored.") : "No server selected.");
  // The path field truncates at the window width, which is why "which model is this?" was
  // unanswerable from this page. Name the file and say whether it is on disk; the model's
  // state is the badge's job, and folding it in here produced "Selected X · error · the
  // file exists" — three facts on one line that contradicted each other.
  const selectedName = modelFileName(paths.model);
  setText("model-path-state", paths.model
    ? (paths.modelUnavailable
      ? "Selected " + selectedName + " — the file does not exist."
      : "Selected " + selectedName + (state.busy ? "" : " · the file exists"))
    : "No model selected.");
  // The host publishes operationPhase and operationStartedAt; the status line adds measured
  // elapsed time so a slow load reads as progress instead of a silent window. modelNotices
  // keeps one copy of a failure: the alert line states it, the badge keeps the state word.
  const notices = modelNotices(state, Date.now());
  const availability = notices.availability;
  const cpuDegraded = availability.level === "ok" && Boolean(notices.cpuWarning);
  const lamp = byId("model-availability-lamp");
  if (lamp) lamp.className = "lamp lamp-" + (cpuDegraded ? "warn" : availability.level);
  setText("model-availability-text", cpuDegraded ? "Ready (CPU)" : availability.text);
  setText("model-availability-reason", notices.badgeReason ? "\u00b7 " + notices.badgeReason : "");
  setText("model-operation-status", notices.status);
  setHidden("model-operation-status", notices.status === "");
  const failureMessage = notices.failure || notices.cpuWarning || "";
  setHidden("model-operation-failure", !failureMessage);
  setText("model-operation-failure", failureMessage);
  setHidden("model-operation-cancel", !notices.cancellable);
  if (byId("model-operation-cancel")) byId("model-operation-cancel").disabled = !notices.cancellable || state.cancelled === true;
  renderDownloads(state);
  const controls = modelControlState(state);
  for (const [action, key] of Object.entries(MODEL_CONTROL_ACTIONS)) {
    const control = document.querySelector('[data-action="' + action + '"]');
    if (!control) continue;
    control.disabled = !controls[key].enabled;
    control.title = controls[key].reason;
  }
  // One model switcher: the model in use plus every recent model the host knows about.
  // Picking a row is the same verified path as a file pick (the host checks the file),
  // so a single click switches models without a separate "recent models" menu.
  const activeSelect = byId("model-active-select");
  if (activeSelect) {
    const current = paths.model;
    const rows = [];
    if (current !== "") rows.push({ path: current, name: modelFileName(current), unavailable: paths.modelUnavailable, current: true, loaded: availability.level === "ok" });
    for (const recent of paths.recents) {
      if (recent.path === current || recent.path === "") continue;
      rows.push({ path: recent.path, name: modelFileName(recent.path), unavailable: recent.unavailable, current: false });
    }
    if (signature("active-model", rows)) {
      activeSelect.replaceChildren();
      // With a model in use the control shows that model, not the placeholder: the placeholder
      // is only selected when there is nothing to show.
      activeSelect.append(new Option(rows.length ? "Choose a model\u2026" : "No models yet \u2014 choose a GGUF file", "", rows.length === 0, rows.length === 0));
      for (const row of rows) {
        const label = row.loaded ? " \u00b7 in use" : row.current ? " \u00b7 selected" : "";
        const option = new Option(row.name + label + (row.unavailable ? " \u00b7 missing" : ""), row.path);
        option.title = row.path;
        option.selected = row.current;
        option.disabled = row.unavailable || row.current;
        activeSelect.append(option);
      }
    }
    const switchable = rows.filter(function (row) { return !row.unavailable && !row.current; }).length;
    // The placeholder is an action, not a dead row: it must keep reading as the current
    // model after a cancelled pick, without fighting keyboard navigation while focused.
    if (current !== "" && document.activeElement !== activeSelect) activeSelect.value = current;
    setText("model-active-note", switchable === 0
      ? "No other model is known yet. Choose a GGUF file below, or download one at the bottom of this page."
      : "Switching here changes the model your next correction loads.");
  }
  setText("backend-preference", paths.preference.text);
  buildHardware();
  buildHardware("chat-hardware-fields");
  // A selected file applies to the next launch. An admitted correction locks launch settings.
  const pathsLocked = state.busy === true || state.chat?.busy === true || ["Ready", "Loading", "Stopping"].includes(state.availability);
  const pathsLockReason = state.busy === true || state.chat?.busy === true
    ? "Wait for the current operation to finish."
    : pathsLocked ? "Unload the model before changing files." : "";
  const hardwareLocked = pathsLocked || hasAdmittedReview(state);
  for (const id of ["model-server", "model-path", "model-active-select"]) {
    const field = byId(id);
    if (field) field.disabled = pathsLocked || (id === "model-active-select" && activeSelect && activeSelect.children.length <= 1);
  }
  for (const action of ["choose-server", "choose-model", "paths-save"]) {
    const button = document.querySelector('[data-action="' + action + '"]');
    if (button) {button.disabled = pathsLocked; button.title = pathsLockReason;}
  }
  updatePathsDirty(state);
  const device = backendDeviceModel(state);
  // The device is automatic; the three distinct states (saved request, launch flags,
  // server report) stay stated rather than presented as a choice.
  setText("backend-device-state", device.note + " " + device.launchedText + " " + device.observedText);
  for (const input of document.querySelectorAll("[data-hardware-key]")) {
    const row = hardwareRows(state).find(function (entry) { return entry.key === input.dataset.hardwareKey; });
    if (!row) continue;
    ensureValue(input, hardwareDisplayValue(row.key, row.value));
    const locked = hardwareLocked;
    input.disabled = locked || !isSettable(state, "models.shared_hardware." + row.key);
    input.title = locked ? "Close the open review and unload the model before changing launch preferences."
      : input.disabled ? "This value cannot be changed here." : (row.note || "Requested value only.");
  }

  // Lifecycle leaves are stored settings, not model-control actions. They stay editable while
  // a model is loaded; only a running operation holds them so a policy cannot change beneath it.
  const correctionLifecycle = lifecycleModel(state, "correction");
  const correctionLocked = state.busy === true;
  const lifecycleTitle = (locked) => locked
    ? "Wait for the current operation to finish."
    : "The host has not published this setting as settable.";
  for (const input of document.querySelectorAll("[data-setting-radio='models.correction.autoload']")) {
    input.checked = input.value === (correctionLifecycle.autoload ? "startup" : "first");
    input.disabled = correctionLocked || !correctionLifecycle.autoloadSettable;
    input.title = input.disabled ? lifecycleTitle(correctionLocked) : "";
  }
  const keepCorrection = byId("correction-keep-loaded");
  if (keepCorrection) {
    ensureChecked(keepCorrection, correctionLifecycle.keepLoaded);
    keepCorrection.disabled = correctionLocked || !correctionLifecycle.keepSettable;
    keepCorrection.title = keepCorrection.disabled ? lifecycleTitle(correctionLocked) : "";
  }
  const keepBtn = byId("model-keep-loaded-btn");
  if (keepBtn) {
    keepBtn.textContent = correctionLifecycle.keepLoaded ? "Keep loaded: On" : "Keep loaded: Off";
    keepBtn.setAttribute("aria-pressed", correctionLifecycle.keepLoaded ? "true" : "false");
    keepBtn.disabled = correctionLocked || !correctionLifecycle.keepSettable;
    keepBtn.title = keepBtn.disabled
      ? lifecycleTitle(correctionLocked)
      : (correctionLifecycle.keepLoaded ? "Auto-release is off; click to enable idle unload." : "Auto-release is on; click to keep the model loaded.");
  }
  const idleCorrection = byId("correction-idle");
  if (idleCorrection) {
    ensureValue(idleCorrection, String(correctionLifecycle.idleSeconds));
    idleCorrection.disabled = correctionLocked || !correctionLifecycle.idleSettable || correctionLifecycle.keepLoaded;
    idleCorrection.title = correctionLocked || !correctionLifecycle.idleSettable
      ? lifecycleTitle(correctionLocked)
      : (correctionLifecycle.keepLoaded ? "Auto-release is disabled while Keep loaded is on." : "");
  }
  setText("correction-idle-note", correctionLifecycle.keepLoaded
    ? "Auto-release is off — the model stays loaded until you click Unload or quit Stet."
    : "Releases the model after this idle period when no review is open. Manual Unload always stops it.");

  const chatSettings = chatSettingsModel(state);
  const modeSelect = byId("chat-settings-mode");
  if (modeSelect) {
    modeSelect.value = chatSettings.conversation ? "conversation" : "single";
    modeSelect.disabled = !chatSettings.canChangeMode;
  }
  ensureValue(byId("chat-settings-model"), chatSettings.modelPath || "");
  ensureTitle(byId("chat-settings-model"), chatSettings.modelPath || "");
  setText("chat-settings-model-state", chatSettings.modelText);
  setText("chat-settings-state", chatSettings.available ? "Chat is available. " + chatSettings.modeLabel : (chatSettings.disabledReason || "Chat is unavailable."));
  setHidden("chat-lifecycle", !chatSettings.separate);
  const chatLifecycle = lifecycleModel(state, "chat");
  const chatLocked = state.busy === true || state.chat?.busy === true;
  const keepChat = byId("chat-keep-loaded");
  if (keepChat) {
    ensureChecked(keepChat, chatLifecycle.keepLoaded);
    keepChat.disabled = chatLocked || !chatLifecycle.keepSettable;
    keepChat.title = keepChat.disabled
      ? (chatLocked ? "Wait for the current chat turn to finish." : "The host has not published this setting as settable.")
      : "";
  }
  const idleChat = byId("chat-idle");
  if (idleChat) {
    ensureValue(idleChat, String(chatLifecycle.idleSeconds));
    idleChat.disabled = chatLocked || !chatLifecycle.idleSettable || chatLifecycle.keepLoaded;
    idleChat.title = chatLocked || !chatLifecycle.idleSettable
      ? (chatLocked ? "Wait for the current chat turn to finish." : "The host has not published this setting as settable.")
      : (chatLifecycle.keepLoaded ? "Auto-release is disabled while Keep the chat model loaded is checked." : "");
  }

  renderReadonly("readonly-writing", ["writing.", "inference."]);
  renderReadonly("readonly-models", ["models."]);
  renderReadonly("readonly-chat-model", ["models.shared_hardware.", "models.chat.hardware_overrides", "inference."]);
  for (const id of ["model-runtime", "chat-runtime"]) {
    const launched = id === "chat-runtime" && state.hardware?.chat ? state.hardware.chat : state.hardware;
    const detail = launched ? JSON.parse(JSON.stringify(launched)) : null;
    if (detail?.launched) delete detail.launched.backend_options;
    setText(id, detail ? JSON.stringify(detail, null, 2) : "No server launch has been measured yet.");
    setText(id + "-options", launched?.launched?.backend_options || "Load the selected server to read its advertised options and defaults.");
  }
  setText("chat-stored-model-settings", JSON.stringify({shared_hardware: state.settings?.models?.shared_hardware, chat_overrides: state.settings?.models?.chat?.hardware_overrides, inference: state.settings?.inference}, null, 2));
  renderLaunchContext(state);
}

// Requested, launched, server-reported and measured launch values stay visually separate.
// Each chip names its source; a missing observation says "not reported" instead of borrowing
// the requested value.
function renderLaunchContext(state) {
  const host = byId("chat-context-summary");
  if (!host) return;
  const model = launchContextModel(state);
  host.replaceChildren();
  const source = byId("chat-context-source");
  if (source) source.textContent = model.sourceLine;
  const appendRow = function (label, cells, note) {
    const line = document.createElement("div");
    line.className = "context-row";
    const term = document.createElement("dt");
    term.textContent = label;
    const detail = document.createElement("dd");
    for (const cell of cells) {
      const chip = document.createElement("span");
      chip.className = "context-value";
      const value = cell.value === null ? "not reported" : cell.value;
      chip.textContent = cell.label + ": " + value + (cell.detail ? " \u00b7 " + cell.detail : "");
      detail.append(chip);
    }
    line.append(term, detail);
    if (note) {
      const help = document.createElement("p");
      help.className = "helper context-note";
      help.textContent = note;
      line.append(help);
    }
    host.append(line);
  };
  for (const row of model.rows) appendRow(row.label, row.cells, row.note);
  appendRow(model.mtp.label, [{
    label: "Sent by Stet",
    value: model.mtp.sent ? "Yes" : "No",
    detail: model.mtp.preserved > 0 ? model.mtp.preserved + " preserved value(s)" : "",
  }], model.mtp.note);
}

function renderLicenseLinks(id, entries) {
  const target = byId(id);
  if (!target || !signature("licenses-" + id, entries)) return;
  target.replaceChildren();
  let count = 0;
  for (const item of entries) {
    if (!item || typeof item.url !== "string") continue;
    let url;
    try { url = new URL(item.url); } catch (_) { continue; }
    if (url.protocol !== "https:" || !url.hostname || url.username || url.password) continue;
    if (count > 0) target.append(" \u00b7 ");
    const link = el("a", "", String(item.name || "Licence"));
    link.href = url.href; link.target = "_blank"; link.rel = "noopener noreferrer";
    target.append(link);
    count += 1;
  }
}

function modelCatalogNote(selected) {
  if (!selected) return "";
  const preset = selected.samplingPreset;
  return (selected.recommended ? "Recommended default (StetLM 1.7B, lowest VRAM). " : selected.id === "stetlm-1.7b-q8" ? "Higher-precision StetLM 1.7B option (more VRAM). " : "Alternative local model. ")
    + (preset ? "Sampling starting point: temperature " + preset.temperature + ", top-k " + preset.top_k + ", top-p " + preset.top_p + "." : "");
}

function syncDownloadSelect(select, signatureKey, entries) {
  if (!select) return;
  if (signature(signatureKey, entries)) {
    const previous = select.value;
    select.replaceChildren();
    if (!entries.length) select.append(new Option("Catalog unavailable", ""));
    for (const entry of entries) select.append(new Option(downloadOptionLabel(entry), entry.id));
    select.value = entries.some(function (entry) { return entry.id === previous; }) ? previous
      : (entries[0] || {}).id || "";
  }
}

function renderSetupDialog(state) {
  if (!state) return;
  const model = downloadModel(state);
  const missing = setupMissing(state);
  const paths = modelPaths(state);
  const availability = availabilityModel(state);
  syncDownloadSelect(byId("setup-backend"), "setup-backend-catalog", model.backends);
  syncDownloadSelect(byId("setup-model"), "setup-model-catalog", model.models);
  const backendSelect = byId("setup-backend");
  const modelSelect = byId("setup-model");
  if (backendSelect) backendSelect.disabled = !model.canStart || !model.backends.length;
  if (modelSelect) modelSelect.disabled = !model.canStart || !model.models.length;

  const backendButton = byId("setup-backend-start");
  const modelButton = byId("setup-model-start");
  if (backendButton) {
    backendButton.disabled = !model.canStart || !model.backends.length;
    backendButton.title = model.reason || (!model.backends.length ? "The host has not supplied a download catalog." : "Download, verify and select this local server.");
    backendButton.textContent = missing.missingServer ? "Download server" : "Download another server";
    backendButton.classList.toggle("primary", missing.missingServer);
  }
  if (modelButton) {
    modelButton.disabled = !model.canStart || !model.models.length;
    modelButton.title = model.reason || (!model.models.length ? "The host has not supplied a download catalog." : "Download, verify and select this model.");
    modelButton.textContent = missing.missingModel ? "Download model" : "Download another model";
    modelButton.classList.toggle("primary", !missing.missingServer && missing.missingModel);
  }

  const backendLamp = byId("setup-backend-lamp");
  if (backendLamp) backendLamp.className = "lamp lamp-" + (missing.missingServer ? "bad" : "ok");
  setText("setup-backend-state-text", missing.missingServer ? "Not installed" : "Selected");
  if (byId("setup-backend-state")) byId("setup-backend-state").title = paths.server || "";

  const modelLamp = byId("setup-model-lamp");
  if (modelLamp) modelLamp.className = "lamp lamp-" + (missing.missingModel ? "bad" : "ok");
  setText("setup-model-state-text", missing.missingModel ? "Not installed" : (modelFileName(paths.model) || "Selected"));
  if (byId("setup-model-state")) byId("setup-model-state").title = paths.model || "";

  let lead = "Stet runs 100% locally. Download the local server and StetLM 1.7B to start correcting text.";
  if (availability.level === "ok") {
    lead = "Your local model is loaded and ready. Select text in any app and press your shortcut.";
  } else if (!missing.missing) {
    lead = "Local server and model are selected. Load the model to start correcting text.";
  } else if (!missing.missingServer && missing.missingModel) {
    lead = "Local server is ready. Download StetLM 1.7B below to finish setup.";
  } else if (missing.missingServer && !missing.missingModel) {
    lead = "Model is selected. Download a local server below to finish setup.";
  }
  setText("setup-lead", lead);

  const backend = model.backends.find(function (entry) { return entry.id === backendSelect?.value; });
  renderLicenseLinks("setup-backend-licenses", backend?.licenses || []);
  const selected = model.models.find(function (entry) { return entry.id === modelSelect?.value; });
  renderLicenseLinks("setup-model-license", selected ? [{ name: selected.license, url: selected.licenseUrl }] : []);
  setText("setup-model-note", modelCatalogNote(selected));

  const transfer = state.download && typeof state.download === "object" ? state.download : {};
  const showTransferStatus = model.active || ["complete", "cancelled", "error"].includes(transfer.status) || Boolean(model.reason);
  setText("setup-download-status", showTransferStatus ? model.text : "Verified downloads are saved in Stet\u2019s data folder.");
  const progress = byId("setup-download-progress");
  if (progress) { progress.hidden = !model.active; progress.max = model.total || 1; progress.value = Math.min(model.received, model.total); }
  const cancel = byId("setup-download-cancel");
  if (cancel) { cancel.hidden = !model.active; cancel.disabled = !model.canCancel; }
  const loadButton = byId("setup-load");
  if (loadButton) {
    loadButton.hidden = !missing.readyToLoad;
    loadButton.disabled = !missing.readyToLoad;
  }
  setText("setup-close", availability.level === "ok" ? "Done" : "Not now");
}

function renderDownloads(state) {
  if (!state) return;
  const model = downloadModel(state);
  const missing = setupMissing(state);
  const details = byId("model-downloads");
  if (details) {
    if (missing.missing && !downloadsAutoExpandedForMissing) {
      details.open = true;
      downloadsAutoExpandedForMissing = true;
    } else if (!missing.missing) {
      downloadsAutoExpandedForMissing = false;
    }
  }
  for (const [kind, entries] of [["backend", model.backends], ["model", model.models]]) {
    const select = byId("download-" + kind);
    if (!select) continue;
    syncDownloadSelect(select, "download-" + kind + "-catalog", entries);
    select.disabled = !model.canStart || !entries.length;
    const button = byId("download-" + kind + "-start");
    if (button) {
      button.disabled = select.disabled;
      button.title = model.reason || (!entries.length ? "The host has not supplied a download catalog." : "Download, verify and save this file selection.");
    }
  }
  const backend = model.backends.find(function (entry) { return entry.id === byId("download-backend")?.value; });
  renderLicenseLinks("download-backend-licenses", backend?.licenses || []);
  const selected = model.models.find(function (entry) { return entry.id === byId("download-model")?.value; });
  renderLicenseLinks("download-model-license", selected ? [{ name: selected.license, url: selected.licenseUrl }] : []);
  const preset = selected?.samplingPreset;
  setText("download-model-note", modelCatalogNote(selected));
  const presetButton = byId("download-model-preset");
  if (presetButton) presetButton.disabled = !preset || state.busy === true || state.chat?.busy === true || Boolean(state.downloadBlockedReason);
  setText("download-status", model.text);
  const progress = byId("download-progress");
  if (progress) { progress.hidden = !model.active; progress.max = model.total || 1; progress.value = Math.min(model.received, model.total); }
  const cancel = byId("download-cancel");
  if (cancel) { cancel.hidden = !model.active; cancel.disabled = !model.canCancel; }
  renderSetupDialog(state);
}

function buildAboutMount(mount) {
  mount.replaceChildren();
  const hostWarning = el("p", "error-line");
  hostWarning.dataset.role = "host-warning";
  hostWarning.hidden = true;
  mount.append(hostWarning);
  const section = function (title) {
    const block = el("section", "about-section");
    block.append(el("h3", null, title));
    mount.append(block);
    return block;
  };

  const shortcutsSection = section("Keyboard shortcuts");
  const shortcutsList = el("div", "help-shortcuts");
  shortcutsList.dataset.role = "help-shortcuts";
  shortcutsSection.append(shortcutsList);
  const shortcutsMacNote = el("p", "about-note", "On Mac keyboards, hold fn while pressing F9, F10, or another function-key shortcut \u2014 or turn on \u201cUse F1, F2, etc. keys as standard function keys\u201d in System Settings \u2192 Keyboard. Stet needs Accessibility access in System Settings \u2192 Privacy & Security \u2192 Device Control and Data Access (Accessibility on older macOS).");
  shortcutsMacNote.dataset.role = "help-shortcuts-mac";
  shortcutsSection.append(shortcutsMacNote);
  const shortcutsActions = el("div", "btn-row");
  const customizeShortcuts = el("button", "btn compact", "Customize shortcuts");
  customizeShortcuts.type = "button";
  customizeShortcuts.dataset.viewTarget = "settings";
  customizeShortcuts.dataset.settingsPage = "shortcuts";
  shortcutsActions.append(customizeShortcuts);
  shortcutsSection.append(shortcutsActions);

  const application = section("Application");
  const versionRow = el("p", "about-row");
  versionRow.append(el("span", "rule-label", "Version"), el("span", "about-value", undefined));
  versionRow.lastChild.dataset.role = "version";
  application.append(versionRow);
  const updateLine = el("p", "about-note");
  updateLine.dataset.role = "update-line";
  application.append(updateLine);
  const updateActions = el("div", "btn-row");
  const check = el("button", "btn compact", "Check for updates");
  check.type = "button";
  check.dataset.action = "update-check";
  const releases = el("button", "btn compact", "Open releases page");
  releases.type = "button";
  releases.dataset.action = "project-releases";
  const stage = el("button", "btn compact", "Stage local archive\u2026");
  stage.type = "button";
  stage.dataset.action = "update-stage";
  const install = el("button", "btn compact", "Install staged update");
  install.type = "button";
  install.dataset.action = "update-install";
  const restart = el("button", "btn compact", "Restart Stet");
  restart.type = "button";
  restart.dataset.action = "update-restart";
  const rollback = el("button", "btn compact", "Roll back");
  rollback.type = "button";
  rollback.dataset.action = "update-rollback";
  const recover = el("button", "btn compact", "Refresh recovery report");
  recover.type = "button";
  recover.dataset.action = "update-recover";
  updateActions.append(check, releases, stage, install, restart, rollback, recover);
  application.append(updateActions);
  application.append(el("p", "about-note", "Check for updates contacts the latest Stet release. A downloaded update installs only after its archive verifies with Stet's pinned signing key; you can also stage a local update archive."));
  const updateError = el("p", "error-line");
  updateError.dataset.role = "update-error";
  application.append(updateError);

  const diagnostics = section("Diagnostics");
  const toggle = el("label", "toggle-line");
  const checkbox = el("input");
  checkbox.type = "checkbox";
  checkbox.dataset.role = "diagnostics";
  toggle.append(checkbox, el("span", null, "Record diagnostic logs on this machine"));
  diagnostics.append(toggle);
  diagnostics.append(el("p", "about-note", "On by default and kept on the next launch. Each log rolls at 6 MiB: once it is full the oldest third is deleted and recording continues, so a problem that already happened is still on disk."));
  const redactToggle = el("label", "toggle-line");
  const redact = el("input");
  redact.type = "checkbox";
  redact.dataset.role = "diagnostics-redact";
  redact.dataset.setting = "diagnostics.redact_text";
  redactToggle.append(redact, el("span", null, "Redact captured text and model output in diagnostic logs"));
  diagnostics.append(redactToggle);
  diagnostics.append(el("p", "about-note", "Redaction is on by default. Unchecking saves this preference and includes captured text and model output in new diagnostic records and exports while recording is on. Existing log files are not rewritten."));
  const diagnosticsError = el("p", "error-line");
  diagnosticsError.dataset.role = "diagnostics-error";
  diagnostics.append(diagnosticsError);
  const diagnosticActions = el("div", "btn-row");
  const logs = el("button", "btn compact", "Open log folder");
  logs.type = "button";
  logs.dataset.action = "open-logs";
  const exported = el("button", "btn compact", "Export diagnostics\u2026");
  exported.type = "button";
  exported.dataset.action = "export-diagnostics";
  diagnosticActions.append(logs, exported);
  diagnostics.append(diagnosticActions);

  const support = section("Support");
  const supportNote = el("p", "about-note");
  supportNote.dataset.role = "support";
  support.append(supportNote);
  const donate = el("button", "btn compact", "Support Stet on Ko-fi");
  donate.type = "button";
  donate.dataset.action = "project-support";
  support.append(donate);
  const limitations = section("Known limitations");
  const limitationList = el("ul", "limitation-list");
  limitationList.dataset.role = "limitations";
  limitations.append(limitationList);
}

function renderAboutMount(mount, state) {
  const about = aboutModel(state);
  const update = about.update;
  const shortcutsMacNote = mount.querySelector('[data-role="help-shortcuts-mac"]');
  if (shortcutsMacNote) shortcutsMacNote.hidden = !stateIsMac(state);
  const shortcutsList = mount.querySelector('[data-role="help-shortcuts"]');
  if (shortcutsList) {
    const rows = shortcutRows(state);
    shortcutsList.replaceChildren();
    if (rows.length === 0) {
      shortcutsList.append(el("p", "about-note", "No global shortcuts configured."));
    } else {
      for (const row of rows) {
        const line = el("div", "help-shortcut-row");
        line.append(
          el("span", "help-key", row.binding || "Unbound"),
          el("span", "help-shortcut-action", row.mode === "silent" ? "Apply silently" : "Open review"),
          el("span", null, row.taskName || row.taskId || ""),
        );
        if (row.conflict) {
          line.append(el("span", "help-shortcut-conflict", row.conflict));
        }
        shortcutsList.append(line);
      }
    }
  }
  const hostWarning = mount.querySelector('[data-role="host-warning"]');
  if (hostWarning) {
    hostWarning.hidden = !about.hostWarning;
    hostWarning.textContent = about.hostWarning ? "Host notice: " + about.hostWarning : "";
  }
  const version = mount.querySelector('[data-role="version"]');
  if (version) version.textContent = about.version;
  const line = mount.querySelector('[data-role="update-line"]');
  if (line) {
    var updateLine = update.stagedText + " \u00b7 " + update.signatureText;
    if (update.installedVersion) updateLine += " \u00b7 installed " + update.installedVersion;
    if (update.restartRequired) updateLine += " \u00b7 restart required";
    if (update.pointerPartial) updateLine += " \u00b7 retained pointer entry " + update.pointerPartial;
    line.textContent = updateLine;
  }
  const installControl = mount.querySelector('[data-action="update-install"]');
  if (installControl) {
    installControl.disabled = !update.canInstall;
    installControl.textContent = update.phase === "available" && update.availableVersion
      ? "Download and install " + update.availableVersion
      : "Install staged update";
  }
  const restartControl = mount.querySelector('[data-action="update-restart"]');
  if (restartControl) restartControl.disabled = !update.canRestart;
  const rollbackControl = mount.querySelector('[data-action="update-rollback"]');
  if (rollbackControl) rollbackControl.disabled = update.busy || !update.canRollback;
  const recoverControl = mount.querySelector('[data-action="update-recover"]');
  if (recoverControl) recoverControl.disabled = update.busy;
  const updateError = mount.querySelector('[data-role="update-error"]');
  if (updateError) {
    updateError.hidden = !update.error;
    updateError.textContent = update.error || "";
  }
  const diagnostics = diagnosticsModel(state);
  const checkbox = mount.querySelector('[data-role="diagnostics"]');
  if (checkbox) ensureChecked(checkbox, diagnostics.enabled);
  const redact = mount.querySelector('[data-role="diagnostics-redact"]');
  if (redact) {
    ensureChecked(redact, diagnostics.redactText);
    redact.disabled = !isSettable(state, "diagnostics.redact_text");
  }
  const diagnosticsError = mount.querySelector('[data-role="diagnostics-error"]');
  if (diagnosticsError) {
    diagnosticsError.hidden = !diagnostics.error;
    diagnosticsError.textContent = diagnostics.error || "";
  }
  const support = mount.querySelector('[data-role="support"]');
  if (support) support.textContent = about.support;
  const limitations = mount.querySelector('[data-role="limitations"]');
  if (limitations) {
    if (limitations.childElementCount !== about.limitations.length) {
      limitations.replaceChildren();
      for (const lineText of about.limitations) limitations.append(el("li", null, lineText));
    }
  }
}

function renderChat(state) {
  const input = byId("chat-input");
  const model = chatModel(state, input ? input.value : "");
  setText("chat-state", model.busy ? "Waiting for the model\u2026" : (model.error || model.modelState));
  setText("chat-mode", model.modeLabel);
  setText("chat-help", model.copyAction === null ? "Enter sends; Shift+Enter adds a line. Copy answer is the only way a reply leaves this window; chat never pastes into another app." : "");
  setText("chat-model", model.modelLine);
  const sendButton = byId("chat-send");
  if (sendButton) {
    sendButton.disabled = chatSubmitting || !model.canSend;
    sendButton.title = model.available ? (model.busy ? "Waiting for the current answer." : "Send this message.") : (model.disabledReason || "");
  }
  if (input) {
    input.disabled = !model.available;
    // The empty transcript already states the reason; repeating it in the
    // disabled composer's placeholder adds a second competing sentence.
    input.placeholder = model.available ? "Ask about the selected text" : "";
    input.title = model.available ? "" : (model.disabledReason || "Chat is unavailable");
  }
  const cancel = byId("chat-cancel");
  if (cancel) cancel.hidden = !model.canCancel;
  const clear = byId("chat-clear");
  if (clear) clear.disabled = !model.canClear;

  const chatMissing = setupMissing(state).missing;
  const committedKey = [model.turns, model.error, model.empty, model.emptyTitle, model.emptyBody, state.chat ? state.chat.available : null, chatMissing];
  const surface = byId("chat-surface");
  if (surface) {
    const nearBottom = (surface.scrollHeight - surface.scrollTop - surface.clientHeight) <= 32;
    if (signature("chat-turns", committedKey)) {
      surface.classList.toggle("compact-empty", model.empty);
      surface.replaceChildren();
      if (model.empty) {
        const empty = el("div", "chat-empty");
        empty.append(el("h3", null, model.emptyTitle), el("p", null, model.emptyBody));
        if (chatMissing) {
          const setupButton = el("button", "btn compact primary pane-action", "Set up local model");
          setupButton.type = "button";
          setupButton.dataset.action = "open-setup";
          empty.append(setupButton);
        }
        surface.append(empty);
      }
      const messageIndices = [];
      const rawMessages = Array.isArray(state.chat?.messages) ? state.chat.messages : [];
      rawMessages.forEach(function (entry, idx) {
        if (entry && typeof entry.text === "string") messageIndices.push(idx);
      });
      model.turns.forEach(function (turn, turnIndex) {
        const block = el("div", "chat-turn " + turn.role);
        const body = el("div", null, turn.text);
        body.dir = "auto";
        block.append(el("strong", null, turn.label), body);
        // A completed answer is the only thing a chat reply is good for; without this it
        // stayed on screen with nothing to do with it.
        if (turn.role === "assistant") {
          const copyButton = el("button", "btn quiet compact chat-copy", "Copy answer");
          copyButton.type = "button";
          copyButton.dataset.action = "copy-chat";
          if (typeof messageIndices[turnIndex] === "number") {
            copyButton.dataset.messageIndex = String(messageIndices[turnIndex]);
          }
          block.append(copyButton);
        }
        surface.append(block);
      });
      if (model.error) {
        const note = el("p", "error-line chat-turn-error", model.error);
        note.setAttribute("role", "alert");
        note.dataset.chatError = "1";
        surface.append(note);
      }
      if (currentView === "chat" && nearBottom) surface.scrollTop = surface.scrollHeight;
    }
    let partial = surface.querySelector('[data-streaming="1"]');
    if (model.stream) {
      if (!partial) {
        partial = el("div", "chat-turn assistant");
        partial.dataset.streaming = "1";
        const body = el("div", null, model.stream);
        body.dir = "auto";
        partial.append(el("strong", null, "Stet · writing"), body);
        const errorNode = surface.querySelector('[data-chat-error="1"]');
        if (errorNode) surface.insertBefore(partial, errorNode);
        else surface.append(partial);
      } else {
        const body = partial.lastElementChild;
        if (body && body.textContent !== model.stream) body.textContent = model.stream;
      }
      if (currentView === "chat" && nearBottom) surface.scrollTop = surface.scrollHeight;
    } else if (partial) {
      partial.remove();
    }
  }
}

function buildWelcomeSample() {
  const holder = byId("welcome-sample");
  if (!holder || holder.dataset.built === "1") return;
  holder.dataset.built = "1";
  const sample = welcomeModel(data).sample;
  for (const segment of sample.segments) {
    if (typeof segment === "string") {
      holder.append(document.createTextNode(segment));
      continue;
    }
    const change = el("span", "change light");
    change.append(el("del", null, segment.del), el("ins", null, segment.ins));
    holder.append(change);
  }
}

function renderWelcome(state) {
  const model = welcomeModel(state);
  const notices = modelNotices(state, Date.now());
  setText("welcome-model-status", notices.status || notices.badgeReason || "");
  setHidden("welcome-model-failure", !notices.failure);
  setText("welcome-model-failure", notices.failure || "");
  setHidden("welcome-model-cancel", !notices.cancellable);
  if (byId("welcome-model-cancel")) byId("welcome-model-cancel").disabled = !notices.cancellable || state.cancelled === true;
  buildWelcomeSample();
  setText("welcome-shortcuts", model.shortcuts.length
    ? model.shortcuts.map(function (row) { return row.binding + " \u00b7 " + row.modeLabel + " \u00b7 " + row.taskName; }).join("  \u00b7  ")
    : "No shortcuts are reported by the host.");
  setHidden("welcome-mac-note", !stateIsMac(state));
  ensureChecked(byId("welcome-history"), model.historyEnabled);
  ensureChecked(byId("welcome-show-every-time"), model.showWelcome);
  const welcomeAutoload = byId("welcome-autoload-model");
  if (welcomeAutoload) {
    ensureChecked(welcomeAutoload, model.autoload);
    welcomeAutoload.disabled = state.busy === true || !isSettable(state, "models.correction.autoload");
  }
}

// A failed read is stated once, with a retry, and never replaces the views: the
// owner keeps whatever already rendered and can still open every surface.
function bootFailure(message) {
  setHidden("boot-state", true);
  setHidden("boot-error", false);
  setText("boot-error-text", "Stet could not read its own state: " + (message || "the host did not answer"));
  document.body.dataset.boot = "error";
}

function retryBoot() {
  setHidden("boot-error", true);
  setText("boot-error-text", "");
  setText("boot-state", "Reconnecting to Stet\u2026");
  setHidden("boot-state", false);
  document.body.dataset.boot = "loading";
  runPoll();
}

// A stopped worker is recoverable: the host starts a fresh one when the next action is
// queued. The banner says that plainly instead of implying a full application restart.
function renderBanners(state) {
  const stopped = state.workerStopped === true;
  setHidden("worker-stopped", !stopped);
  // The host's own sentence is repeated only when it adds something; the banner
  // never invents a restart button because recovery is the next normal action.
  const hostText = typeof state.status === "string" && state.status !== "" && !/worker/i.test(state.status)
    ? " " + state.status
    : "";
  setText("worker-stopped-text", stopped
    ? "Stet's operation worker stopped. Your captured text stays on screen, and the next action starts a fresh worker." + hostText
      + " If this repeats, open About & Diagnostics and choose Export diagnostics."
    : "");
}

function render(state) {
  if (!state || typeof state !== "object") return;
  const previousJob = data ? Number(data.job || 0) : 0;
  state = mergeReviewSnapshot(data, state);
  if (!state) return;
  data = state;
  setHidden("boot-state", true);
  setHidden("boot-error", true);
  renderBanners(state);
  if (!booted) {
    booted = true;
    document.body.dataset.boot = "ready";
    if (!navigationTouched) {
      const target = initialView(state, welcomeDismissedLocally);
      // The first paint must not focus the review pane: opening the window is not a request
      // to edit, and a focused pane draws its outline around the whole document.
      showView(target.view, target.settingsPage, { dispatch: false, focus: false });
    }
    if (historySelection.id !== null) send("history_open", { id: historySelection.id }, { quiet: true });
  }
  if (localStatus && localStatus.serverStatus !== state.status) localStatus = null;
  renderReview(state);
  releaseArmedAccept(state);
  const currentJob = Number(state.job || 0);
  if (currentView === "review" && currentJob !== 0 && currentJob !== previousJob) {
    focusReviewNeutral();
  }
  if (booted && currentView === "review" && Boolean(state.busy) && state.corrected == null && Number(state.job || 0) !== 0 && !isLoadPhase(state.operationPhase)) {
    offscreenStale = true;
    return;
  }
  offscreenStale = false;
  renderOffscreen(state);
  const setupPromptNonce = Number(state.setupPromptNonce || 0);
  if (setupPromptNonce > lastSetupPromptNonce) {
    lastSetupPromptNonce = setupPromptNonce;
    if (setupMissing(state).missing) openSetupDialog();
  } else if (currentView === "welcome" && !setupDialogAutoOpened && setupMissing(state).missing) {
    setupDialogAutoOpened = true;
    openSetupDialog();
  }
}

function renderOffscreen(state) {
  renderHistory(state);
  renderSettings(state);
  renderChat(state);
  renderRequests("requests-writing", state.modelRequests?.writing);
  renderRequests("requests-chat", state.modelRequests?.chat);
  renderRequests("settings-requests-writing", state.modelRequests?.writing);
  renderRequests("settings-requests-chat", state.modelRequests?.chat);
  renderWelcome(state);
  // Both the Help surface and Settings -> About own the full panel. The Settings page is
  // the primary one; neither may collapse into a redirect to the other.
  for (const id of ["about-mount", "settings-about-mount"]) {
    const mount = byId(id);
    if (!mount) continue;
    if (mount.dataset.built !== "1") {
      buildAboutMount(mount);
      mount.dataset.built = "1";
    }
    renderAboutMount(mount, state);
  }
}

function requestListKey(requests) {
  if (!Array.isArray(requests)) return "none";
  if (requests.length === 0) return "empty";
  return JSON.stringify(requests);
}

function renderRequests(containerId, requests) {
  const container = byId(containerId);
  if (!container) return;
  const key = requestListKey(requests);
  if (signatures[containerId] === key) return;
  signatures[containerId] = key;
  container.replaceChildren();
  if (!Array.isArray(requests) || requests.length === 0) {
    container.append(el("p", "helper", "No request in this session. Requests appear here as they are sent and stay in memory until this review or conversation is cleared."));
    return;
  }
  const appendRequestPre = function (item, text) {
    const pre = el("pre", "request-text", text);
    pre.dir = "auto";
    item.append(pre);
  };
  requests.forEach(function (request, index) {
    if (!request || typeof request !== "object") return;
    const item = el("details", "model-request");
    item.append(el("summary", null, (index + 1) + ". " + (request.endpoint || "request")));
    for (const message of request.body?.messages || []) {
      if (!message || typeof message !== "object") continue;
      item.append(el("h3", null, message.role || "message"));
      appendRequestPre(item, message.content ?? "");
    }
    item.append(el("h3", null, "Complete JSON payload"));
    appendRequestPre(item, JSON.stringify(request.body, null, 2));
    if (request.response !== undefined) {
      item.append(el("h3", null, "Server response"));
      appendRequestPre(item, JSON.stringify(request.response, null, 2));
    }
    if (typeof request.rendered_prompt === "string") {
      item.append(el("h3", null, "Server-rendered prompt"));
      appendRequestPre(item, request.rendered_prompt);
    }
    container.append(item);
  });
}

async function poll() {
  if (pollInFlight) {
    pollDirty = true;
    return;
  }
  pollInFlight = true;
  try {
    do {
      pollDirty = false;
      let state;
      try {
        if (!invokeNative) throw new Error("Native bridge is unavailable. Open the app, or use web/dev.html for the mock.");
        state = await invokeNative("inspect");
      } catch (error) {
        console.error("inspect failed", error);
        setText("status", "Application unavailable: " + messageOf(error));
        bootFailure(messageOf(error));
        continue;
      }
      try {
        render(state);
      } catch (error) {
        console.error("render failed", error);
      }
    } while (pollDirty);
  } finally {
    pollInFlight = false;
  }
}

/* --------------------------------------------------------------- polling */
/* A run streams token by token, so the old fixed 400 ms tick showed output in
   lumps. The tick follows the state: fast only while a run is producing output,
   slow while idle so an idle window does no meaningful work. */
const POLL_IDLE_MS = 400;
const POLL_STREAM_MS = 50;

let pollTimer = null;

function pollDelay(state) {
  const streaming = state
    && state.busy === true
    && state.corrected === null
    && Number(state.job) !== 0
    && !isLoadPhase(state.operationPhase);
  return streaming ? POLL_STREAM_MS : POLL_IDLE_MS;
}

function schedulePoll(delay) {
  clearTimeout(pollTimer);
  pollTimer = setTimeout(runPoll, delay);
}

async function runPoll() {
  clearTimeout(pollTimer);
  pollTimer = null;
  await poll();
  schedulePoll(pollDelay(data));
}

/* ------------------------------------------------------------- streaming */
/* The host emits the provisional preview between polls. It carries text only:
   it is display state, never authority, and it must not revive a stale job. */
function applyStreamEvent(payload) {
  try {
    if (!data || !payload || typeof payload !== "object") return;
    if (data.busy !== true) return;
    const job = Number(payload.job);
    if (!Number.isFinite(job) || job === 0 || job !== Number(data.job)) return;
    const revision = Number(payload.revision);
    if (Number.isFinite(revision) && revision < Number(data.revision || 0)) return;
    if (streamRendered.job !== job) {
      streamRendered.job = job;
      streamRendered.revision = 0;
    }
    if (Number.isFinite(revision) && revision < streamRendered.revision) return;
    const isNewerRevision = Number.isFinite(revision) && revision > Number(data.revision || 0);
    if (data.corrected !== null && !isNewerRevision) return;
    if (Number.isFinite(revision)) {
      streamRendered.revision = revision;
      data.revision = revision;
    }
    if (isNewerRevision) {
      data.corrected = null;
      data.segments = [];
      data.rejected = null;
      data.operationPhase = "Correcting";
      data.streamSequence = 0;
    }
    const stream = typeof payload.stream === "string" ? payload.stream : null;
    const segments = Array.isArray(payload.streamSegments) ? payload.streamSegments : null;
    const sequence = Number(payload.streamSequence || 0);
    if (sequence < Number(data.streamSequence || 0)) return;
    data.streamSequence = sequence;
    if (stream === null || (stream === String(data.stream || "") && segments === null)) return;
    data.stream = stream;
    if (segments !== null) data.streamSegments = segments;
    else if (isNewerRevision) data.streamSegments = [];
    if (reviewModel(data).documentKind === "streaming") renderReview(data);
  } catch (error) {
    console.warn("stet://stream ignored", error);
  }
}

/* ------------------------------------------------------------- UI actions */

function openHelp() {
  showView("about", null, { dispatch: false });
  send("open_help", {}, { quiet: true });
  const mount = byId("about-mount");
  if (mount) mount.scrollIntoView({ block: "start" });
}

function fieldValue(id) {
  const node = byId(id);
  return node ? node.value : "";
}

function editSegment(id) {
  const segment = (data.segments || []).find(function (item) { return item && item.id === Number(id); });
  if (!segment) return;
  openEditor(segment);
}

async function applyToCurrentProof(args) {
  const templateSwitchWhileBusy = Boolean(args && args.templateId && canSwitchTemplateWhileBusy(data));
  if (data && ((data.busy && !templateSwitchWhileBusy) || data.chat?.busy)) {
    notice("The current operation is still running.", "error");
    renderReviewControls(data);
    focusReviewNeutral();
    return false;
  }
  if (templateSwitchWhileBusy) armedAccept = null;
  focusReviewNeutral();
  if (!data || Number(data.job) === 0) {
    const template = args && args.templateId;
    const accepted = await send(template ? "template_select" : "strength_select", { id: template || args.strengthId });
    if (accepted) notice("Default saved for the next capture.");
    else if (data) renderReviewControls(data);
    focusReviewNeutral();
    return accepted;
  }
  const accepted = await send("rerun", args);
  if (accepted) {
    notice(templateSwitchWhileBusy
      ? "Stopping and applying the selected template."
      : "Rerunning with the selected " + (args && args.templateId ? "template" : "strength") + ".");
  } else {
    renderReviewControls(data);
  }
  focusReviewNeutral();
  return accepted;
}

const CLICK_ACTIONS = {
  "open-help": function () { openHelp(); },
  "boot-retry": function () { retryBoot(); },
  "ask": function () { showView("chat", null, { dispatch: true }); if (data && setupMissing(data).missing) openSetupDialog(); },
  "copy-original": function () { copy("original"); },
  "copy-corrected": function () { copy("corrected"); },
  "copy-provisional": function () { copy("provisional"); },
  "replace": function () { acceptReplacement(); },
  "keep-all": function () { if (!data) return; send("keep_all", { revision: data.revision }); },
  "edit-correction": function () { if (data && reviewModel(data).actions.edit.available) openEditor({ id: null, text: data.corrected }); },
  "clipboard-restore": function () { send("clipboard_restore", {}); },
  "clipboard-keep": function () { send("clipboard_keep", {}); },
  "rerun": function () {
    if (!data) return;
    if (setupMissing(data).missing) { openSetupDialog(); return; }
    armedAccept = null; focusReviewNeutral(); send("rerun", { revision: data.revision });
  },
  "correct-each-line": function () { armedAccept = null; focusReviewNeutral(); return send("correct_each_line", {}); },
  "retry": function () { if (!data) return; send("retry", { revision: data.revision }); },
  "undo": function () { if (!data) return; send("undo", { revision: data.revision }); },
  "discard": function () { if (!data) return; armedAccept = null; send("discard", { revision: data.revision }); },
  "cancel": function () { if (!data) return; armedAccept = null; send("cancel", { operation: data.operation }); },
  "startup-replace": function () {
    if (!data) return;
    const general = generalModel(data);
    if (general.startupCanReplace && general.startupRegistered) {
      send("startup_replace", { expected: general.startupRegistered });
    }
  },
  "keep-original": function () { if (menuContext) send("edit", { id: menuContext.id, whole: menuContext.id === null, restore: true, revision: menuContext.revision }, { snapshot: menuContext }); closeMenu(false); },
  "edit-replacement": function () {
    const context = menuContext;
    closeMenu(false);
    if (!context || !data) return;
    if (context.job !== data.job || context.revision !== data.revision) {
      notice("The correction changed. Open the change again before editing.", "error");
      return;
    }
    if (context.id === null) openEditor({ id: null, text: data.corrected });
    else editSegment(context.id);
  },
  "copy-change": function () {
    if (!menuContext || !data) return;
    const context = menuContext;
    const segment = context.id === null ? { text: data.corrected } : (data.segments || []).find(function (item) { return item && item.id === context.id; });
    closeMenu(false);
    if (segment && typeof segment.text === "string") copy("corrected", segment.text, context);
  },
  "protect-term": async function () {
    const context = menuContext;
    closeMenu(false);
    if (!context || !data) return;
    if (context.job !== data.job || context.revision !== data.revision) {
      notice("The correction changed. Open the change again before protecting a term.", "error");
      return;
    }
    const segment = (data.segments || []).find(function (item) { return item && item.id === context.id; });
    const term = protectableTerm(segment && segment.original);
    if (!term) return;
    const accepted = await send("protected_term_add", { term: term });
    if (!accepted || !data || data.job !== context.job) return;
    if (reviewModel(data).actions.rerun.available) {
      armedAccept = null;
      focusReviewNeutral();
      const rerunAccepted = await send("rerun", { revision: data.revision });
      if (rerunAccepted) {
        notice('Protected "' + term + '". Rerunning with the updated protected terms.');
      }
    } else if (data.delivery !== null) {
      notice('Protected "' + term + '". It will apply to your next capture.');
    } else {
      notice('Protected "' + term + '". Load the model and click Rerun to apply it.');
    }
  },
  "reset-section": function (control) { send("settings_reset", { section: control.dataset.section }); },
  "shortcut-add": function () {
    // A new binding is only created with a key, so this opens the same editor on an
    // unsaved row and the host assigns the id when it is saved.
    openShortcutEditor({ id: null, binding: "", mode: "panel", taskId: "full",
      taskName: "Full Correction", taskKind: "task", taskReason: null, conflict: null });
  },
  "shortcut-edit": function (control) {
    const row = shortcutRows(data).find(function (entry) { return entry.id === control.dataset.id; });
    if (!row) return;
    openShortcutEditor(row);
  },
  "shortcut-remove": function (control) { send("shortcut_remove", { id: control.dataset.id }); },
  "shortcut-save": async function () {
    if (!shortcutEditing || shortcutEditing.saving) return;
    const editing = shortcutEditing;
    stopShortcutRecording();
    editing.saving = true;
    const args = {
      binding: fieldValue("shortcut-key").trim(),
      mode: fieldValue("shortcut-mode"),
      taskId: fieldValue("shortcut-task"),
    };
    // An unsaved row is created by the host so the id it never collides with a built-in.
    const accepted = await send(editing.id ? "shortcut_set" : "shortcut_add",
      editing.id ? { id: editing.id, ...args } : args);
    editing.saving = false;
    if (!accepted || shortcutEditing !== editing) return;
    byId("shortcut-editor").hidden = true;
    shortcutEditing = null;
  },
  "shortcut-cancel": function () { stopShortcutRecording(); byId("shortcut-editor").hidden = true; shortcutEditing = null; },
  "shortcut-reset": function (control) { send("shortcut_reset", { id: control.dataset.id }); },
  "apply-template": function (control) { return applyToCurrentProof({ templateId: control.dataset.id }); },
  "apply-strength": function (control) { return applyToCurrentProof({ strengthId: control.dataset.id }); },
  "strength-select": async function (control) {
    if (await send("strength_select", { id: control.dataset.id })) {
      notice("Strength saved. The next capture uses it; an open review must be rerun from the original.");
    }
  },
  "strength-new": function () {
    strengthEditing = { id: null };
    setText("strength-editor-title", "Add custom strength");
    byId("strength-name").value = "";
    byId("strength-instructions").value = "";
    byId("strength-instructions").disabled = false;
    byId("strength-default").hidden = true;
    byId("strength-task").disabled = false;
    const taskSelect = byId("strength-task");
    taskSelect.replaceChildren();
    for (const task of (data.surfaces && data.surfaces.tasks) || []) taskSelect.append(new Option(task.name || task.id, task.id));
    byId("strength-editor").hidden = false;
    byId("strength-name").focus();
  },
  "strength-edit": function (control) {
    const row = strengthRows(data).find(function (entry) { return entry.id === control.dataset.id; });
    if (!row) return;
    strengthEditing = { id: row.id, builtin: row.builtin };
    setText("strength-editor-title", "Edit " + row.name);
    byId("strength-name").value = row.name;
    byId("strength-instructions").value = row.instructions;
    byId("strength-instructions").disabled = false;
    byId("strength-default").hidden = !row.builtin || row.defaultInstructions === null;
    const taskSelect = byId("strength-task");
    taskSelect.replaceChildren();
    for (const task of (data.surfaces && data.surfaces.tasks) || []) taskSelect.append(new Option(task.name || task.id, task.id));
    taskSelect.value = row.taskId;
    taskSelect.disabled = row.builtin;
    byId("strength-editor").hidden = false;
    byId("strength-name").focus();
  },
  "strength-save": async function () {
    if (!strengthEditing || strengthEditing.saving) return;
    const editing = strengthEditing;
    const name = fieldValue("strength-name").trim();
    if (!name) { notice("A strength needs a name.", "error"); return; }
    const args = { name: name, taskId: fieldValue("strength-task"), instructions: fieldValue("strength-instructions") };
    if (strengthEditing.id) args.id = strengthEditing.id;
    editing.saving = true;
    const accepted = await send("strength_upsert", args);
    editing.saving = false;
    if (!accepted || strengthEditing !== editing) return;
    byId("strength-editor").hidden = true;
    strengthEditing = null;
    notice("Strength saved.", "success");
  },
  "strength-default": function () {
    const row = strengthRows(data).find(function (entry) { return entry.id === strengthEditing?.id; });
    if (!row || row.defaultInstructions === null) return;
    byId("strength-name").value = row.defaultName || row.name;
    byId("strength-instructions").value = row.defaultInstructions;
  },
  "strength-cancel": function () { byId("strength-editor").hidden = true; strengthEditing = null; },
  "template-select": async function (control) {
    if (await send("template_select", { id: control.dataset.id })) {
      notice("Template saved. The next capture uses it; an open review must be rerun from the original.");
    }
  },
  "template-new": function () {
    templateEditing = { id: null };
    setText("template-editor-title", "Add custom template");
    byId("template-name").value = "";
    byId("template-instructions").value = "";
    byId("template-default").hidden = true;
    byId("template-editor").hidden = false;
    byId("template-name").focus();
  },
  "template-edit": function (control) {
    const row = templateRows(data).find(function (entry) { return entry.id === control.dataset.id; });
    if (!row || !row.editable) return;
    templateEditing = { id: row.id };
    setText("template-editor-title", "Edit " + row.name);
    byId("template-default").hidden = !row.builtin || row.defaultInstructions === null;
    byId("template-name").value = row.name;
    byId("template-instructions").value = row.instructions;
    byId("template-editor").hidden = false;
    byId("template-name").focus();
  },
  "template-save": async function () {
    if (!templateEditing || templateEditing.saving) return;
    const editing = templateEditing;
    const name = fieldValue("template-name").trim();
    if (!name) { notice("A template needs a name.", "error"); return; }
    const args = { name: name, instructions: fieldValue("template-instructions") };
    if (templateEditing.id) args.id = templateEditing.id;
    editing.saving = true;
    const accepted = await send("template_upsert", args);
    editing.saving = false;
    if (!accepted || templateEditing !== editing) return;
    byId("template-editor").hidden = true;
    templateEditing = null;
    notice("Template saved.", "success");
  },
  "template-default": function () {
    const row = templateRows(data).find(function (entry) { return entry.id === templateEditing?.id; });
    if (!row || row.defaultInstructions === null) return;
    byId("template-name").value = row.defaultName || row.name;
    byId("template-instructions").value = row.defaultInstructions;
  },
  "template-cancel": function () { byId("template-editor").hidden = true; templateEditing = null; },
  "protected-term-add": async function () {
    const input = byId("term-input");
    const draft = input.value;
    const term = input.value.trim();
    if (!term) { notice("Enter a term to protect.", "error"); input.focus(); return; }
    if (await send("protected_term_add", { term: term })) {
      if (input.value === draft) input.value = "";
      notice("Protected term added.", "success");
    }
  },
  "protected-term-remove": function (control) { send("protected_term_remove", { term: control.dataset.term }); },
  "additional-instructions-save": async function () {
    if (await send("additional_instructions_set", { text: fieldValue("additional-instructions") })) {
      notice("Additional instructions saved.", "success");
    }
  },
  "choose-server": function () { send("choose_server"); },
  "choose-model": function () { send("choose_model"); },
  "choose-chat-model": async function () {
    const selected = await command("choose_chat_model");
    if (typeof selected === "string" && selected) {
      const input = byId("chat-settings-model");
      if (input) input.value = selected;
      if (await send("chat_model_set", { path: selected })) {
        notice("Chat model saved.", "success");
      }
    }
  },
  "download-backend": function () { send("download_start", { kind: "backend", id: fieldValue("download-backend") }); },
  "download-model": function () { send("download_start", { kind: "model", id: fieldValue("download-model") }); },
  "open-setup": function () { openSetupDialog(); },
  "setup-close": function () { closeSetupDialog(); },
  "setup-open-models": function () {
    closeSetupDialog();
    navigationTouched = true;
    showView("settings", "models");
  },
  "setup-download-backend": function () { send("download_start", { kind: "backend", id: fieldValue("setup-backend") }); },
  "setup-download-model": function () { send("download_start", { kind: "model", id: fieldValue("setup-model") }); },
  "setup-load": function () {
    closeSetupDialog();
    send("load", {});
  },
  "model-sampling-preset": async function () {
    if (await send("sampling_preset", { scope: "writing", id: fieldValue("download-model") })) {
      notice("Model sampling preset applied.", "success");
    }
  },
  "paths-save": async function () {
    if (await send("paths_set", { server: fieldValue("model-server").trim(), model: fieldValue("model-path").trim() })) {
      notice("Model and server paths saved.", "success");
    }
  },
  "load": function () {
    if (!data) return;
    const server = fieldValue("model-server").trim();
    const model = fieldValue("model-path").trim();
    if (server !== String(data.server || "") || model !== String(data.model || "")) {
      notice("Save the changed file paths before loading the model.", "error");
      return;
    }
    send("load", {});
  },
  "model-unload": function () { send("model_unload", {}); },
  "model-restart": function () { send("model_restart", {}); },
  "toggle-keep-loaded": function () {
    const lifecycle = lifecycleModel(data, "correction");
    if (data?.busy === true || !lifecycle.keepSettable) return;
    send("settings_set", { path: "models.correction.keep_loaded", value: !lifecycle.keepLoaded });
  },
  "chat-model-save": async function () {
    const path = fieldValue("chat-settings-model").trim();
    if (await send("chat_model_set", { path: path || null })) {
      notice(path ? "Chat model saved." : "Chat now inherits the correction model.", "success");
    }
  },
  "chat-model-inherit": async function () {
    byId("chat-settings-model").value = "";
    if (await send("chat_model_set", { path: null })) {
      notice("Chat now inherits the correction model.", "success");
    }
  },
  "history-clear": function () {
    askConfirm("Clear history?", "This clears the active history and its undo state. The previous history file remains on disk as a backup.", "Clear history", function () {
      closeHistoryDetail();
      send("history_clear", {});
    });
  },
  "chat-send": function () { sendChat(); },
  "copy-chat": function (control) {
    const raw = control && control.dataset ? control.dataset.messageIndex : undefined;
    const parsed = raw !== undefined && raw !== "" ? Number(raw) : undefined;
    return copy("chat", undefined, undefined, undefined, Number.isInteger(parsed) ? parsed : undefined);
  },
  "chat-cancel": function () { send("chat_cancel", {}); },
  "chat-clear": function () { send("chat_clear", {}); },
  "welcome-dismiss": function () {
    welcomeDismissedLocally = true;
    send("welcome_dismiss", {});
    showView("review", null, { dispatch: true });
  },
  "update-check": function () { send("update_check", {}); },
  "project-support": function () { return command("open_project_link", { target: "support" }); },
  "project-releases": function () { return command("open_project_link", { target: "releases" }); },
  "update-stage": async function () {
    const archive = await command("choose_update_archive");
    if (typeof archive === "string" && archive) send("update_stage", { archive: archive });
  },
  "update-install": function () { send("update_install", {}); },
  "update-restart": function () { send("update_restart", {}); },
  "update-rollback": function () { send("update_rollback", {}); },
  "update-recover": function () { send("update_recover", {}); },
  "diagnostics-toggle": function (control) { setDiagnostics(!control.checked); },
  "open-logs": function () { command("open_logs"); },
  "export-diagnostics": async function () {
    const saved = await command("export_diagnostics");
    if (typeof saved === "string" && saved) notice("Diagnostics saved to " + saved, "success");
  },
};

async function setDiagnostics(enabled) {
  try {
    if (invokeNative) await invokeNative("set_diagnostics", { enabled: enabled });
  } catch (error) {
    notice(messageOf(error), "error");
  } finally {
    await poll();
  }
}

async function sendChat() {
  if (data && setupMissing(data).missing) {
    openSetupDialog();
    return;
  }
  const input = byId("chat-input");
  if (!input) return;
  const draft = input.value;
  const text = draft.trim();
  if (!text) { input.focus(); return; }
  if (chatSubmitting) return;
  const model = chatModel(data, draft);
  if (!model.canSend) {
    // Enter used to return silently, so a message that could not be sent looked like a
    // dead keyboard. Name the reason and keep the draft where it is.
    notice(model.disabledReason || "Chat cannot send this message yet.", "info");
    input.focus();
    return;
  }
  chatSubmitting = true;
  try {
    const accepted = await send("chat_send", { text: text });
    if (accepted && input.value === draft) input.value = "";
  } finally {
    chatSubmitting = false;
    if (data) renderChat(data);
  }
}

/* ----------------------------------------------------------- event wiring */

function stopShortcutRecording() {
  const recording = shortcutRecording;
  shortcutRecording = null;
  if (!recording) return;
  setText("shortcut-recording-status", "Focus the shortcut field to record again. Save applies the displayed shortcut.");
  if (invokeNative) invokeNative("shortcut_recording", { session: recording.session, active: false }).catch(function (error) {
    notice(messageOf(error), "error");
  });
}

async function startShortcutRecording() {
  if (!shortcutEditing || shortcutEditing.saving || shortcutRecording || document.activeElement !== byId("shortcut-key")) return;
  const recording = { session: ++shortcutSession, editing: shortcutEditing, ready: false };
  shortcutRecording = recording;
  setText("shortcut-recording-status", "Preparing to record…");
  try {
    if (!invokeNative || !await shortcutListenerReady) throw new Error("Shortcut recording requires the desktop app.");
    // Await native interception before accepting keys, including currently registered F9/F10.
    if (shortcutRecording !== recording) return;
    await invokeNative("shortcut_recording", { session: recording.session, active: true });
    if (shortcutRecording !== recording) return;
    recording.ready = true;
    setText("shortcut-recording-status", "Press your shortcut now. Use F1–F24, a letter or a number, with optional modifiers. Tab moves on; Escape cancels.");
  } catch (error) {
    if (shortcutRecording !== recording) return;
    stopShortcutRecording();
    setText("shortcut-recording-status", "Recording unavailable: " + messageOf(error));
  }
}

function applyRecordedShortcut(payload) {
  const recording = shortcutRecording;
  if (!recording || !recording.ready || recording.editing !== shortcutEditing ||
      payload?.session !== recording.session || document.activeElement !== byId("shortcut-key")) return;
  if (typeof payload.binding !== "string") return;
  byId("shortcut-key").value = payload.binding;
  setText("shortcut-recording-status", "Recorded " + payload.binding + ". Press another combination to change it, or Save to apply. Some system shortcuts are reserved; conflicts are checked on Save.");
}

byId("shortcut-key").addEventListener("focus", startShortcutRecording);
byId("shortcut-key").addEventListener("blur", stopShortcutRecording);
byId("shortcut-key").addEventListener("keydown", function (event) {
  if (event.key === "Tab") return;
  event.preventDefault();
  event.stopPropagation();
  if (event.key === "Escape") { CLICK_ACTIONS["shortcut-cancel"](); return; }
  if (!shortcutRecording?.ready) return;
  const result = recordedShortcut(event, IS_MAC ? "Cmd" : "Win");
  if (result?.error) setText("shortcut-recording-status", result.error);
  if (result?.binding) applyRecordedShortcut({ session: shortcutRecording.session, binding: result.binding });
});
globalThis.addEventListener?.("blur", function () { armedAccept = null; stopShortcutRecording(); });
globalThis.addEventListener?.("focus", function () {
  if (document.activeElement === byId("shortcut-key")) startShortcutRecording();
});
globalThis.addEventListener?.("pagehide", stopShortcutRecording);

document.addEventListener("click", function (event) {
  const control = event.target.closest("[data-action]");
  if (control) {
    const handler = CLICK_ACTIONS[control.dataset.action];
    if (typeof handler === "function") {
      event.preventDefault();
      handler(control, event);
    }
    return;
  }
  const rowToggle = event.target.closest("[data-row-toggle]");
  if (rowToggle) {
    const item = rowToggle.closest(".row-item");
    const description = item ? item.querySelector(".row-desc") : null;
    if (description) {
      const clamped = description.classList.toggle("clamped");
      rowToggle.textContent = clamped ? "View instructions" : "Hide instructions";
      rowToggle.setAttribute("aria-expanded", String(!clamped));
    }
    return;
  }
  const settingsLink = event.target.closest("[data-settings]");
  if (settingsLink) {
    navigationTouched = true;
    showView("settings", settingsLink.dataset.settings);
    return;
  }
  const viewTarget = event.target.closest("[data-view-target]");
  if (viewTarget) {
    navigationTouched = true;
    showView(viewTarget.dataset.viewTarget, viewTarget.dataset.settingsPage || null);
    return;
  }
  const historyRow = event.target.closest("[data-history-id]");
  if (historyRow) {
    openHistoryDetail(historyRow.dataset.historyId);
    return;
  }
  const historyCopy = event.target.closest("[data-history-copy]");
  if (historyCopy) {
    const model = historyModel(data, { selectedId: historySelection.id, query: historySelection.query });
    if (!model.detail) return;
    const source = historyCopy.dataset.historyCopy === "original" ? "history-original" : "history-corrected";
    copy(source, undefined, data, model.detail.id);
    return;
  }
  const change = event.target.closest(".change");
  if (change) {
    if (event.detail > 1 || !window.getSelection() || !window.getSelection().isCollapsed) { closeMenu(false); return; }
    closeMenu(false);
    if (data && reviewModel(data).actions.edit.available) editSegment(change.dataset.id);
    return;
  }
  if (!event.target.closest("#actions")) closeMenu(false);
});

function updatePathsDirty(state) {
  const button = document.querySelector('[data-action="paths-save"]');
  if (!button || !state) return;
  const dirty = fieldValue("model-server").trim() !== String(state.server || "")
    || fieldValue("model-path").trim() !== String(state.model || "");
  const label = dirty ? "Save paths*" : "Save paths";
  if (button.textContent !== label) button.textContent = label;
}

document.addEventListener("input", function (event) {
  if (event.target.id === "chat-input" && data) renderChat(data);
  if ((event.target.id === "model-server" || event.target.id === "model-path") && data) updatePathsDirty(data);
  const search = event.target.closest("#history-search");
  if (search) {
    historySelection.query = search.value;
    signatures["history-rows"] = "";
    renderHistory(data);
  }
});

document.addEventListener("change", async function (event) {
  if (["download-backend", "download-model", "setup-backend", "setup-model"].includes(event.target.id)) {
    const mirror = {
      "setup-backend": "download-backend",
      "download-backend": "setup-backend",
      "setup-model": "download-model",
      "download-model": "setup-model",
    }[event.target.id];
    const other = mirror ? byId(mirror) : null;
    if (other && other.value !== event.target.value) other.value = event.target.value;
    renderDownloads(data);
    return;
  }
  const target = event.target;
  if (target.matches("#history-enabled")) {
    const wanted = target.checked;
    if (wanted) {
      target.checked = false;
      askConfirm("Store corrections locally?", "History saves the original and corrected text on this device for your own records. It is off by default and you can clear it at any time.", "Enable history", function () {
        send("history_enable", { enabled: true });
      }, function () { ensureChecked(target, false); });
    } else {
      send("history_enable", { enabled: false });
    }
    return;
  }
  if (target.matches("[data-setting]")) {
    send("settings_set", { path: target.dataset.setting, value: target.checked });
    return;
  }
  if (target.matches("[data-setting-radio]")) {
    // The radio that just gained focus carries the whole choice: startup or first shortcut.
    send("settings_set", { path: target.dataset.settingRadio, value: target.value === "startup" });
    return;
  }
  if (target.matches("[data-setting-number]")) {
    const raw = target.value.trim();
    const value = raw === "" ? NaN : Number(raw);
    if (!Number.isInteger(value) || value < IDLE_SECONDS_RANGE.min || value > IDLE_SECONDS_RANGE.max) {
      const scope = target.dataset.settingNumber.includes(".chat.") ? "chat" : "correction";
      if (data) target.value = String(lifecycleModel(data, scope).idleSeconds);
      notice("Idle time must be a whole number of seconds between " + IDLE_SECONDS_RANGE.min + " and " + IDLE_SECONDS_RANGE.max + ".", "error");
      return;
    }
    send("settings_set", { path: target.dataset.settingNumber, value: value });
    return;
  }
  if (target.matches("[data-sampling-key]")) {
    const raw = target.value.trim();
    const value = raw === "" ? null : Number(raw);
    if (value !== null && !Number.isFinite(value)) { notice("Sampling values must be numbers.", "error"); return; }
    send("sampling_set", { scope: target.dataset.samplingScope, key: target.dataset.samplingKey, value: value });
    return;
  }
  if (target.matches("[data-hardware-key]")) {
    const raw = target.value;
    const value = target.dataset.hardwareKey === "flash_attn" ? flashAttentionPayload(raw)
      : target.dataset.hardwareKey === "gpu_layers" && raw.trim() === "" ? null : Number(raw);
    if (value !== null && target.dataset.hardwareKey !== "flash_attn" && !Number.isFinite(value)) { notice("Hardware values must be numbers.", "error"); return; }
    send("hardware_set", { key: target.dataset.hardwareKey, value: value });
    return;
  }
  if (target.matches("#strength-select")) {
    if (!target.value) return;
    if (data && Number(data.job) !== 0) {
      await applyToCurrentProof({ strengthId: target.value });
    } else {
      focusReviewNeutral();
      if (await send("strength_select", { id: target.value })) {
        notice("Strength saved. The next capture uses it.");
      }
      focusReviewNeutral();
    }
    return;
  }
  if (target.matches("#chat-settings-mode")) {
    send("chat_mode_set", { conversation: target.value === "conversation" });
    return;
  }
  if (target.matches("#model-active-select")) {
    // The placeholder option is labelled "Choose a model…" and is how the owner expects to
    // open the file picker. It has an empty value, which used to hit `if (value)` and vanish.
    const value = target.value;
    const ok = value
      ? await send("recents_use", { path: value, kind: "correction" })
      : await send("choose_model");
    const current = modelPaths(data).model;
    if ((!ok || value === "") && current !== "") {
      target.value = current;
    }
    return;
  }
  if (target.matches("#welcome-history")) {
    const wanted = target.checked;
    if (wanted) {
      target.checked = false;
      askConfirm("Store corrections locally?", "History saves the original and corrected text on this device for your own records. It is off by default and you can clear it at any time.", "Enable history", function () {
        send("history_enable", { enabled: true });
      }, function () { ensureChecked(target, false); });
    } else {
      send("history_enable", { enabled: false });
    }
    return;
  }
  if (target.matches('[data-role="diagnostics"]')) {
    setDiagnostics(target.checked);
    return;
  }
});

document.getElementById("chat-input").addEventListener("keydown", function (event) {
  if (shouldSendOnEnter({ key: event.key, shiftKey: event.shiftKey, ctrlKey: event.ctrlKey, altKey: event.altKey, metaKey: event.metaKey, isComposing: event.isComposing, targetIsComposer: true })) {
    event.preventDefault();
    sendChat();
  }
});

byId("term-input")?.addEventListener("keydown", function (event) {
  if (event.key === "Enter" && !event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey && !event.isComposing) {
    event.preventDefault();
    CLICK_ACTIONS["protected-term-add"]();
  }
});

document.getElementById("chat-form").addEventListener("submit", function (event) {
  event.preventDefault();
  sendChat();
});

byId("original-toggle").addEventListener("click", function () {
  const panel = byId("original-panel");
  panel.hidden = !panel.hidden;
  const toggle = byId("original-toggle");
  toggle.setAttribute("aria-expanded", String(!panel.hidden));
  toggle.textContent = panel.hidden ? "Captured original" : "Hide captured original";
});

byId("editor").addEventListener("cancel", function (event) {
  if (editorContext?.saving) event.preventDefault();
});

byId("editor").addEventListener("close", function () {
  const returnFocus = editorContext?.returnFocus;
  editorContext = null;
  if (returnFocus?.isConnected && returnFocus.getClientRects().length) returnFocus.focus();
  else focusReviewNeutral();
});

byId("save").addEventListener("click", async function (event) {
  event.preventDefault();
  const context = editorContext;
  if (!context || context.saving) return;
  const dialog = byId("editor");
  const replacement = byId("replacement");
  const errorLine = byId("editor-error");
  const text = replacement.value;
  if (!text.trim()) {
    errorLine.textContent = "Replacement cannot be empty. Keep the original instead.";
    errorLine.hidden = false;
    replacement.focus();
    return;
  }
  context.saving = true;
  byId("save").disabled = true;
  byId("editor-cancel").disabled = true;
  replacement.readOnly = true;
  dialog.setAttribute("aria-busy", "true");
  errorLine.hidden = true;
  let saved = false;
  try {
    if (!invokeNative) throw new Error("The native review editor is unavailable.");
    const { job, args } = actionRequest("edit", context, {
      id: context.id, whole: context.id === null, text: text, revision: context.revision,
    });
    await invokeNative("save_edit", { job, args });
    saved = true;
  } catch (error) {
    errorLine.textContent = messageOf(error);
    errorLine.hidden = false;
  } finally {
    context.saving = false;
    byId("save").disabled = false;
    byId("editor-cancel").disabled = false;
    replacement.readOnly = false;
    dialog.removeAttribute("aria-busy");
  }
  if (saved) dialog.close("save");
  else replacement.focus();
  void poll();
});

byId("replacement").addEventListener("keydown", function (event) {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    byId("save").click();
  }
});

byId("confirm-dialog").addEventListener("close", function () {
  const dialog = byId("confirm-dialog");
  const pending = pendingConfirm;
  pendingConfirm = null;
  if (!pending) return;
  if (dialog.returnValue === "confirm") {
    if (typeof pending.onAccept === "function") pending.onAccept();
  } else if (typeof pending.onCancel === "function") {
    pending.onCancel();
  }
});

document.getElementById("actions").addEventListener("keydown", function (event) {
  const buttons = Array.prototype.slice.call(byId("actions").querySelectorAll("button:not([hidden]):not(:disabled)"));
  if (event.key === "Escape") { event.preventDefault(); closeMenu(); }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    if (buttons.length === 0) return;
    const step = event.key === "ArrowDown" ? 1 : -1;
    const index = buttons.indexOf(document.activeElement);
    const next = index < 0 ? (step > 0 ? 0 : buttons.length - 1) : (index + step + buttons.length) % buttons.length;
    buttons[next].focus();
  }
  if (event.key === "Tab") closeMenu();
});

byId("review").addEventListener("contextmenu", function (event) {
  const target = event.target.closest(".change") || byId("review");
  event.preventDefault();
  openMenu(target, event.clientX, event.clientY);
});

byId("review").addEventListener("keydown", function (event) {
  const plainSpace = event.key === " " && !event.isComposing && !event.repeat && !event.ctrlKey && !event.altKey && !event.metaKey;
  if ((event.shiftKey && event.key === "F10") || event.key === "ContextMenu" || event.key === "Enter" || plainSpace) {
    const target = event.target.closest(".change");
    if (target) {
      event.preventDefault();
      const rect = target.getBoundingClientRect();
      openMenu(target, rect.left, rect.bottom);
    }
  }
});

document.addEventListener("pointerdown", function (event) {
  const menu = byId("actions");
  if (menu && !menu.hidden && !menu.contains(event.target)) closeMenu(false);
});

/* ------------------------------------------------------------- accept key */

// Enter belongs to whatever control the user is actually in: a text field, an open editor,
// a focused button, link or menu item, or a changed word, whose own Enter opens its menu.
// Anywhere else on Review the keyboard accept is the very same request as the Replace
// control, so the two can never disagree about the envelope or the revision.
const ENTER_OWNERS = "input, textarea, select, button, a[href], summary, [contenteditable=''], [contenteditable='true'], [role='menuitem'], .change";

const INACTIVE_ENTER_ANCESTOR = "[hidden], .view:not(.active), .setting-page:not(.active), dialog:not([open]), [inert]";

function enterOwnedByControl(target) {
  if (!target || typeof target.closest !== "function") return false;
  const owner = target.closest(ENTER_OWNERS);
  if (!owner) return false;
  if (owner.disabled === true) return false;
  if (typeof owner.hasAttribute === "function" && owner.hasAttribute("disabled")) return false;
  if (typeof owner.getAttribute === "function" && owner.getAttribute("aria-disabled") === "true") return false;
  if (typeof owner.closest === "function" && owner.closest(INACTIVE_ENTER_ANCESTOR)) return false;
  return true;
}

function acceptReplacement() {
  if (!data) return Promise.resolve(false);
  return send("replace", { revision: data.revision });
}

// A correction that is still arriving cannot be replaced yet, and the panel is on screen
// before it is ready. Swallowing that Enter reads as a dead key, so the press is remembered
// for that same capture and runs once the correction is ready. Nothing is applied early, and
// a different job, another view or a refusal that will not clear drops the press instead.
let armedAccept = null;

function armAccept() {
  armedAccept = { job: Number(data.job) || 0 };
  tell("Correcting\u2026 Enter will replace the selection as soon as the correction is ready.");
}

function releaseArmedAccept(state) {
  if (!armedAccept) return;
  // A press is only dropped on purpose: the capture changed, another surface took the
  // keyboard, or the user opened a dialog or menu over the review before the correction
  // arrived. That press never silently applies itself behind their back.
  if (!state || currentView !== "review" || Number(state.job) !== armedAccept.job
      || byId("editor").open || byId("confirm-dialog").open || byId("setup-dialog")?.open || byId("actions").hidden === false) {
    armedAccept = null;
    return;
  }
  if (state.busy === true) return;
  armedAccept = null;
  if (reviewModel(state).actions.replace.available) acceptReplacement();
}

document.addEventListener("keydown", function (event) {
  if (event.key === "Escape" && currentView === "chat" && !byId("editor").open && !byId("confirm-dialog").open && !byId("setup-dialog")?.open) {
    if (event.target === byId("chat-input")) return;
    event.preventDefault();
    showView("review", null, { dispatch: true });
    return;
  }
  if (event.key !== "Enter" || event.defaultPrevented || event.isComposing || event.repeat) return;
  if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
  if (byId("editor").open || byId("confirm-dialog").open || byId("setup-dialog")?.open) return;
  if (byId("actions").hidden === false) return;
  if (currentView !== "review" || !data) return;
  if (enterOwnedByControl(event.target)) return;
  const actions = reviewModel(data).actions;
  if (!actions.replace.available) {
    if (data.busy === true && Number(data.job) !== 0 && !isLoadPhase(data.operationPhase)) {
      event.preventDefault();
      armAccept();
    } else {
      tell(actions.replace.reason || "There is nothing to replace yet.");
    }
    return;
  }
  event.preventDefault();
  acceptReplacement();
});

document.addEventListener("copy", function (event) {
  const active = document.activeElement;
  if (active instanceof HTMLTextAreaElement || active instanceof HTMLInputElement) return;
  const selection = window.getSelection();
  const review = byId("review");
  if (!selection || !selection.rangeCount || selection.isCollapsed || !review.contains(selection.anchorNode) || !review.contains(selection.focusNode)) return;
  if (data && reviewModel(data).documentKind === "streaming") {
    event.preventDefault();
    tell("Wait for the correction to finish before copying.");
    return;
  }
  event.preventDefault();
  const range = selection.getRangeAt(0);
  const rejectedPane = review.querySelector(".rejected-preview");
  const isProvisional = Boolean(rejectedPane && range.intersectsNode(rejectedPane));
  const root = isProvisional ? rejectedPane : review;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let text = "";
  while (walker.nextNode()) {
    const node = walker.currentNode;
    const parent = node.parentElement;
    if (!parent || parent.closest("del, .pane-label, button") || !range.intersectsNode(node)) continue;
    text += node.textContent.slice(range.startContainer === node ? range.startOffset : 0, range.endContainer === node ? range.endOffset : node.length);
  }
  copy(isProvisional ? "provisional" : "corrected", text);
});

/* ------------------------------------------------------- window controls */

function appWindow() {
  try {
    const api = native.window;
    return api && typeof api.getCurrentWindow === "function" ? api.getCurrentWindow() : null;
  } catch (error) {
    return null;
  }
}

// The host command is authoritative and works without the optional window API; the JS
// window call is only the fallback for a webview that predates the command.
function windowCommand(name) {
  if (name === "close" || name === "minimize") {
    const active = document.activeElement;
    if (active && typeof active.blur === "function") active.blur();
  }
  if (typeof invokeNative === "function") {
    return invokeNative("window_command", { command: name }).catch(function (error) {
      notice("Could not " + name + " Stet: " + messageOf(error), "error");
      return false;
    });
  }
  const win = appWindow();
  if (!win) {
    notice("The native window controls are unavailable.", "error");
    return Promise.resolve(false);
  }
  return Promise.resolve(name === "close" ? win.close() : win.minimize()).catch(function (error) {
    notice("Could not " + name + " Stet: " + messageOf(error), "error");
    return false;
  });
}

byId("app-minimize").addEventListener("click", function () {
  windowCommand("minimize");
});

// Closing hides to the tray; without a tray the host exits instead of leaving a window
// that nothing can reopen.
byId("app-close").addEventListener("click", function () {
  windowCommand("close");
});

/* ------------------------------------------------------------------- boot */

const shortcutListenerReady = typeof listenNative === "function"
  ? listenNative("stet://shortcut-recorded", function (event) {
    applyRecordedShortcut(event?.payload);
  }).then(function () { return true; }, function () { return false; })
  : Promise.resolve(false);

if (typeof listenNative === "function") {
  listenNative("stet://navigate", function (event) {
    navigationTouched = true;
    const payload = event && event.payload ? event.payload : {};
    const target = resolveHostView(payload.view);
    showView(target.view, target.settingsPage, { dispatch: false });
  }).catch(function () { /* older host: polling state still carries view on boot */ });
  listenNative("stet://notice", function (event) {
    const payload = event && event.payload ? event.payload : {};
    if (payload.text) notice(String(payload.text), payload.kind);
  }).catch(function () {});
  listenNative("stet://stream", function (event) {
    applyStreamEvent(event && event.payload ? event.payload : null);
  }).catch(function () { /* an older host simply keeps polling */ });
  listenNative("stet://setup-required", function () {
    if (data && setupMissing(data).missing) openSetupDialog();
  }).catch(function () {});
}

if (!invokeNative) {
  notice("Native bridge unavailable. This is the design preview; open the app for real state.", "error");
}

runPoll();
