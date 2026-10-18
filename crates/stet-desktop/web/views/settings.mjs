// Settings render models. Every value comes from the inspect settings document,
// surfaces or host state; this module never reads files or calls the host.
import { formatCount } from "./format.mjs";

export const SETTINGS_PAGE_IDS = ["general", "shortcuts", "writing", "models", "chat", "about"];

const SAMPLING_KEYS = ["temperature", "top_k", "top_p", "min_p"];
const SAMPLING_LABELS = { temperature: "Temperature", top_k: "Top-K", top_p: "Top-P", min_p: "Min-P" };
const HARDWARE_FIELDS = [
  { key: "gpu_layers", label: "GPU layers" },
  { key: "context_size", label: "Context size" },
  { key: "flash_attn", label: "Flash attention" },
];
const READONLY_REASON = "Read-only in this pass; the stored value is preserved and is not changeable here.";

function object(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}

function array(value) {
  return Array.isArray(value) ? value : [];
}

function get(root, path) {
  var cursor = root;
  var parts = String(path || "").split(".");
  for (var index = 0; index < parts.length; index += 1) {
    if (!cursor || typeof cursor !== "object") return undefined;
    cursor = cursor[parts[index]];
  }
  return cursor;
}

// Imported hardware/sampling values may be wrapped as {v1_value, ...}; the raw
// value is displayed with its provenance instead of pretending it was requested.
function unwrap(value) {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    if ("v1_value" in value) return { value: value.v1_value, source: "v1_value" };
    if ("resolved" in value) return { value: value.resolved, source: "resolved" };
  }
  return { value: value, source: "requested" };
}

function idOf(value) {
  if (typeof value === "string" && value.trim() !== "") return value;
  if (value && typeof value === "object") {
    var keys = ["resolved", "v1_value", "id", "value"];
    for (var index = 0; index < keys.length; index += 1) {
      if (typeof value[keys[index]] === "string" && value[keys[index]].trim() !== "") return value[keys[index]];
    }
  }
  return null;
}

export function availabilityModel(state) {
  var availability = typeof state?.availability === "string" ? state.availability : null;
  var reason = typeof state?.availabilityReason === "string" && state.availabilityReason !== ""
    ? state.availabilityReason
    : null;
  if (availability === null) {
    var legacy = typeof state?.modelState === "string" ? state.modelState : "";
    if (legacy === "Ready") return { level: "ok", text: "Model ready", reason: reason };
    if (legacy === "Loading") return { level: "info", text: "Model loading", reason: reason };
    if (legacy === "Error") return { level: "bad", text: "Model error", reason: reason };
    if (legacy === "") return { level: "info", text: "Model state unknown", reason: reason };
    return { level: "warn", text: "Model unloaded", reason: reason };
  }
  var table = {
    Missing: { level: "bad", text: "Model unavailable" },
    Unloaded: { level: "warn", text: "Model unloaded" },
    Loading: { level: "info", text: "Model loading" },
    Ready: { level: "ok", text: "Model ready" },
    Stopping: { level: "info", text: "Model stopping" },
    Error: { level: "bad", text: "Model error" },
  };
  var entry = table[availability] || { level: "info", text: "Model state: " + availability };
  return { level: entry.level, text: entry.text, reason: reason };
}

function nameMaps(state) {
  var tasks = new Map();
  array(state?.surfaces?.tasks).forEach(function (item) {
    if (item && item.id) tasks.set(String(item.id), String(item.name || item.id));
  });
  return tasks;
}

// writing.default_strength is the persisted selection (UI-CONTRACT section 14 G4);
// writing.default_task is importer provenance and must never drive this.
export function currentStrengthId(state) {
  return idOf(get(state?.settings, "writing.default_strength"));
}

export function currentTemplateId(state) {
  return idOf(get(state?.settings, "writing.default_template"));
}

export function shortcutRows(state) {
  var tasks = nameMaps(state);
  return array(state?.shortcuts).filter(function (row) { return row && typeof row === "object"; }).map(function (row) {
    var mode = String(row.mode || "panel");
    var taskId = String(row.taskId || "");
    return {
      id: String(row.id || ""),
      binding: String(row.binding || ""),
      mode: mode,
      modeLabel: mode === "silent" ? "Copy corrected text silently" : "Open review",
      taskId: taskId,
      taskName: tasks.get(taskId) || (taskId || "Unknown task"),
      conflict: typeof row.conflict === "string" && row.conflict !== "" ? row.conflict : null,
    };
  });
}

