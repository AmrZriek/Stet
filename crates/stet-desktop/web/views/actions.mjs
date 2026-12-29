// The frozen action/command vocabulary of crates/stet-desktop/UI-CONTRACT.md sections 4-5.
// Every UI intent funnels through here so a renamed payload fails in node --test,
// not silently at the native boundary.
export const CONTRACT_ACTIONS = Object.freeze([
  "choose_server", "choose_model", "load", "cancel", "rerun", "correct_each_line", "retry", "undo", "discard",
  "replace", "keep", "edit", "copy", "copy_original", "copy_change", "open_help",
  "settings_set", "settings_reset", "shortcut_add", "shortcut_set", "shortcut_reset", "shortcut_remove",
  "strength_select", "strength_upsert", "template_select", "template_upsert",
  "chat_model_set", "protected_term_add", "protected_term_remove",
  "additional_instructions_set", "sampling_set", "paths_set", "recents_use", "hardware_set",
  "model_unload", "model_restart",
  "download_start", "sampling_preset",
  "chat_send", "chat_cancel", "chat_mode_set", "chat_clear",
  "history_enable", "history_clear", "history_open", "history_close",
  "update_check", "update_stage", "update_install", "update_restart", "update_rollback", "update_recover",
  "welcome_dismiss", "open_view",
  "clipboard_restore", "clipboard_keep",
  "keep_all", "startup_replace",
]);

export const COMMANDS = Object.freeze([
  "inspect", "clipboard_copy", "set_diagnostics",
  "choose_update_archive", "export_diagnostics", "open_logs", "open_project_link",
]);

const SAMPLING_KEYS = ["temperature", "top_k", "top_p", "min_p"];
const HARDWARE_KEYS = ["gpu_layers", "context_size", "flash_attn", "device"];

function asText(value) {
  return typeof value === "string" ? value : "";
}

function requiredText(args, key, label) {
  var value = asText(args && args[key]).trim();
  if (!value) throw new Error((label || key) + " is required");
  return value;
}

function oneOf(value, allowed, label) {
  if (!allowed.includes(value)) throw new Error("Unsupported " + label + ": " + String(value));
  return value;
}

function has(args, key) {
  return Object.prototype.hasOwnProperty.call(args || {}, key);
}

