import test from "node:test";
import assert from "node:assert/strict";
import {
  availabilityModel, hardwareRows, modelPaths, samplingRows, shortcutRows, shortcutFooter, strengthRows,
  templateRows, protectedTerms, additionalInstructions, importModel, updateModel,
  diagnosticsModel, generalModel, chatSettingsModel, aboutModel, readonlyRows,
  isSettable, currentStrengthId, currentTemplateId, modelControlState, MODEL_CONTROL_ACTIONS,
  unavailableSurfaces, hardwareDisplayValue, flashAttentionPayload, splitReadonly,
} from "../views/settings.mjs";
import { inspect } from "./fixtures.mjs";

test("model control action names map to published keys", () => {
  const keys = Object.keys(modelControlState(inspect()));
  for (const [action, key] of Object.entries(MODEL_CONTROL_ACTIONS)) {
    assert.equal(typeof action, "string");
    assert.ok(keys.includes(key), action + " maps to missing state key " + key);
  }
});

test("model controls are disabled with a reason that matches the state", () => {
  const idle = modelControlState(inspect());
  assert.equal(idle.load.enabled, false);
  assert.match(idle.load.reason, /server and the GGUF model/i);
  assert.equal(idle.unload.enabled, false);
  assert.match(idle.unload.reason, /not loaded/i);
  assert.equal(idle.restart.enabled, false);
  assert.match(idle.restart.reason, /use Load model/i);
  const loaded = modelControlState(inspect({
    availability: "Ready",
    availabilityReason: null,
    settings: {
      backend: { executable: { path: "C:/llama/llama-server.exe", unavailable: false } },
      models: { correction: { path: "C:/models/model.gguf", unavailable: false } },
    },
  }));
  assert.deepEqual(loaded, {
    load: { enabled: true, reason: "" },
    unload: { enabled: true, reason: "" },
    restart: { enabled: true, reason: "" },
  });
});

test("availability is displayed with the host's exact reason", () => {
  assert.deepEqual(availabilityModel(inspect()), { level: "warn", text: "Model unloaded", reason: "no server path" });
  assert.equal(availabilityModel(inspect({ availability: "Ready", availabilityReason: null })).level, "ok");
  assert.equal(availabilityModel(inspect({ availability: "Missing", availabilityReason: "no model file" })).level, "bad");
  assert.equal(availabilityModel(inspect({ availability: "Error", availabilityReason: "engine crashed" })).text, "Model error");
  assert.equal(availabilityModel(inspect({ availability: "Loading" })).level, "info");
});

test("availability falls back to modelState when the new key is absent", () => {
  const legacy = inspect({ modelState: "Ready" });
  delete legacy.availability;
  delete legacy.availabilityReason;
  const model = availabilityModel(legacy);
  assert.equal(model.level, "ok");
  assert.equal(model.text, "Model ready");
});

test("shortcut rows surface conflicts and mode labels", () => {
  const rows = shortcutRows(inspect({ shortcuts: [
    { id: "review", binding: "F9", mode: "panel", taskId: "full", conflict: null },
    { id: "silent", binding: "F9", mode: "silent", taskId: "spelling", conflict: "F9 is already used by review" },
  ] }));
  assert.equal(rows.length, 2);
  assert.equal(rows[0].conflict, null);
  assert.equal(rows[0].modeLabel, "Open review");
  assert.equal(rows[1].modeLabel, "Copy corrected text silently");
  assert.equal(rows[1].conflict, "F9 is already used by review");
  assert.match(rows[0].taskName, /Full Correction/);
});

test("strength rows use surface instructions and mark the persisted selection", () => {
  const rows = strengthRows(inspect());
  assert.equal(rows[0].editable, false);
  assert.equal(rows[1].instructions, "Correct grammar and punctuation.");
  assert.equal(rows[1].selected, true);
  assert.equal(rows[0].selected, false);
});