// Footer summary: the actual keys when every binding is usable, otherwise the
// honest count so an unbound or conflicted shortcut is never hidden.
export function shortcutFooter(state) {
  var rows = shortcutRows(state);
  if (rows.length === 0) return "";
  var usable = rows.filter(function (row) { return row.binding !== "" && row.conflict === null; });
  if (usable.length === rows.length) {
    return usable.map(function (row) { return row.binding + " " + (row.id || row.taskId); }).join(" \u00b7 ");
  }
  return usable.length + " of " + rows.length + " shortcuts configured";
}

export function strengthRows(state) {
  var selected = currentStrengthId(state);
  var tasks = nameMaps(state);
  return array(state?.surfaces?.strengths).filter(function (row) { return row && typeof row === "object"; }).map(function (row) {
    var id = String(row.id || "");
    var taskId = String(row.taskId || "");
    return {
      id: id,
      name: String(row.name || id || "Unnamed strength"),
      builtin: row.builtin === true,
      editable: row.builtin !== true,
      taskId: taskId,
      taskName: tasks.get(taskId) || (taskId || "Unknown task"),
      instructions: typeof row.instructions === "string" ? row.instructions : "",
      // UI-CONTRACT section 3: the host publishes availability. A missing flag is
      // not permission to run it (G6: placeholder + disabled).
      available: row.available === true,
      reason: typeof row.reason === "string" && row.reason !== ""
        ? row.reason
        : (row.available === false ? "the host reports this strength cannot run" : "the host did not report availability"),
      // The host publishes the selection; the settings leaf is the G6 fallback.
      selected: typeof row.selected === "boolean" ? row.selected : (selected !== null && id === selected),
    };
  });
}

export function templateRows(state) {
  var selected = currentTemplateId(state);
  var tasks = nameMaps(state);
  return array(state?.surfaces?.templates).filter(function (row) { return row && typeof row === "object"; }).map(function (row) {
    var id = String(row.id || "");
    var taskId = String(row.taskId || "");
    return {
      id: id,
      name: String(row.name || id || "Unnamed template"),
      builtin: row.builtin === true,
      editable: row.builtin !== true,
      taskId: taskId,
      taskName: taskId ? (tasks.get(taskId) || taskId) : "",
      instructions: typeof row.instructions === "string" ? row.instructions : "",
      available: row.available === true,
      reason: typeof row.reason === "string" && row.reason !== ""
        ? row.reason
        : (row.available === false ? "the host reports this template cannot run" : "the host did not report availability"),
      selected: typeof row.selected === "boolean" ? row.selected : (selected !== null && id === selected),
    };
  });
}

// Every surface the host reports as unavailable, with its reason, so Review can
// show the reason without a hover-only tooltip.
export function unavailableSurfaces(state) {
  var out = [];
  strengthRows(state).forEach(function (row) {
    if (!row.available) out.push({ kind: "strength", name: row.name, reason: row.reason });
  });
  templateRows(state).forEach(function (row) {
    if (!row.available) out.push({ kind: "template", name: row.name, reason: row.reason });
  });
  return out;
}

// Flash attention is stored as true/false/"auto" but presented as on/off/auto.
export function flashAttentionChoice(value) {
  if (value === true || value === "on" || value === "true") return "on";
  if (value === false || value === "off" || value === "false") return "off";
  return "auto";
}

export function hardwareDisplayValue(key, value) {
  if (key === "flash_attn") return flashAttentionChoice(value);
  return value === null || value === undefined ? "" : String(value);
}

export function flashAttentionPayload(choice) {
  if (choice === "on") return true;
  if (choice === "off") return false;
  return "auto";
}

// Read-only settings split into live values and absent leaves; absent leaves are
// collapsed by the UI instead of filling the page.
export function splitReadonly(rows) {
  var list = Array.isArray(rows) ? rows : [];
  return {
    present: list.filter(function (row) { return row.value !== null && row.value !== undefined; }),
    absent: list.filter(function (row) { return row.value === null || row.value === undefined; }),
  };
}

export function protectedTerms(state) {
  return array(get(state?.settings, "writing.protected_terms")).filter(function (term) { return typeof term === "string"; });
}

export function additionalInstructions(state) {
  var value = get(state?.settings, "writing.additional_instructions");
  return typeof value === "string" ? value : "";
}

// inspect.sampling[scope] = {requested, effective|null, note?}. effective holds what
// the engine actually applied on the last completed run; requested is what the user
// asked for. The settings document is the G6 fallback for requested only.
export function samplingRows(state, scope) {
  var target = scope === "chat" ? "chat" : "writing";
  var published = object(state?.sampling && state.sampling[target]);
  var requested = object(published.requested);
  var documentSampling = object(get(state?.settings, target + ".sampling"));
  var effective = object(published.effective);
  var note = typeof published.note === "string" && published.note !== "" ? published.note : "";
  return SAMPLING_KEYS.map(function (key) {
    var unwrapped = unwrap(key in requested ? requested[key] : documentSampling[key]);
    var effectiveValue = typeof effective[key] === "number" ? effective[key] : null;
    return {
      key: key,
      label: SAMPLING_LABELS[key],
      value: typeof unwrapped.value === "number" ? unwrapped.value : null,
      source: unwrapped.source,
      effective: effectiveValue,
      measured: effectiveValue !== null,
      effectiveText: effectiveValue !== null
        ? "Last measured: " + String(effectiveValue)
        : "Not yet measured" + (note ? " \u2014 " + note : "") + ".",
    };
  });
}