// Validate and normalise one payload. This checks the frozen shape only:
// the host still owns semantic validation (paths, conflicts, existence).
function payload(name, args) {
  var input = args && typeof args === "object" ? args : {};
  switch (name) {
    case "correct_each_line": return {};
    case "download_start": return {
      kind: oneOf(input.kind, ["backend", "model"], "download kind"),
      id: requiredText(input, "id", "catalog artifact"),
    };
    case "settings_set": {
      var path = requiredText(input, "path", "settings path");
      if (!has(input, "value")) throw new Error("settings value is required");
      return { path: path, value: input.value };
    }
    case "settings_reset": return { section: requiredText(input, "section", "section") };
    case "shortcut_set": return {
      id: requiredText(input, "id", "shortcut id"),
      binding: requiredText(input, "binding", "binding"),
      mode: oneOf(input.mode, ["panel", "silent"], "shortcut mode"),
      taskId: requiredText(input, "taskId", "task"),
    };
    case "shortcut_add": return {
      binding: requiredText(input, "binding", "binding"),
      mode: oneOf(input.mode, ["panel", "silent"], "shortcut mode"),
      taskId: requiredText(input, "taskId", "task"),
    };
    case "shortcut_reset": return { id: requiredText(input, "id", "shortcut id") };
    case "shortcut_remove": return { id: requiredText(input, "id", "shortcut id") };
    case "strength_select": return { id: requiredText(input, "id", "strength id") };
    case "strength_upsert": {
      var sid = asText(input.id).trim();
      var strength = {
        name: requiredText(input, "name", "name"),
        taskId: requiredText(input, "taskId", "task"),
        instructions: asText(input.instructions),
      };
      if (sid) strength.id = sid;
      return strength;
    }
    case "template_upsert": {
      var tid = asText(input.id).trim();
      var template = {
        name: requiredText(input, "name", "name"),
        instructions: asText(input.instructions),
      };
      if (tid) template.id = tid;
      return template;
    }
    case "template_select": return { id: requiredText(input, "id", "template id") };
    case "chat_model_set":
      if (!has(input, "path")) throw new Error("chat model path is required");
      if (input.path !== null && typeof input.path !== "string") throw new Error("chat model path must be text or null");
      return { path: input.path };
    case "protected_term_add":
    case "protected_term_remove":
      return { term: requiredText(input, "term", "term") };
    case "additional_instructions_set":
      if (typeof input.text !== "string") throw new Error("instructions text is required");
      return { text: input.text };
    case "sampling_set": {
      var scope = oneOf(input.scope, ["writing", "chat"], "sampling scope");
      var key = oneOf(input.key, SAMPLING_KEYS, "sampling key");
      if (input.value === null) return { scope: scope, key: key, value: null };
      if (typeof input.value !== "number" || !Number.isFinite(input.value)) throw new Error("sampling value must be a number or null");
      return { scope: scope, key: key, value: input.value };
    }
    case "sampling_preset": return {
      scope: oneOf(input.scope, ["writing", "chat"], "sampling scope"),
      id: requiredText(input, "id", "catalog model id"),
    };
    case "paths_set": return {
      server: asText(input.server).trim(),
      model: asText(input.model).trim(),
    };
    case "recents_use": return {
      path: requiredText(input, "path", "path"),
      kind: oneOf(input.kind, ["correction", "chat"], "recent kind"),
    };
    case "hardware_set": {
      var hwKey = oneOf(input.key, HARDWARE_KEYS, "hardware key");
      if (hwKey === "device") return { key: hwKey, value: oneOf(input.value, ["auto", "cpu", "cuda"], "backend device") };
      if (!(hwKey === "gpu_layers" && input.value === null) && !["number", "string", "boolean"].includes(typeof input.value)) throw new Error("hardware value is required");
      return { key: hwKey, value: input.value };
    }
    case "chat_send": return { text: requiredText(input, "text", "message") };
    case "chat_mode_set":
      if (typeof input.conversation !== "boolean") throw new Error("conversation must be true or false");
      return { conversation: input.conversation };
    case "history_enable":
      if (typeof input.enabled !== "boolean") throw new Error("enabled must be true or false");
      return { enabled: input.enabled };
    case "history_open": {
      var id = input.id;
      if ((typeof id !== "string" && typeof id !== "number") || String(id).trim() === "") throw new Error("history id is required");
      return { id: id };
    }
    case "update_stage": return { archive: requiredText(input, "archive", "archive") };
    case "open_view": return { view: requiredText(input, "view", "view") };
    case "startup_replace": return { expected: requiredText(input, "expected", "registered startup command") };
    default:
      // Existing review actions carry caller-supplied args unchanged.
      var copy = {};
      for (var name2 in input) copy[name2] = input[name2];
      return copy;
  }
}

export function actionRequest(name, state, args) {
  if (!CONTRACT_ACTIONS.includes(name)) throw new Error("Unknown action: " + String(name));
  var rawJob = state && typeof state === "object" ? state.job : undefined;
  var job = Number.isFinite(Number(rawJob)) ? Number(rawJob) : 0;
  return { name: name, job: job, args: payload(name, args || {}) };
}

export function commandRequest(name, payloadValue) {
  if (!COMMANDS.includes(name)) throw new Error("Unknown command: " + String(name));
  if (name === "open_project_link") return { command: name, payload: {
    target: oneOf(payloadValue?.target, ["support", "releases"], "project link target"),
  } };
  return { command: name, payload: payloadValue || {} };
}