test("selection is writing.default_strength / default_template, never the importer provenance", () => {
  assert.equal(currentStrengthId(inspect()), "full");
  assert.equal(currentStrengthId(inspect({ settings: { writing: { default_strength: "rewrite" } } })), "rewrite");
  assert.equal(currentStrengthId(inspect({ settings: { writing: { default_strength: null } } })), null);
  // default_task is the importer's provenance object and must not drive selection.
  assert.equal(currentStrengthId(inspect({ settings: { writing: {
    default_strength: null, default_task: { v1_value: "rewrite", resolved: "rewrite" },
  } } })), null);
  assert.equal(currentTemplateId(inspect({ settings: { writing: { default_template: "notes" } } })), "notes");
  assert.equal(currentTemplateId(inspect({ settings: { writing: { default_template: { id: "professional" } } } })), "professional");
});

test("the footer lists real keys, or an honest count when a binding is unusable", () => {
  assert.equal(shortcutFooter(inspect()), "F9 review \u00b7 F10 silent \u00b7 Shift+F9 rewrite");
  const conflicted = shortcutFooter(inspect({ shortcuts: [
    { id: "review", binding: "F9", mode: "panel", taskId: "full", conflict: null },
    { id: "silent", binding: "F10", mode: "silent", taskId: "spelling", conflict: "taken" },
  ] }));
  assert.equal(conflicted, "1 of 2 shortcuts configured");
  assert.equal(shortcutFooter(inspect({ shortcuts: [] })), "");
});

test("backend preference renders requested vs effective and a default state, never a stub", () => {
  const unsetState = inspect();
  delete unsetState.settings.backend.preference;
  const unset = modelPaths(unsetState);
  assert.match(unset.preference.text, /Requested: not set \(default\)/);
  assert.match(unset.preference.text, /Effective: not set \(default\)/);
  const inactive = modelPaths(inspect());
  assert.match(inactive.preference.text, /Requested: auto/);
  assert.match(inactive.preference.text, /Effective: auto \(inactive on this platform: inert on Windows\)/);
  assert.ok(!/Backend preference is not reported/.test(inactive.preference.text));
  assert.ok(!/Backend preference is not reported/.test(unset.preference.text));
});

test("unavailable surfaces expose their reason for the Review view", () => {
  const state = inspect({ surfaces: {
    strengths: [{ id: "notes-prose", name: "Notes from Prose", builtin: false, available: false, reason: "task body not shipped", taskId: "notes_prose", instructions: "x" }],
    templates: [{ id: "notes-existing", name: "Edit existing notes", builtin: false, available: false, reason: "not shipped", instructions: "y" }],
  } });
  const rows = unavailableSurfaces(state);
  assert.deepEqual(rows.map((row) => row.name), ["Notes from Prose", "Edit existing notes"]);
  assert.equal(rows[0].kind, "strength");
  assert.match(rows[0].reason, /not shipped/);
  assert.deepEqual(unavailableSurfaces(inspect()), []);
});

test("flash attention renders stored booleans as on/off, never an empty select", () => {
  assert.equal(hardwareDisplayValue("flash_attn", false), "off");
  assert.equal(hardwareDisplayValue("flash_attn", true), "on");
  assert.equal(hardwareDisplayValue("flash_attn", "auto"), "auto");
  assert.equal(hardwareDisplayValue("gpu_layers", -1), "-1");
  assert.equal(flashAttentionPayload("on"), true);
  assert.equal(flashAttentionPayload("off"), false);
  assert.equal(flashAttentionPayload("auto"), "auto");
});

test("read-only rows split live values from absent leaves", () => {
  const split = splitReadonly([{ path: "a", value: 1 }, { path: "b", value: null }, { path: "c" }]);
  assert.equal(split.present.length, 1);
  assert.equal(split.absent.length, 2);
});

test("custom strengths are editable, built-ins are not", () => {
  const rows = strengthRows(inspect({ surfaces: { strengths: [
    { id: "full", name: "Full Correction", builtin: true, taskId: "full", instructions: "Correct grammar." },
    { id: "custom-1", name: "Tighten", builtin: false, taskId: "custom-1", instructions: "Cut filler." },
  ] } }));
  assert.equal(rows[0].editable, false);
  assert.equal(rows[1].editable, true);
  assert.equal(rows[1].instructions, "Cut filler.");
});

