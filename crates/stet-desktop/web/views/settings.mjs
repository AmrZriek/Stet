// Settings render models. Every value comes from the inspect settings document,
// surfaces or host state; this module never reads files or calls the host.
import { formatCount, operationLine, availabilityReasonLabel } from "./format.mjs";

export const SETTINGS_PAGE_IDS = ["general", "shortcuts", "writing", "models", "chat", "about"];

const SAMPLING_KEYS = ["temperature", "top_k", "top_p", "min_p"];
const SAMPLING_LABELS = { temperature: "Temperature", top_k: "Top-K", top_p: "Top-P", min_p: "Min-P" };
const HARDWARE_FIELDS = [
  { key: "gpu_layers", label: "GPU layers" },
  { key: "context_size", label: "Context size" },
  { key: "flash_attn", label: "Flash attention" },
];
const READONLY_REASON = "Read-only here; the stored value is kept and cannot be changed on this screen.";
const DEVICE_VALUES = ["auto", "cpu", "cuda"];

function object(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}

function platformOf(state) {
  var platform = state?.platform;
  return platform === "macos" || platform === "windows" ? platform : "other";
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

function sentence(text) {
  return /[.!?]$/.test(text) ? text : text + ".";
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

// A GGUF is identified by its file name; every surface that has room for one path shows the
// full path, and every surface that does not needs this instead of a truncated prefix.
export function modelFileName(path) {
  var text = typeof path === "string" ? path.trim() : "";
  if (text === "") return "";
  var parts = text.split(/[\\/]/);
  var base = (parts[parts.length - 1] || "").replace(/\.gguf$/i, "");
  if (!/^stetlm(?:[-_ ]|$)/i.test(base)) return base;
  // Older local StetLM files carried an internal R2 marker and lowercase names;
  // show the public product name without changing the file on disk.
  var cleaned = base.replace(/(^|[-_ ])r2(?:[-_ ]?ep\d+)?(?=$|[-_ ])/gi, "$1");
  var tokens = cleaned.split(/[-_ ]+/).filter(Boolean);
  var pretty = tokens.map(function(token) {
    if (/^stetlm$/i.test(token)) return "StetLM";
    if (/^\d+(?:\.\d+)?[bm]$/i.test(token)) return token.toUpperCase();
    if (/^(ud|q\d+|k|xl|bf16|imatrix)$/i.test(token)) return token.toUpperCase();
    return token;
  }).join(" ");
  return pretty.replace(/\bQ(\d+)\s+(\d+)\b/g, "Q$1_$2");
}

export function availabilityModel(state) {
  var availability = typeof state?.availability === "string" ? state.availability : null;
  var reason = availabilityReasonLabel(typeof state?.availabilityReason === "string" ? state.availabilityReason : null);
  if (reason === "") reason = null;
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

// One sentence for a first run: the two choices the owner has to make, in the
// order the Models page makes them.
export const SETUP_SENTENCE = "Choose a local server and a GGUF model, then press Load model.";

// One failure, one place. The host's engine reason is a full sentence ("The selected server
// does not support this model's architecture ..."), so putting it in the badge, the status
// line and the alert printed the same 200 characters three times on one screen. The alert
// owns the sentence; the badge keeps the state word and only carries a reason the alert does
// not already say; the status line survives only when it adds something the reader cannot
// already see. Callers that show a badge use `badgeReason`; callers without one (Welcome)
// fall back to it for their single line.
export function hardwareCpuDegraded(state) {
  var hardware = object(state?.hardware);
  var observed = object(hardware.observed);
  if (observed.status === "unknown" || Object.keys(observed).length === 0) return false;
  var requested = object(hardware.requested);
  if (requested.device === "cpu") return false;
  if (observed.fell_back_to_cpu === true || observed.live_gpu_active === false || hardware.cpu_degraded === true) {
    return true;
  }
  var launched = object(hardware.launched);
  return observed.placement === "cpu"
    && (requested.device === "cuda" || (typeof launched.device === "string" && launched.device.startsWith("CUDA")));
}

export function cpuDegradedReason(state) {
  if (availabilityModel(state).level !== "ok" || !hardwareCpuDegraded(state)) return "";
  return "Running on CPU instead of your GPU. Press Load model or Restart local server to retry GPU acceleration.";
}

export function modelNotices(state, now) {
  var availability = availabilityModel(state);
  var operation = modelOperationModel(state, now);
  var failure = operation.failure || "";
  var cpuWarning = cpuDegradedReason(state);
  var reason = availability.reason || "";
  var failureText = failure.toLowerCase();
  var badgeReason = reason !== "" && (failureText === "" || failureText.indexOf(reason.toLowerCase()) === -1) ? reason : null;
  var status = operation.status || (typeof state?.modelStatus === "string" ? state.modelStatus : "") || "";
  var statusKey = status.replace(/\.$/, "").trim().toLowerCase();
  // A status that is the state word ("Model ready") or is contained in the failure sentence
  // tells the owner nothing new. A status carrying extra guidance (a retry instruction) is
  // longer than the failure, so containment fails and the line stays.
  var repeats = statusKey !== ""
    && (statusKey === availability.text.toLowerCase() || (failureText !== "" && failureText.indexOf(statusKey) !== -1));
  return {
    availability: availability,
    badgeReason: badgeReason,
    status: repeats ? "" : status,
    failure: failure,
    cpuWarning: cpuWarning,
    cancellable: operation.cancellable,
  };
}

// The host publishes operationPhase (a finished name) and operationStartedAt
// (epoch ms). This model only adds measured elapsed time and the last failure;
// it never invents a percentage, a phase name, or a remaining-time estimate.
export function modelOperationModel(state, now) {
  var data = state || {};
  var phase = typeof data.operationPhase === "string" && data.operationPhase !== "" ? data.operationPhase : null;
  var status = operationLine(phase, data.operationStartedAt, now);
  var failure = null;
  var record = data.lastFailure && typeof data.lastFailure === "object" && !Array.isArray(data.lastFailure) ? data.lastFailure : null;
  // A successful operation states its result in modelStatus; an old failure
  // underneath it would contradict the status line.
  if (record && typeof record.reason === "string" && record.reason !== "" && availabilityModel(data).level !== "ok") {
    failure = record.reason;
  }
  return {
    phase: phase,
    status: status,
    failure: failure,
    // The file picker is a native modal dialog the worker cannot interrupt; offering Cancel
    // there would produce a button that can only report "close the picker first". The host
    // names the operation and the phase separately ("choose_model" / "Choosing a file"), so
    // match either rather than relying on an internal code that is never published as a phase.
    cancellable: phase !== null && data.busy === true
      && data.operationName !== "choose_model" && data.operationName !== "choose_server"
      && phase !== "Choosing a file",
  };
}

function nameMaps(state) {
  var tasks = new Map();
  array(state?.surfaces?.tasks).forEach(function (item) {
    if (item && item.id) tasks.set(String(item.id), String(item.name || item.id));
  });
  return tasks;
}

// writing.default_strength is the persisted selection (UI-CONTRACT section 14 G4);
// writing.default_task is provenance from an older profile and must never drive this.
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
    var taskName = typeof row.taskName === "string" && row.taskName !== "" ? row.taskName : (tasks.get(taskId) || (taskId || "Unknown task"));
    return {
      id: String(row.id || ""),
      binding: String(row.binding || ""),
      mode: mode,
      modeLabel: mode === "silent" ? "Apply corrected text silently" : "Open review",
      taskId: taskId,
      taskName: taskName,
      taskKind: typeof row.taskKind === "string" ? row.taskKind : "",
      // The host publishes availability; an absent flag keeps older payloads usable.
      taskAvailable: row.taskAvailable !== false,
      taskReason: typeof row.taskReason === "string" && row.taskReason !== "" ? row.taskReason : null,
      conflict: typeof row.conflict === "string" && row.conflict !== "" ? row.conflict : null,
    };
  });
}