export function hardwareRows(state) {
  var hardware = object(get(state?.settings, "models.shared_hardware"));
  return HARDWARE_FIELDS.map(function (field) {
    var unwrapped = unwrap(hardware[field.key]);
    return {
      key: field.key,
      label: field.label,
      value: unwrapped.value === undefined ? null : unwrapped.value,
      source: unwrapped.source,
      note: field.key !== "context_size"
        ? "Preserved preference; this backend launcher does not apply it yet."
        : (unwrapped.source === "v1_value" ? "Imported V1 value; V2 has not applied a new policy." : ""),
    };
  });
}

export function modelPaths(state) {
  var executable = get(state?.settings, "backend.executable");
  var server = typeof executable === "string" ? executable : typeof executable?.path === "string" ? executable.path : "";
  var serverUnavailable = executable && typeof executable === "object" ? executable.unavailable === true : false;
  var correction = object(get(state?.settings, "models.correction"));
  var chatModel = object(get(state?.settings, "models.chat"));
  var preference = object(get(state?.settings, "backend.preference"));
  return {
    server: server,
    serverUnavailable: serverUnavailable,
    model: typeof correction.path === "string" ? correction.path : "",
    modelUnavailable: correction.unavailable === true,
    chatModel: typeof chatModel.path === "string" ? chatModel.path : "",
    chatModelUnavailable: chatModel.unavailable === true,
    recents: array(get(state?.settings, "models.recents")).map(function (row) {
      return {
        path: typeof row === "string" ? row : String(row?.path || ""),
        unavailable: row && typeof row === "object" ? row.unavailable === true : false,
      };
    }),
    preference: (function () {
      var requestedValue = typeof preference.requested === "string" && preference.requested !== ""
        ? preference.requested
        : null;
      var active = preference.active_on_this_platform === true;
      var detail = typeof preference.detail === "string" ? preference.detail : "";
      var requestedText = requestedValue === null ? "not set (default)" : requestedValue;
      var effectiveText;
      if (requestedValue === null) effectiveText = "not set (default)";
      else if (active) effectiveText = requestedValue + " (active on this platform)";
      else effectiveText = requestedValue + " (inactive on this platform" + (detail ? ": " + detail : ": this setting is inert on Windows") + ")";
      return {
        requested: requestedValue,
        active: active,
        detail: detail,
        requestedText: requestedText,
        effectiveText: effectiveText,
        text: "Requested: " + requestedText + "\nEffective: " + effectiveText,
      };
    })(),
  };
}

export const MODEL_CONTROL_ACTIONS = { load: "load", "model-unload": "unload", "model-restart": "restart" };

export function modelControlState(state) {
  var paths = modelPaths(state);
  var ready = availabilityModel(state).level === "ok";
  var usable = paths.server !== "" && paths.model !== "" && !paths.serverUnavailable && !paths.modelUnavailable;
  return {
    load: usable
      ? { enabled: true, reason: "" }
      : { enabled: false, reason: "Choose the llama.cpp server and the GGUF model before loading." },
    unload: ready
      ? { enabled: true, reason: "" }
      : { enabled: false, reason: "The model is not loaded." },
    restart: ready
      ? { enabled: true, reason: "" }
      : { enabled: false, reason: "The backend is not running; use Load model." },
  };
}

export function isSettable(state, path) {
  return Array.isArray(state?.settingsPaths) && state.settingsPaths.includes(path);
}

function readableLabel(segment) {
  var text = String(segment || "").replace(/_/g, " ").trim();
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : "Value";
}

export function readonlyRows(state) {
  var paths = array(state?.settingsReadonlyPaths);
  return paths.filter(function (path) { return typeof path === "string" && path !== ""; }).map(function (path) {
    var parts = path.split(".");
    var unwrapped = unwrap(get(state?.settings, path));
    return {
      path: path,
      group: parts.slice(0, -1).join(".") || "settings",
      label: readableLabel(parts[parts.length - 1]),
      value: unwrapped.value === undefined ? null : unwrapped.value,
      source: unwrapped.source,
      reason: READONLY_REASON,
    };
  });
}