test("template rows use published instructions and are upsertable only when custom", () => {
  const rows = templateRows(inspect());
  assert.deepEqual(rows.map((row) => row.name), ["Dictation Cleanup", "Notes", "Professional Tone"]);
  assert.equal(rows[0].instructions, "Clean dictated text.");
  assert.ok(rows.every((row) => row.editable === false));
  const custom = templateRows(inspect({ surfaces: { templates: [{ id: "custom-1", name: "Email", builtin: false, instructions: "Shorten." }] } }));
  assert.equal(custom[0].editable, true);
});

test("protected terms and instructions tolerate absent values", () => {
  assert.deepEqual(protectedTerms(inspect()), []);
  assert.deepEqual(protectedTerms(inspect({ settings: { writing: { protected_terms: ["Stet", "V2"] } } })), ["Stet", "V2"]);
  assert.equal(additionalInstructions(inspect()), "");
  assert.equal(additionalInstructions(inspect({ settings: { writing: { additional_instructions: "Keep it plain." } } })), "Keep it plain.");
});

test("sampling rows separate requested values from last measured values", () => {
  const writing = samplingRows(inspect(), "writing");
  assert.deepEqual(writing.map((row) => row.key), ["temperature", "top_k", "top_p", "min_p"]);
  assert.equal(writing[0].value, 0);
  assert.equal(writing[0].effective, null);
  assert.equal(writing[0].measured, false);
  assert.match(writing[0].effectiveText, /not yet measured/i);
  const chat = samplingRows(inspect(), "chat");
  assert.equal(chat[0].value, 0.8);
  const measured = samplingRows(inspect({ sampling: {
    writing: { requested: { temperature: 0, top_k: 1, top_p: 0.95, min_p: 0 }, effective: { temperature: 0.2, top_p: 0.8 } },
    chat: { requested: {}, effective: null },
  } }), "writing");
  assert.equal(measured[0].effective, 0.2);
  assert.equal(measured[0].measured, true);
  assert.match(measured[0].effectiveText, /Last measured: 0\.2/);
  assert.equal(measured[1].measured, false);
  const noted = samplingRows(inspect({ sampling: {
    writing: { requested: { temperature: 0 }, effective: null, note: "this build does not vary temperature" },
    chat: { requested: {}, effective: null },
  } }), "writing");
  assert.match(noted[0].effectiveText, /Not yet measured/);
  assert.match(noted[0].effectiveText, /does not vary temperature/);
});

test("host warnings and unverified staging are reported honestly", () => {
  assert.equal(aboutModel(inspect()).hostWarning, null);
  assert.equal(aboutModel(inspect({ hostWarning: "history could not refresh" })).hostWarning, "history could not refresh");
  const pending = updateModel(inspect({ update: { pendingStaging: ["0.2.0"], stagedVersion: null } }));
  assert.match(pending.stagedText, /Unverified staging/);
  assert.match(pending.stagedText, /not a staged update/i);
  assert.equal(updateModel(inspect()).pendingStaging.length, 0);
});

test("missing surface availability is disabled with a reason, never assumed runnable", () => {
  const rows = strengthRows(inspect({ surfaces: { strengths: [{ id: "x", name: "X", builtin: false, taskId: "full", instructions: "I" }] } }));
  assert.equal(rows[0].available, false);
  assert.match(rows[0].reason, /did not report availability/i);
  const templates = templateRows(inspect({ surfaces: { templates: [{ id: "y", name: "Y", builtin: true, instructions: "I" }] } }));
  assert.equal(templates[0].available, false);
  assert.match(templates[0].reason, /did not report availability/i);
});

test("surfaces publish the selection and availability; the settings leaf is only a fallback", () => {
  const rows = strengthRows(inspect({
    settings: { writing: { default_strength: null } },
    surfaces: { strengths: [
      { id: "full", name: "Full Correction", builtin: true, taskId: "full", instructions: "A", selected: false },
      { id: "rewrite", name: "Rewrite & Polish", builtin: true, taskId: "rewrite", instructions: "B", selected: true },
      { id: "gone", name: "Missing task", builtin: false, taskId: "nope", instructions: "C", available: false, reason: "task unavailable" },
    ] },
  }));
  assert.equal(rows[1].selected, true);
  assert.equal(rows[0].selected, false);
  assert.equal(rows[2].available, false);
  assert.equal(rows[2].reason, "task unavailable");
  const templates = templateRows(inspect({ surfaces: { templates: [
    { id: "notes", name: "Notes", builtin: true, instructions: "N", available: false, reason: "disabled by host" },
  ] } }));
  assert.equal(templates[0].available, false);
  assert.equal(templates[0].reason, "disabled by host");
});