// The Correction select lists built-in task ids plus custom strengths/templates. A
// built-in strength/template id is already a task id and appears once; an id shared by
// both custom lists is refused rather than silently choosing one.
export function shortcutChoices(state) {
  var choices = [];
  var seen = new Set();
  function add(id, name, kind, available, reason) {
    var value = String(id || "");
    if (!value || seen.has(value)) return;
    seen.add(value);
    choices.push({
      id: value,
      name: String(name || value),
      kind: kind,
      available: available !== false,
      reason: typeof reason === "string" && reason !== "" ? reason : null,
    });
  }
  array(state?.surfaces?.tasks).forEach(function (row) {
    if (!row || !row.id) return;
    // Built-in task options stay selectable exactly as before; the capture/save gate
    // publishes a policy reason instead of silently removing an existing id.
    add(row.id, row.name, "task", true, null);
  });
  var strengths = array(state?.surfaces?.strengths).filter(function (row) {
    return row && row.builtin !== true && row.id;
  });
  var templates = array(state?.surfaces?.templates).filter(function (row) {
    return row && row.builtin !== true && row.id;
  });
  strengths.forEach(function (row) {
    var id = String(row.id);
    if (seen.has(id)) return;
    var shared = templates.some(function (template) { return String(template.id) === id; });
    if (shared) {
      add(id, row.name, "ambiguous", false,
        "This id names both a custom strength and a custom template. Rename one in Settings \u00b7 Writing before using it in a shortcut.");
      return;
    }
    add(id, row.name, "strength", row.available === true,
      typeof row.reason === "string" && row.reason !== "" ? row.reason : (row.available === true ? null : "the host did not report availability"));
  });
  templates.forEach(function (row) {
    add(row.id, row.name, "template", row.available === true,
      typeof row.reason === "string" && row.reason !== "" ? row.reason : (row.available === true ? null : "the host did not report availability"));
  });
  return choices;
}

