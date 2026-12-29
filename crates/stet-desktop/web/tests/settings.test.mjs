import test from "node:test";
import assert from "node:assert/strict";
import {
  availabilityModel, hardwareRows, modelPaths, modelFileName, samplingRows, samplingNote, conciseReason, shortcutRows, shortcutChoices, shortcutFooter, strengthRows,
  templateRows, protectedTerms, additionalInstructions, updateModel,
  diagnosticsModel, generalModel, chatSettingsModel, lifecycleModel, aboutModel, readonlyRows,
  isSettable, currentStrengthId, currentTemplateId, modelControlState, modelNotices, MODEL_CONTROL_ACTIONS,
  unavailableSurfaces, hardwareDisplayValue, flashAttentionPayload, splitReadonly, backendDeviceModel,
} from "../views/settings.mjs";
import { inspect } from "./fixtures.mjs";

test("startup distinguishes an imported request from verified registration", () => {
  const pending = generalModel(inspect({ settings: { general: { startup_requested: true } },
    startup: { effective: false, status: "disabled", reason: "Request not applied." } }));
  assert.equal(pending.startupRequested, true);
  assert.equal(pending.startupChecked, false);
  assert.equal(pending.startupSettable, true);
  const unknown = generalModel(inspect({ settings: { general: { startup_requested: true } }, startup: { effective: null, status: "unreadable", reason: "Access denied." } }));
  assert.equal(unknown.startupSettable, false);
  assert.equal(unknown.startupChecked, false);
  assert.equal(unknown.startupReason, "Access denied.");
  const registered = generalModel(inspect({ startup: { effective: true, status: "enabled" } }));
  assert.equal(registered.startupChecked, true);
  assert.equal(registered.startupCanReplace, false);
  const stale = generalModel(inspect({ startup: { effective: false, status: "stale", canReplace: true, registered: "old.exe", reason: "Older build." } }));
  assert.equal(stale.startupSettable, true);
  assert.equal(stale.startupCanReplace, false);
  const conflict = generalModel(inspect({ startup: { effective: false, status: "conflict", canReplace: true, registered: "other.exe", reason: "Conflict." } }));
  assert.equal(conflict.startupSettable, false);
  assert.equal(conflict.startupCanReplace, true);
  assert.equal(conflict.startupRegistered, "other.exe");
});

test("model labels show the public StetLM name without internal R2 markers", () => {
  assert.equal(modelFileName("C:/models/StetLM-1.7B-UD-Q4_K_XL.gguf"), "StetLM 1.7B UD Q4 K XL");
  assert.equal(modelFileName("C:/models/stetlm-1.7b-r2-UD-Q4_K_XL.gguf"), "StetLM 1.7B UD Q4 K XL");
  assert.equal(modelFileName("C:/models/StetLM-1.7B-Q8_0.gguf"), "StetLM 1.7B Q8_0");
  assert.equal(modelFileName("C:/models/LFM3-1.7B-Q8_0.gguf"), "LFM3-1.7B-Q8_0");
  assert.equal(modelFileName(""), "");
});

test("stored V1 Auto launch policy is distinct from an explicit V2 request", () => {
  const state = inspect({ settings: { models: {shared_hardware: {
    gpu_layers: {v1_value: 999, effective: "auto"},
    flash_attn: {v1_value: true, requested: "auto"},
  }}}});
  const rows = hardwareRows(state);
  assert.equal(rows.find(row => row.key === "gpu_layers").value, null);
  assert.equal(rows.find(row => row.key === "flash_attn").value, "auto");
  assert.match(rows[0].note, /Stored V1 value 999.*preserved.*Auto/);
  const explicit = hardwareRows(inspect({settings: {models: {shared_hardware: {gpu_layers:999,flash_attn:true}}}}));
  assert.equal(explicit.find(row => row.key === "gpu_layers").value, 999);
  assert.equal(explicit.find(row => row.key === "flash_attn").value, true);
});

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
  assert.match(idle.load.reason, /local server and a GGUF model/i);
  assert.equal(idle.unload.enabled, false);
  assert.match(idle.unload.reason, /not loaded/i);
  assert.equal(idle.restart.enabled, false);
  assert.match(idle.restart.reason, /Load model/i);
  const loaded = modelControlState(inspect({
    availability: "Ready",
    availabilityReason: null,
    settings: {
      backend: { executable: { path: "C:/llama/llama-server.exe", unavailable: false } },
      models: { correction: { path: "C:/models/model.gguf", unavailable: false } },
    },
  }));
  assert.deepEqual(loaded, {
    load: { enabled: false, reason: "The model is already loaded." },
    unload: { enabled: true, reason: "" },
    restart: { enabled: true, reason: "" },
  });
});