test("hardware rows unwrap preserved v1 values and keep their source explicit", () => {
  const rows = hardwareRows(inspect());
  const gpu = rows.find((row) => row.key === "gpu_layers");
  assert.equal(gpu.value, -1);
  assert.equal(gpu.source, "v1_value");
  const plain = hardwareRows(inspect({ settings: { models: { shared_hardware: { gpu_layers: 24 } } } }));
  assert.equal(plain.find((row) => row.key === "gpu_layers").value, 24);
  assert.equal(plain.find((row) => row.key === "gpu_layers").source, "requested");
});

test("read-only paths render with their live values and a reason", () => {
  const rows = readonlyRows(inspect());
  const threads = rows.find((row) => row.path === "models.shared_hardware.threads");
  assert.equal(threads.value, 4);
  assert.match(threads.reason, /read-only|preserved/i);
  assert.equal(threads.group, "models.shared_hardware");
  const limit = rows.find((row) => row.path === "history.limit");
  assert.equal(limit.value, 200);
  const unknown = readonlyRows(inspect({ settings: {}, settingsReadonlyPaths: ["writing.mystery"] }));
  assert.equal(unknown[0].value, null);
  assert.match(unknown[0].reason, /read-only|preserved/i);
});

test("isSettable follows the host's published accepted list only", () => {
  const state = inspect();
  assert.equal(isSettable(state, "general.show_welcome"), true);
  assert.equal(isSettable(state, "models.shared_hardware.threads"), false);
  assert.equal(isSettable(state, "writing.protected_terms"), false);
  assert.equal(isSettable(inspect({ settingsPaths: null }), "general.show_welcome"), false);
});

test("general, diagnostics, import and update read honest host state", () => {
  assert.equal(generalModel(inspect()).showWelcome, true);
  assert.equal(generalModel(inspect()).startupRequested, false);
  assert.match(generalModel(inspect({ history: { enabled: true, count: 3, cap: 200, entries: [], detail: null } })).historySummary, /3 of 200/);
  assert.match(generalModel(inspect({ history: { enabled: false, count: 3, cap: 200, entries: [], detail: null } })).historySummary, /off; 3 of 200 records retained/);
  assert.deepEqual(diagnosticsModel(inspect()), { enabled: false, error: null, sessionOnly: true });
  const imported = importModel(inspect({ import: {
    sourcePath: "C:/V1/profile", lastOutcome: "imported", counts: { general: 2 }, warnings: ["one warning"], busy: false,
  } }));
  assert.equal(imported.sourcePath, "C:/V1/profile");
  assert.equal(imported.warnings.length, 1);
  const update = updateModel(inspect({ update: { currentVersion: "0.1.0", stagedVersion: "0.2.0", signatureStatus: "unsigned", error: null, busy: false, availableVersion: null } }));
  assert.equal(update.currentVersion, "0.1.0");
  assert.equal(update.stagedVersion, "0.2.0");
  assert.match(update.signatureText, /unsigned/i);
});

test("chat settings expose model inheritance, mode and the no-paste note", () => {
  const inherited = chatSettingsModel(inspect({ settings: { chat: { session_mode: "single" } } }));
  assert.equal(inherited.conversation, false);
  assert.match(inherited.modeLabel, /Single response/);
  assert.match(inherited.pastingNote, /never|does not paste/i);
  assert.equal(inherited.modelPath, null);
  assert.match(inherited.modelText, /inherit/i);
  const own = chatSettingsModel(inspect({ chat: { modelPath: "C:/chat.gguf" }, settings: { chat: { session_mode: "conversation" } } }));
  assert.equal(own.modelPath, "C:/chat.gguf");
  assert.match(own.modelText, /chat\.gguf/);
});

test("about model lists the pass limitations honestly", () => {
  const model = aboutModel(inspect());
  assert.equal(model.version, "0.1.0");
  assert.ok(model.limitations.some((line) => /screen reader/i.test(line)));
  assert.ok(model.limitations.some((line) => /unsigned|signing/i.test(line)));
});