// Footer summary: the actual keys when every binding is usable, otherwise the
// honest count so an unbound, conflicted or unrunnable shortcut is never hidden.
export function shortcutFooter(state) {
  var rows = shortcutRows(state);
  if (rows.length === 0) return "";
  var usable = rows.filter(function (row) {
    return row.binding !== "" && row.conflict === null && row.taskAvailable !== false;
  });
  if (usable.length === rows.length) {
    return usable.map(function (row) {
      var label = /^custom-\d+$/.test(row.id) ? (row.taskName || row.taskId) : (row.id || row.taskId);
      return row.binding + " " + label;
    }).join(" \u00b7 ");
  }
  // "Configured" read as "nothing is set" when keys were stored but the OS had not granted
  // them yet; the count is about what is live.
  return usable.length + " of " + rows.length + " shortcuts active";
}

// A long host reason is shown as its first complete clause so the row stays
// readable at the shipped window size; the full text remains the row's tooltip
// and is never shortened in the Review unavailable-surface line.
export function conciseReason(reason, limit) {
  var text = typeof reason === "string" ? reason.trim() : "";
  if (text === "") return "";
  var max = typeof limit === "number" && limit >= 30 ? limit : 110;
  var end = text.search(/[.!?;:](?:\s|$)/);
  var first = end >= 24 ? text.slice(0, end + 1) : text;
  if (/[:;]$/.test(first)) first = first.slice(0, -1) + ".";
  if (first.length > max) {
    var clipped = first.slice(0, max - 1);
    var space = clipped.lastIndexOf(" ");
    if (space >= 24) clipped = clipped.slice(0, space);
    first = clipped.replace(/[.,;:!?]$/, "") + "\u2026";
  }
  return first;
}

function reasonOf(row, fallback) {
  return typeof row.reason === "string" && row.reason !== ""
    ? row.reason
    : fallback;
}