test("a failed correction can load a model while keeping its original", () => {
  const failed = inspect({
    availability: "Error", job: 5, original: "Retained selection", corrected: null,
    settings: {
      backend: { executable: { path: "C:/llama/llama-server.exe", unavailable: false } },
      models: { correction: { path: "C:/models/model.gguf", unavailable: false } },
    },
  });
  assert.equal(modelControlState(failed).load.enabled, true);
  assert.equal(modelControlState({ ...failed, corrected: "An admitted correction" }).load.enabled, false);
});

test("availability is displayed with the host's reason in words", () => {
  assert.deepEqual(availabilityModel(inspect()), { level: "warn", text: "Model unloaded", reason: "no local server chosen" });
  // An unknown host reason is still shown verbatim rather than swallowed.
  assert.equal(availabilityModel(inspect({ availability: "Missing", availabilityReason: "engine crashed" })).reason, "the local server stopped");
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
  assert.equal(rows[1].modeLabel, "Apply corrected text silently");
  assert.equal(rows[1].conflict, "F9 is already used by review");
  assert.match(rows[0].taskName, /Full Correction/);
});

test("shortcut choices add custom strengths/templates without duplicating task ids", () => {
  const choices = shortcutChoices(inspect());
  assert.ok(choices.some((choice) => choice.id === "full" && choice.kind === "task"));
  assert.ok(choices.some((choice) => choice.id === "tighten" && choice.kind === "strength"));
  assert.ok(choices.some((choice) => choice.id === "memo" && choice.kind === "template"));
  assert.equal(choices.filter((choice) => choice.id === "full").length, 1,
    "a built-in strength id is already a built-in task and appears once");
  assert.ok(!choices.some((choice) => choice.id === "notes"),
    "built-in templates are not injected into the shortcut task list");
  const policyRefused = shortcutChoices(inspect({ surfaces: {
    tasks: [{ id: "notes_prose", name: "Notes from prose", builtin: true, available: false, reason: "policy" }],
    strengths: [], templates: [],
  } }));
  assert.equal(policyRefused[0].available, true,
    "existing built-in ids stay selectable; the capture gate reports the refusal");
});

test("a shared custom strength/template id is refused in the shortcut list", () => {
  const state = inspect({
    surfaces: {
      tasks: [],
      strengths: [{ id: "shared", name: "Shared strength", builtin: false, available: true, instructions: "A" }],
      templates: [{ id: "shared", name: "Shared template", builtin: false, available: true, instructions: "B" }],
    },
  });
  const choices = shortcutChoices(state);
  assert.equal(choices.length, 1);
  assert.equal(choices[0].kind, "ambiguous");
  assert.equal(choices[0].available, false);
  assert.match(choices[0].reason, /both a custom strength and a custom template/);
});

test("shortcut rows keep the host's resolved custom name, kind and refusal reason", () => {
  const rows = shortcutRows(inspect({ shortcuts: [
    { id: "silent", binding: "F10", mode: "silent", taskId: "tighten",
      taskName: "Tighten", taskKind: "strength", taskAvailable: true, taskReason: null, conflict: null },
    { id: "rewrite", binding: "Shift+F9", mode: "panel", taskId: "gone",
      taskName: "gone", taskKind: "missing", taskAvailable: false,
      taskReason: "The correction gone is not a task, strength or template in this profile.", conflict: null },
  ] }));
  assert.equal(rows[0].taskName, "Tighten");
  assert.equal(rows[0].taskKind, "strength");
  assert.equal(rows[0].taskAvailable, true);
  assert.equal(rows[0].taskReason, null);
  assert.equal(rows[1].taskAvailable, false);
  assert.match(rows[1].taskReason, /not a task, strength or template/);
});