export function generalModel(state) {
  var history = object(state?.history);
  var count = Number.isFinite(Number(history.count)) ? Number(history.count) : 0;
  var cap = Number.isFinite(Number(history.cap)) ? Number(history.cap) : 0;
  return {
    showWelcome: get(state?.settings, "general.show_welcome") === true,
    startupRequested: get(state?.settings, "general.startup_requested") === true,
    historyEnabled: history.enabled === true,
    historySummary: history.enabled === true
      ? formatCount(count) + " of " + formatCount(cap) + " corrections stored locally"
      : "Recording is off; " + formatCount(count) + " of " + formatCount(cap) + " records retained locally.",
    welcomeSettable: isSettable(state, "general.show_welcome"),
    startupSettable: isSettable(state, "general.startup_requested"),
  };
}

export function chatSettingsModel(state) {
  var chat = object(state?.chat);
  var sessionMode = get(state?.settings, "chat.session_mode");
  var modelPath = typeof chat.modelPath === "string" && chat.modelPath !== "" ? chat.modelPath : null;
  var fallbackPath = get(state?.settings, "models.chat.path");
  if (modelPath === null && typeof fallbackPath === "string" && fallbackPath !== "") modelPath = fallbackPath;
  return {
    available: chat.available === true,
    disabledReason: typeof chat.disabledReason === "string" ? chat.disabledReason : null,
    conversation: sessionMode !== "single",
    modeLabel: sessionMode === "single" ? "Single response \u00b7 each message starts fresh" : "Conversation \u00b7 remembers earlier messages",
    modelPath: modelPath,
    modelText: modelPath === null ? "Uses the correction model (inherit)" : "Chat model: " + modelPath,
    sampling: samplingRows(state, "chat"),
    pastingNote: "Chat never pastes or replaces text in another app; Copy is the only way its answer leaves this window.",
  };
}

export function importModel(state) {
  var data = object(state?.import);
  var counts = data.counts && typeof data.counts === "object" ? data.counts : null;
  var countLines = counts
    ? Object.keys(counts).map(function (key) { return key + ": " + String(counts[key]); })
    : [];
  return {
    sourcePath: typeof data.sourcePath === "string" && data.sourcePath !== "" ? data.sourcePath : null,
    lastOutcome: typeof data.lastOutcome === "string" ? data.lastOutcome : null,
    busy: data.busy === true,
    counts: counts,
    countLines: countLines,
    warnings: array(data.warnings).filter(function (warning) { return typeof warning === "string"; }),
    summary: data.lastOutcome
      ? "Last import: " + data.lastOutcome + (countLines.length ? " \u00b7 " + countLines.join(" \u00b7 ") : "")
      : "No import has run in this session.",
  };
}

export function updateModel(state) {
  var update = object(state?.update);
  var signature = typeof update.signatureStatus === "string" ? update.signatureStatus : "unknown";
  return {
    currentVersion: typeof update.currentVersion === "string" ? update.currentVersion : "unknown",
    availableVersion: typeof update.availableVersion === "string" ? update.availableVersion : null,
    stagedVersion: typeof update.stagedVersion === "string" ? update.stagedVersion : null,
    signatureStatus: signature,
    signatureText: signature === "unsigned"
      ? "Unsigned build. Windows may warn on first launch; staged archives are verified by checksum, not a signature."
      : "Signature status: " + signature,
    error: typeof update.error === "string" ? update.error : null,
    busy: update.busy === true,
    pendingStaging: array(update.pendingStaging).filter(function (item) { return typeof item === "string"; }),
    stagedText: typeof update.stagedVersion === "string" && update.stagedVersion !== ""
      ? "Staged update: " + update.stagedVersion + " (installing it stays an owner step this pass)"
      : array(update.pendingStaging).length > 0
        ? "Unverified staging folders present: " + array(update.pendingStaging).join(", ") + " (not a staged update)."
        : "No staged update payload.",
  };
}

export function diagnosticsModel(state) {
  return {
    enabled: state?.diagnostics === true,
    error: typeof state?.diagnosticError === "string" ? state.diagnosticError : null,
    sessionOnly: true,
  };
}

export function aboutModel(state) {
  var update = updateModel(state);
  var warning = typeof state?.hostWarning === "string" && state.hostWarning !== "" ? state.hostWarning : null;
  return {
    version: update.currentVersion,
    update: update,
    hostWarning: warning,
    // G10: local text only. No URL, nothing clickable, no network request.
    support: "Stet is a local-first writing tool. Support and release notes are described in the project README next to the installer.",
    limitations: [
      "Screen reader support is deferred in this pass; controls are keyboard reachable but not announced beyond native roles.",
      "Builds are unsigned, so Windows may warn on first launch.",
      "Development builds keep WebView data under the workspace .runtime directory; production uses %LOCALAPPDATA%.",
      "Custom templates can be added and edited but not deleted this pass.",
    ],
  };
}