export function strengthRows(state) {
  var selected = currentStrengthId(state);
  var tasks = nameMaps(state);
  return array(state?.surfaces?.strengths).filter(function (row) { return row && typeof row === "object"; }).map(function (row) {
    var id = String(row.id || "");
    var taskId = String(row.taskId || "");
    var reason = reasonOf(row, row.available === false
      ? "the host reports this strength cannot run"
      : "the host did not report availability");
    return {
      id: id,
      name: String(row.name || id || "Unnamed strength"),
      builtin: row.builtin === true,
      editable: true,
      defaultInstructions: typeof row.defaultInstructions === "string" ? row.defaultInstructions : null,
      defaultName: typeof row.defaultName === "string" ? row.defaultName : null,
      taskId: taskId,
      taskName: tasks.get(taskId) || (taskId || "Unknown task"),
      instructions: typeof row.instructions === "string" ? row.instructions : "",
      // UI-CONTRACT section 3: the host publishes availability. A missing flag is
      // not permission to run it (G6: placeholder + disabled).
      available: row.available === true,
      reason: reason,
      reasonShort: conciseReason(reason),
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
    var reason = reasonOf(row, row.available === false
      ? "the host reports this template cannot run"
      : "the host did not report availability");
    return {
      id: id,
      name: String(row.name || id || "Unnamed template"),
      builtin: row.builtin === true,
      editable: true,
      defaultInstructions: typeof row.defaultInstructions === "string" ? row.defaultInstructions : null,
      defaultName: typeof row.defaultName === "string" ? row.defaultName : null,
      taskId: taskId,
      taskName: taskId ? (tasks.get(taskId) || taskId) : "",
      instructions: typeof row.instructions === "string" ? row.instructions : "",
      available: row.available === true,
      reason: reason,
      reasonShort: conciseReason(reason),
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
        ? "Last sent: " + String(effectiveValue) + ". Backend effective value is not reported."
        : sentence("No request sent yet" + (note ? " \u2014 " + note : "")),
    };
  });
}

// One group-level sentence replaces four identical per-field "Not yet measured"
// helpers. Per-field measured values still render beside their input.
export function samplingNote(state, scope) {
  var rows = samplingRows(state, scope);
  if (rows.length === 0 || rows.some(function (row) { return row.measured; })) return "";
  var target = scope === "chat" ? "chat" : "writing";
  var published = object(state?.sampling && state.sampling[target]);
  var note = typeof published.note === "string" && published.note !== "" ? published.note : "";
  return sentence("No request sent yet" + (note ? " \u2014 " + note : ""));
}

// A model buffer size is reported by the backend in MiB with two decimals. One
// unit for the settings prose, never a raw byte count.
function modelBytesLabel(bytes) {
  if (typeof bytes !== "number" || !(bytes > 0)) return "";
  var mib = bytes / 1048576;
  return mib >= 1024 ? (mib / 1024).toFixed(1) + " GiB" : Math.round(mib) + " MiB";
}

// Device is shared by correction and chat; GPU layers/flash stay per-model leaves. The three
// states are deliberately distinct: saved request, resolved launch flags, and backend report.
export function backendDeviceModel(state) {
  var raw = get(state?.settings, "backend.device");
  if (raw === undefined) raw = "auto";
  var requested = typeof raw === "string" && DEVICE_VALUES.includes(raw) ? raw : null;
  var hardware = object(state?.hardware);
  var launched = object(hardware.launched);
  var observed = object(hardware.observed);
  var error = typeof hardware.error === "string" && hardware.error !== "" ? hardware.error : null;
  var notes = {
    auto: "Auto lets the server choose. Requested layers and Flash Attention are sent; no GPU use is claimed.",
    cpu: "CPU launches the server with no offload (0 GPU layers) and Flash Attention off. Your stored GPU-layer and Flash Attention requests stay saved.",
    cuda: "CUDA uses a device the server actually reports. If none is available, the launch runs on CPU and the saved request stays.",
  };
  var requestedText = requested === null
    ? "Unsupported stored value: " + String(raw)
    : requested.toUpperCase();
  var note = requested === null
    ? "This build does not understand the stored device value, so it is preserved and no device is launched from it."
    : notes[requested];
  var launchedText = launched.status === "launched"
    ? "Server launch: " + (typeof launched.device === "string" ? launched.device : "Auto")
      + ", GPU layers " + (launched.gpu_layers === null || launched.gpu_layers === undefined ? "Auto" : String(launched.gpu_layers))
      + ", Flash Attention " + (typeof launched.flash_attention === "string" ? launched.flash_attention : "unknown") + "."
    : "Local server launch: not reported.";
  var observedText;
  if (observed.status === "observed") {
    var facts = [];
    if (observed.layers_on_gpu !== null && observed.layers_on_gpu !== undefined) {
      facts.push(String(observed.layers_on_gpu) + (observed.total_layers !== null && observed.total_layers !== undefined ? "/" + String(observed.total_layers) : "") + " layers on GPU");
    }
    // A layer count alone hides a hybrid launch: MoE expert tensors can stay in
    // system memory while every layer counts as offloaded. Report the split.
    var gpuBytes = modelBytesLabel(observed.gpu_model_bytes);
    if (gpuBytes) facts.push(gpuBytes + " in device memory");
    var cpuBytes = modelBytesLabel(observed.cpu_model_bytes);
    if (cpuBytes) facts.push(cpuBytes + " in system memory");
    if (typeof observed.device === "string") facts.push("device " + observed.device);
    else if (observed.mixed === true && Array.isArray(observed.devices) && observed.devices.length > 0) {
      facts.push("mixed devices " + observed.devices.join(", "));
    }
    if (typeof observed.flash_attention === "string") facts.push("Flash Attention " + observed.flash_attention);
    if (typeof observed.flash_note === "string" && observed.flash_note !== "") facts.push(observed.flash_note);
    observedText = "Local server reported: " + (facts.length ? facts.join("; ") : "startup hardware facts") + ".";
  } else {
    observedText = "Local server report: unknown. No GPU execution or Flash Attention use is claimed.";
  }
  return {
    requested: requested,
    rawRequested: typeof raw === "string" ? raw : null,
    requestedText: requestedText,
    launched: launched,
    observed: observed,
    launchedText: launchedText,
    observedText: observedText,
    error: error,
    note: error ? sentence(note + " " + error) : sentence(note),
  };
}

export function hardwareRows(state) {
  var hardware = object(get(state?.settings, "models.shared_hardware"));
  var device = backendDeviceModel(state);
  return HARDWARE_FIELDS.map(function (field) {
    var unwrapped = unwrap(hardware[field.key]);
    var value = unwrapped.value === undefined ? null : unwrapped.value;
    var note = field.key === "context_size" ? "Requested context; the server reports its measured capacity."
      : "Sent on the next model load. Actual GPU execution has not been measured.";
    if (unwrapped.source === "v1_value") {
      if (field.key === "gpu_layers" && (value === 99 || value === 999)) {
        note = "Stored V1 value " + value + " is preserved; V2 requests Auto on the next load.";
        value = null;
      } else if (field.key === "flash_attn" && value === true) {
        note = "Stored V1 true is preserved; V1 requested Auto, so V2 requests Auto on the next load.";
        value = "auto";
      } else {
        note = "Stored V1 value preserved. " + note;
      }
    }
    if (device.requested === "cpu" && (field.key === "gpu_layers" || field.key === "flash_attn")) {
      note = "Stored request; the CPU launch applies " + (field.key === "gpu_layers" ? "0 GPU layers" : "Flash Attention Off") + ". The saved value stays here for a later device change.";
    }
    return {
      key: field.key,
      label: field.label,
      value: value,
      source: unwrapped.source,
      note: note,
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

const MIN_IDLE_SECONDS = 30;
const MAX_IDLE_SECONDS = 86400;
const IDLE_DEFAULTS = { correction: 300, chat: 60 };

/** The range the host accepts for an idle period, in whole seconds. */
export const IDLE_SECONDS_RANGE = { min: MIN_IDLE_SECONDS, max: MAX_IDLE_SECONDS };

function effectiveIdle(scope, value) {
  var number = Number(value);
  if (!Number.isFinite(number)) return IDLE_DEFAULTS[scope] || IDLE_DEFAULTS.correction;
  return Math.min(MAX_IDLE_SECONDS, Math.max(MIN_IDLE_SECONDS, Math.round(number)));
}

/**
 * The lifecycle choices for one scope. Autoload is correction-only: Chat is always loaded by
 * its first message. The idle period is reported as the runtime applies it, so an imported
 * value outside the accepted range shows the clamped period that will actually run.
 */
export function lifecycleModel(state, scope) {
  var scopeSettings = object(get(state?.settings, "models." + scope));
  var correction = scope !== "chat";
  return {
    scope: scope,
    autoload: correction ? scopeSettings.autoload !== false : false,
    keepLoaded: correction ? scopeSettings.keep_loaded !== false : scopeSettings.keep_loaded === true,
    idleSeconds: effectiveIdle(scope, scopeSettings.idle_seconds),
    autoloadSettable: correction && isSettable(state, "models." + scope + ".autoload"),
    keepSettable: isSettable(state, "models." + scope + ".keep_loaded"),
    idleSettable: isSettable(state, "models." + scope + ".idle_seconds"),
  };
}

export function hasAdmittedReview(state) {
  return Number(state?.job || 0) !== 0
    && typeof state?.corrected === "string"
    && state?.delivery?.outcome !== "verified"
    && state?.delivery?.outcome !== "applied";
}

export function modelControlState(state) {
  var paths = modelPaths(state);
  var ready = availabilityModel(state).level === "ok";
  var cpuDegraded = ready && hardwareCpuDegraded(state);
  var usable = paths.server !== "" && paths.model !== "" && !paths.serverUnavailable && !paths.modelUnavailable;
  var blocked = state?.busy === true || state?.chat?.busy === true || ["Loading", "Stopping"].includes(state?.availability);
  if (blocked) {
    var unavailable = { enabled: false, reason: "Wait for the current operation to finish or cancel it." };
    return { load: unavailable, unload: unavailable, restart: unavailable };
  }
  var reviewing = hasAdmittedReview(state);
  return {
    load: (ready && !cpuDegraded) ? { enabled: false, reason: "The model is already loaded." }
      : reviewing ? { enabled: false, reason: "Close the open review before loading another model." } : usable
      ? { enabled: true, reason: "" }
      : { enabled: false, reason: SETUP_SENTENCE },
    unload: ready
      ? { enabled: true, reason: "" }
      : { enabled: false, reason: "The model is not loaded." },
    restart: reviewing ? { enabled: false, reason: "Close the open review before restarting the model." } : ready
      ? { enabled: true, reason: "" }
      : { enabled: false, reason: "No model is loaded; press Load model." },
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
      reason: path.startsWith("models.shared_hardware.") || path === "models.chat.hardware_overrides" || path.startsWith("inference.")
        ? "Preserved only; this advanced value is not applied. The actual launch and request payload show every value Stet sends."
        : READONLY_REASON,
    };
  });
}

export function generalModel(state) {
  var history = object(state?.history);
  var startup = object(state?.startup);
  var count = Number.isFinite(Number(history.count)) ? Number(history.count) : 0;
  var cap = Number.isFinite(Number(history.cap)) ? Number(history.cap) : 0;
  return {
    showWelcome: get(state?.settings, "general.show_welcome") === true,
    startupRequested: get(state?.settings, "general.startup_requested") === true,
    startupChecked: startup.effective === true,
    startupReason: typeof startup.reason === "string" ? startup.reason : "Startup has not been checked.",
    historyEnabled: history.enabled === true,
    // History keeps a fixed window: an entry ceiling and a byte ceiling, oldest dropped first.
    historySummary: history.enabled === true
      ? formatCount(count) + " of " + formatCount(cap) + " stored locally (8 MiB limit)"
      : "Recording is off; " + formatCount(count) + " of " + formatCount(cap) + " retained locally.",
    welcomeSettable: isSettable(state, "general.show_welcome"),
    startupSettable: isSettable(state, "general.startup_requested") && ["enabled", "disabled", "stale", "windows_disabled"].includes(startup.status),
    startupCanReplace: isSettable(state, "general.startup_requested") && startup.status === "conflict" && startup.canReplace === true && typeof startup.registered === "string" && startup.registered.length > 0,
    startupRegistered: typeof startup.registered === "string" ? startup.registered : null,
  };
}

export function chatSettingsModel(state) {
  var chat = object(state?.chat);
  var sessionMode = get(state?.settings, "chat.session_mode");
  var modelPath = typeof chat.modelPath === "string" && chat.modelPath !== "" ? chat.modelPath : null;
  var fallbackPath = get(state?.settings, "models.chat.path");
  if (modelPath === null && typeof fallbackPath === "string" && fallbackPath !== "") modelPath = fallbackPath;
  var correctionPath = get(state?.settings, "models.correction.path");
  return {
    available: chat.available === true,
    canChangeMode: chat.busy !== true && state?.workerAlive !== false,
    disabledReason: typeof chat.disabledReason === "string" ? chat.disabledReason : null,
    conversation: sessionMode !== "single",
    modeLabel: sessionMode === "single" ? "Single response \u00b7 each message starts fresh" : "Conversation \u00b7 remembers earlier messages",
    modelPath: modelPath,
    // A separate model is its own process with its own lifecycle; the same file or an empty
    // path inherits the correction process, which already has the controls above.
    separate: modelPath !== null && modelPath !== (typeof correctionPath === "string" ? correctionPath : null),
    modelText: modelPath === null ? "Uses the correction model (inherit)" : "Chat model: " + modelPath,
    sampling: samplingRows(state, "chat"),
    pastingNote: "Chat never pastes or replaces text in another app; Copy is the only way its answer leaves this window.",
  };
}

export function updateModel(state) {
  var update = object(state?.update);
  var platform = platformOf(state);
  var signature = typeof update.signatureStatus === "string" ? update.signatureStatus : "unknown";
  var phase = typeof update.phase === "string" ? update.phase : "idle";
  var staged = typeof update.stagedVersion === "string" ? update.stagedVersion : null;
  var available = typeof update.availableVersion === "string" ? update.availableVersion : null;
  var installedVersion = typeof update.installedVersion === "string" ? update.installedVersion : null;
  var pendingStaging = array(update.pendingStaging).filter(function (item) { return typeof item === "string"; });
  var unsignedText = platform === "macos"
    ? "Unsigned build. macOS may block it until you open it from Finder; a staged archive is not release-verified."
    : "Unsigned build. Windows may warn on first launch; a staged archive is not release-verified.";
  var stagedText = "No staged update payload.";
  if (phase === "checking") stagedText = "Checking the latest Stet release\u2026";
  else if (phase === "available" && available !== null) stagedText = "Update " + available + " is available. Download and install it to verify and prepare it.";
  else if (phase === "downloading") stagedText = "Downloading and verifying update" + (available ? " " + available : "") + "\u2026";
  else if (phase === "installing") stagedText = "Installing the verified update\u2026";
  else if (phase === "restarting") stagedText = "Restarting Stet\u2026";
  else if (phase === "up-to-date") stagedText = "Stet is up to date (" + (installedVersion || update.currentVersion || "unknown") + ").";
  else if (phase === "not-published") stagedText = "The latest Stet release has no macOS update archive yet.";
  else if (staged !== null && staged !== "") stagedText = "Staged update: " + staged + " \u00b7 verified; ready to install.";
  else if (pendingStaging.length > 0) stagedText = "Unverified staging folders present: " + pendingStaging.join(", ") + " (not a staged update).";
  return {
    phase: phase,
    currentVersion: typeof update.currentVersion === "string" ? update.currentVersion : "unknown",
    installedVersion: installedVersion,
    availableVersion: available,
    stagedVersion: staged,
    signatureStatus: signature,
    signatureText: signature === "unsigned"
      ? unsignedText
      : signature === "unknown"
        ? "Signature status: no staged payload has been verified in this session."
        : "Signature status: " + signature,
    error: typeof update.error === "string" ? update.error : null,
    busy: update.busy === true,
    restartRequired: update.restartRequired === true || phase === "restart-required",
    canInstall: ((staged !== null && phase === "staged") || (phase === "available" && available !== null)) && update.busy !== true,
    canRestart: update.restartRequired === true || phase === "restart-required",
    canRollback: typeof update.canRollback === "boolean" ? update.canRollback : !!installedVersion,
    pendingStaging: pendingStaging,
    pointerPartial: typeof update.pointerPartial === "string" ? update.pointerPartial : null,
    stagedText: stagedText,
  };
}

export function diagnosticsModel(state) {
  return {
    enabled: state?.diagnostics === true,
    redactText: state?.settings?.diagnostics?.redact_text !== false,
    error: typeof state?.diagnosticError === "string" ? state.diagnosticError
      : typeof state?.routineLogError === "string" ? state.routineLogError : null,
    sessionOnly: false,
  };
}

export function aboutModel(state) {
  var update = updateModel(state);
  var warning = typeof state?.hostWarning === "string" && state.hostWarning !== "" ? state.hostWarning : null;
  var mac = platformOf(state) === "macos";
  return {
    version: update.currentVersion,
    update: update,
    hostWarning: warning,
    support: "If Stet helps your writing, you can support its development on Ko-fi.",
    limitations: mac ? [
      "Screen reader support is deferred; controls are keyboard reachable but not announced beyond native roles.",
      "macOS builds are ad-hoc signed and not notarized. On first launch, right-click Stet in Finder and choose Open; after an update, grant Accessibility again for the new version.",
      "Stet uses macOS Accessibility for selected text and global shortcuts. On macOS 26 and later, enable it in System Settings \u2192 Privacy & Security \u2192 Device Control and Data Access; on older releases, in Privacy & Security \u2192 Accessibility.",
      "Development builds keep WebView data under the workspace .runtime directory; production uses ~/Library/Application Support/Stet/V2.",
      "Custom strengths and templates can be added and edited, but not deleted yet.",
    ] : [
      "Screen reader support is deferred; controls are keyboard reachable but not announced beyond native roles.",
      "Builds are unsigned, so Windows may warn on first launch.",
      "Development builds keep WebView data under the workspace .runtime directory; production uses %LOCALAPPDATA%.",
      "Custom strengths and templates can be added and edited, but not deleted yet.",
    ],
  };
}

export function downloadSize(value) {
  var bytes = Number(value);
  if (!Number.isFinite(bytes) || bytes < 0) return "size unknown";
  if (bytes >= 1e9) return (bytes / 1e9).toFixed(2) + " GB";
  if (bytes >= 1e6) return (bytes / 1e6).toFixed(1) + " MB";
  if (bytes >= 1e3) return (bytes / 1e3).toFixed(1) + " KB";
  return String(bytes) + " B";
}

export function downloadOptionLabel(entry) {
  if (!entry || typeof entry !== "object") return "";
  return String(entry.name || entry.id || "")
    + (entry.recommended ? " \u00b7 Recommended" : "")
    + " \u00b7 " + downloadSize(entry.bytes);
}

export function setupMissing(state) {
  state = object(state);
  var availability = typeof state.availability === "string" ? state.availability : "";
  var paths = modelPaths(state);
  var missing = availability === "Missing";
  var missingServer = missing ? (!paths.server || paths.serverUnavailable) : false;
  var missingModel = missing ? (!paths.model || paths.modelUnavailable) : false;
  var readyToLoad = !missing
    && Boolean(paths.server) && !paths.serverUnavailable
    && Boolean(paths.model) && !paths.modelUnavailable
    && availability === "Unloaded"
    && state.busy !== true
    && object(state.chat).busy !== true;
  return {
    missing: missing,
    missingServer: missingServer,
    missingModel: missingModel,
    readyToLoad: readyToLoad,
  };
}

export function downloadModel(state) {
  state = object(state);
  var catalog = object(state.downloadCatalog);
  var transfer = object(state.download);
  var entries = function (value) { return Array.isArray(value) ? value.filter(function (item) { return item && typeof item.id === "string"; }) : []; };
  var active = state.busy === true && ["starting", "downloading", "extracting", "verified"].includes(transfer.status);
  var reason = typeof state.downloadBlockedReason === "string" && state.downloadBlockedReason ? state.downloadBlockedReason
    : state.busy === true || object(state.chat).busy === true ? "Wait for the current operation to finish."
    : Number(state.job || 0) !== 0 ? "Close the open review before selecting other files."
    : ["Ready", "Loading", "Stopping"].includes(state.availability) ? "Unload the model before selecting other files." : "";
  var received = Number(transfer.receivedBytes);
  var total = Number(transfer.totalBytes);
  received = Number.isFinite(received) && received >= 0 ? received : 0;
  total = Number.isFinite(total) && total > 0 ? total : 0;
  var text = "Choose a local server or a model to download. Large models need enough free disk space for the download and the files kept afterwards.";
  if (active) {
    text = transfer.status === "extracting" ? "Extracting " + String(transfer.name || "local server") + ". Completed and partial files are kept if cancelled."
      : transfer.status === "verified" ? "Files verified. Saving the selection…"
      : transfer.status === "starting" ? "Preparing the download…"
      : "Receiving and checking " + String(transfer.name || "file") + ": " + downloadSize(received) + " / " + downloadSize(total) + ".";
    if (state.cancelled === true) text = "Cancellation requested. Waiting for the download to stop; files will be kept and not selected.";
  } else if (transfer.status === "complete") text = "Files verified and selected. Load the model to check compatibility.";
  else if (transfer.status === "cancelled") text = "Download cancelled. Files were kept; the selection was not changed.";
  else if (transfer.status === "error") text = "Download stopped. " + String(transfer.error || "Try again or choose a local file.");
  else if (!active && reason) text = reason;
  return { backends: entries(catalog.backends), models: entries(catalog.models), active: active,
    canStart: !reason, reason: reason, canCancel: active && state.cancelled !== true,
    received: received, total: total, text: text };
}