test("the footer does not present an unavailable custom choice as active", () => {
  const footer = shortcutFooter(inspect({ shortcuts: [
    { id: "review", binding: "F9", mode: "panel", taskId: "full", conflict: null },
    { id: "silent", binding: "F10", mode: "silent", taskId: "tighten", taskAvailable: false,
      taskReason: "This stored instruction is disabled.", conflict: null },
  ] }));
  assert.equal(footer, "1 of 2 shortcuts active");
});

test("strength rows use surface instructions and mark the persisted selection", () => {
  const rows = strengthRows(inspect());
  assert.equal(rows[0].editable, true);
  assert.equal(rows[1].instructions, "Correct grammar and punctuation.");
  assert.equal(rows[1].selected, true);
  assert.equal(rows[0].selected, false);
});

test("selection is writing.default_strength / default_template, never legacy task provenance", () => {
  assert.equal(currentStrengthId(inspect()), "full");
  assert.equal(currentStrengthId(inspect({ settings: { writing: { default_strength: "rewrite" } } })), "rewrite");
  assert.equal(currentStrengthId(inspect({ settings: { writing: { default_strength: null } } })), null);
  // default_task is legacy provenance and must not drive selection.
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
  assert.equal(conflicted, "1 of 2 shortcuts active");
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

test("built-in and custom strengths are editable", () => {
  const rows = strengthRows(inspect({ surfaces: { strengths: [
    { id: "full", name: "Full Correction", builtin: true, taskId: "full", instructions: "Correct grammar." },
    { id: "custom-1", name: "Tighten", builtin: false, taskId: "custom-1", instructions: "Cut filler." },
  ] } }));
  assert.equal(rows[0].editable, true);
  assert.equal(rows[1].editable, true);
  assert.equal(rows[1].instructions, "Cut filler.");
});

test("template rows use published instructions and allow profile overrides", () => {
  const rows = templateRows(inspect());
  assert.deepEqual(rows.map((row) => row.name), ["Dictation Cleanup", "Notes", "Professional Tone", "Memo"]);
  assert.equal(rows[0].instructions, "Clean dictated text.");
  assert.ok(rows.slice(0, 3).every((row) => row.editable === true));
  assert.equal(rows[3].editable, true);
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
  assert.match(writing[0].effectiveText, /No request sent yet/i);
  const chat = samplingRows(inspect(), "chat");
  assert.equal(chat[0].value, 0.8);
  const measured = samplingRows(inspect({ sampling: {
    writing: { requested: { temperature: 0, top_k: 1, top_p: 0.95, min_p: 0 }, effective: { temperature: 0.2, top_p: 0.8 } },
    chat: { requested: {}, effective: null },
  } }), "writing");
  assert.equal(measured[0].effective, 0.2);
  assert.equal(measured[0].measured, true);
  assert.match(measured[0].effectiveText, /Last sent: 0\.2/);
  assert.equal(measured[1].measured, false);
  const noted = samplingRows(inspect({ sampling: {
    writing: { requested: { temperature: 0 }, effective: null, note: "this build does not vary temperature" },
    chat: { requested: {}, effective: null },
  } }), "writing");
  assert.match(noted[0].effectiveText, /No request sent yet/);
  assert.match(noted[0].effectiveText, /does not vary temperature/);
});

test("unmeasured sampling is stated once per group, measured values stay per field", () => {
  const state = inspect({ sampling: { chat: {
    requested: { temperature: 0.8, top_k: 40, top_p: 0.95, min_p: 0.05 },
    effective: null,
    note: "Backend effective sampler values are not reported.",
  } } });
  assert.match(samplingNote(state, "chat"), /No request sent yet/i);
  assert.match(samplingNote(state, "chat"), /Backend effective sampler values are not reported/i);
  assert.doesNotMatch(samplingNote(state, "chat"), /\.\.$/);
  const measured = inspect({ sampling: { chat: {
    requested: { temperature: 0.8, top_k: 40, top_p: 0.95, min_p: 0.05 },
    effective: { temperature: 0.2, top_k: 40, top_p: 0.95, min_p: 0.05 },
  } } });
  assert.equal(samplingNote(measured, "chat"), "");
  assert.equal(samplingNote(inspect({ sampling: {} }), "chat").includes("No request sent yet"), true);
});

test("long refusal reasons stay concise while the full host text is kept", () => {
  const reason = "Exact reconstruction admits in-place edits only: structural note generation is refused by the frozen contract (measured MarkerMismatch) and this pass adds no second admission mode.";
  const short = conciseReason(reason);
  assert.equal(short, "Exact reconstruction admits in-place edits only.");
  const row = strengthRows(inspect({ surfaces: { strengths: [{
    id: "notes", name: "Notes from Prose", builtin: true, taskId: "notes_prose",
    instructions: "Convert prose into notes.", available: false, reason,
  }] } }))[0];
  assert.equal(row.reason, reason);
  assert.equal(row.reasonShort, short);
  assert.match(conciseReason("Short reason."), /^Short reason\.$/);
  assert.match(conciseReason("the host did not report availability"), /availability/);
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

test("backend device separates saved request, launch flags and backend report", () => {
  const auto = backendDeviceModel(inspect());
  assert.equal(auto.requested, "auto");
  assert.match(auto.note, /Auto lets the server choose/);
  assert.match(auto.observedText, /unknown/i);
  assert.doesNotMatch(auto.observedText, /active GPU|GPU execution is confirmed/i);

  const cpu = backendDeviceModel(inspect({
    settings: { backend: { device: "cpu" } },
    hardware: {
      launched: { status: "launched", device: "none", gpu_layers: 0, flash_attention: "off" },
      observed: { status: "observed", layers_on_gpu: 0, total_layers: 33, device: "CPU", flash_attention: "off" },
      error: null,
    },
  }));
  assert.equal(cpu.requested, "cpu");
  assert.match(cpu.note, /0 GPU layers/);
  assert.match(cpu.launchedText, /none, GPU layers 0, Flash Attention off/);
  assert.match(cpu.observedText, /Local server reported: 0\/33 layers on GPU/);
  const cpuRows = hardwareRows(inspect({ settings: { backend: { device: "cpu" } } }));
  assert.match(cpuRows.find((row) => row.key === "gpu_layers").note, /CPU launch applies 0 GPU layers/);
  assert.match(cpuRows.find((row) => row.key === "flash_attn").note, /Flash Attention Off/);

  const mixed = backendDeviceModel(inspect({
    hardware: { observed: { status: "observed", devices: ["CUDA0", "CPU"], mixed: true, layers_on_gpu: 33, total_layers: 33 } },
  }));
  assert.match(mixed.observedText, /mixed devices CUDA0, CPU/);

  const hybrid = backendDeviceModel(inspect({
    hardware: { observed: {
      status: "observed", layers_on_gpu: 25, total_layers: 25, device: "CUDA0",
      gpu_model_bytes: 4073283584, cpu_model_bytes: 1073741824,
    } },
  }));
  assert.match(hybrid.observedText, /25\/25 layers on GPU/);
  assert.match(hybrid.observedText, /3\.8 GiB in device memory/);
  assert.match(hybrid.observedText, /1\.0 GiB in system memory/);

  const unavailable = backendDeviceModel(inspect({
    settings: { backend: { device: "cuda" } },
    hardware: { launched: null, observed: null, error: "CUDA was requested, but no usable device was reported." },
  }));
  assert.equal(unavailable.requested, "cuda");
  assert.match(unavailable.note, /no usable device/);
  assert.match(unavailable.observedText, /unknown/i);

  const unknown = backendDeviceModel(inspect({ settings: { backend: { device: "vulkan" } } }));
  assert.equal(unknown.requested, null);
  assert.match(unknown.note, /preserved/);

  const nonstring = backendDeviceModel(inspect({ settings: { backend: { device: { future: true } } } }));
  assert.equal(nonstring.requested, null);
  assert.match(nonstring.requestedText, /Unsupported stored value/);
  assert.match(nonstring.note, /preserved/);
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

test("general, diagnostics and update read honest host state", () => {
  assert.equal(generalModel(inspect()).showWelcome, true);
  assert.equal(generalModel(inspect()).startupRequested, false);
  assert.match(generalModel(inspect({ history: { enabled: true, count: 3, cap: 200, entries: [], detail: null } })).historySummary, /3 of 200/);
  assert.match(generalModel(inspect({ history: { enabled: false, count: 3, cap: 200, entries: [], detail: null } })).historySummary, /off; 3 of 200 retained/);
  assert.deepEqual(diagnosticsModel(inspect()), { enabled: false, redactText: true, error: null, sessionOnly: false });
  assert.equal(diagnosticsModel(inspect({ settings: { diagnostics: { redact_text: false } } })).redactText, false);
  const update = updateModel(inspect({ update: { currentVersion: "0.1.0", stagedVersion: "0.2.0", signatureStatus: "unsigned", error: null, busy: false, availableVersion: null } }));
  assert.equal(update.currentVersion, "0.1.0");
  assert.equal(update.stagedVersion, "0.2.0");
  assert.match(update.signatureText, /unsigned/i);
  const staged = updateModel(inspect({ update: { phase: "staged", stagedVersion: "0.2.0", signatureStatus: "verified-manifest:abc", busy: false } }));
  assert.equal(staged.canInstall, true);
  assert.match(staged.stagedText, /ready to install/i);
  const restart = updateModel(inspect({ update: { phase: "restart-required", stagedVersion: null, restartRequired: true, busy: false } }));
  assert.equal(restart.canRestart, true);
  assert.equal(restart.canInstall, false);
});

test("macOS update phases, rollback authority and limitations are honest", () => {
  const available = updateModel(inspect({ platform: "macos", update: { phase: "available", currentVersion: "2.0.0", installedVersion: "2.0.0", availableVersion: "2.1.0", canRollback: false, busy: false } }));
  assert.equal(available.canInstall, true);
  assert.equal(available.canRollback, false);
  assert.match(available.stagedText, /2\.1\.0 is available/);
  const checking = updateModel(inspect({ platform: "macos", update: { phase: "checking", busy: true } }));
  assert.equal(checking.canInstall, false);
  assert.match(checking.stagedText, /Checking/);
  assert.match(checking.signatureText, /macOS may block/i);
  const upToDate = updateModel(inspect({ platform: "macos", update: { phase: "up-to-date", installedVersion: "2.0.0" } }));
  assert.match(upToDate.stagedText, /up to date/i);
  const notPublished = updateModel(inspect({ platform: "macos", update: { phase: "not-published" } }));
  assert.match(notPublished.stagedText, /no macOS update archive/i);
  const about = aboutModel(inspect({ platform: "macos" }));
  assert.ok(about.limitations.some((line) => /Device Control and Data Access/.test(line)));
  assert.ok(about.limitations.some((line) => /Application Support\/Stet\/V2/.test(line)));
  assert.ok(!about.limitations.some((line) => /%LOCALAPPDATA%/.test(line)));
});

test("chat settings expose model inheritance, mode and the no-paste note", () => {
  const inherited = chatSettingsModel(inspect({ settings: { chat: { session_mode: "single" } } }));
  assert.equal(inherited.conversation, false);
  assert.match(inherited.modeLabel, /Single response/);
  assert.match(inherited.pastingNote, /never|does not paste/i);
  assert.equal(inherited.modelPath, null);
  assert.match(inherited.modelText, /inherit/i);
  assert.equal(inherited.separate, false);
  const own = chatSettingsModel(inspect({ chat: { modelPath: "C:/chat.gguf" }, settings: { chat: { session_mode: "conversation" } } }));
  assert.equal(own.modelPath, "C:/chat.gguf");
  assert.match(own.modelText, /chat\.gguf/);
  // The same file as correction shares the process, so it is not a separate lifecycle.
  assert.equal(own.separate, true);
  const same = chatSettingsModel(inspect({
    chat: { modelPath: "C:/shared.gguf" },
    settings: { models: { correction: { path: "C:/shared.gguf" } } },
  }));
  assert.equal(same.separate, false);
});

test("model lifecycle reports the stored choices and the settable list", () => {
  const correction = lifecycleModel(inspect(), "correction");
  assert.equal(correction.autoload, true);
  assert.equal(correction.keepLoaded, true);
  assert.equal(correction.idleSeconds, 300);
  assert.equal(correction.autoloadSettable, true);
  assert.equal(correction.keepSettable, true);
  assert.equal(correction.idleSettable, true);

  const chat = lifecycleModel(inspect(), "chat");
  assert.equal(chat.autoload, false, "Chat is always lazy");
  assert.equal(chat.keepLoaded, false);
  assert.equal(chat.idleSeconds, 60);

  const off = lifecycleModel(inspect({ settings: { models: {
    correction: { autoload: false, keep_loaded: false, idle_seconds: 45 },
    chat: { keep_loaded: true, idle_seconds: 120 },
  } } }), "correction");
  assert.equal(off.autoload, false);
  assert.equal(off.keepLoaded, false);
  assert.equal(off.idleSeconds, 45);
  assert.equal(lifecycleModel(inspect({ settings: { models: { chat: { keep_loaded: true, idle_seconds: 120 } } } }), "chat").keepLoaded, true);

  // A host that has not published the leaves cannot be written from this surface.
  const unpublished = lifecycleModel(inspect({ settingsPaths: [] }), "correction");
  assert.equal(unpublished.autoloadSettable, false);
  assert.equal(unpublished.keepSettable, false);
  assert.equal(unpublished.idleSettable, false);
});

test("an imported idle period is shown as the runtime clamps it", () => {
  const tooSmall = lifecycleModel(inspect({ settings: { models: { correction: { idle_seconds: 5 } } } }), "correction");
  assert.equal(tooSmall.idleSeconds, 30);
  const tooLarge = lifecycleModel(inspect({ settings: { models: { correction: { idle_seconds: 999999 } } } }), "correction");
  assert.equal(tooLarge.idleSeconds, 86400);
  const fractional = lifecycleModel(inspect({ settings: { models: { chat: { idle_seconds: 90.6 } } } }), "chat");
  assert.equal(fractional.idleSeconds, 91);
});

test("about model lists its limitations honestly", () => {
  const model = aboutModel(inspect());
  assert.equal(model.version, "0.1.0");
  assert.ok(model.limitations.some((line) => /screen reader/i.test(line)));
  assert.ok(model.limitations.some((line) => /unsigned|signing/i.test(line)));
});

test("CPU-degraded Ready model re-enables Load and surfaces a non-silent warning unlike explicit CPU", () => {
  const degraded = inspect({
    availability: "Ready",
    availabilityReason: null,
    settings: {
      backend: { device: "auto", executable: { path: "C:/llama/llama-server.exe", unavailable: false } },
      models: { correction: { path: "C:/models/model.gguf", unavailable: false } },
    },
    hardware: {
      requested: { device: "auto" },
      observed: { status: "observed", placement: "cpu", fell_back_to_cpu: true, live_gpu_active: false },
    },
  });
  assert.equal(modelControlState(degraded).load.enabled, true);
  assert.match(modelNotices(degraded, 5000).cpuWarning, /CPU instead of your GPU/);

  const explicitCpu = inspect({
    ...degraded,
    settings: {
      ...degraded.settings,
      backend: { device: "cpu", executable: { path: "C:/llama/llama-server.exe", unavailable: false } },
    },
    hardware: {
      requested: { device: "cpu" },
      observed: { status: "observed", placement: "cpu", fell_back_to_cpu: false, live_gpu_active: null },
    },
  });
  assert.equal(modelControlState(explicitCpu).load.enabled, false);
  assert.equal(modelNotices(explicitCpu, 5000).cpuWarning, "");
});
