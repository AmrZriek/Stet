import test from "node:test";
import assert from "node:assert/strict";
import { commandRequest as projectCommand } from "../views/actions.mjs";

test("project links have fixed targets and line recovery snapshots the job", () => {
  assert.deepEqual(projectCommand("open_project_link", {target: "support"}).payload, {target: "support"});
  assert.throws(() => projectCommand("open_project_link", {target: "arbitrary"}));
  assert.deepEqual(actionRequest("correct_each_line", {job: 12}, {ignored: true}), {name: "correct_each_line", job: 12, args: {}});
});
import { CONTRACT_ACTIONS, actionRequest, commandRequest } from "../views/actions.mjs";
import { inspect } from "./fixtures.mjs";

const state = inspect({ job: 7, revision: 3 });

const SAMPLES = {
  sampling_preset: { scope: "writing", id: "stetlm-1.7b-q4" },
  download_start: { kind: "backend", id: "llama-b13368-cpu-x64" },
  settings_set: { path: "general.show_welcome", value: true },
  settings_reset: { section: "writing" },
  shortcut_add: { binding: "F11", mode: "panel", taskId: "full" },
  shortcut_set: { id: "review", binding: "F9", mode: "panel", taskId: "full" },
  shortcut_reset: { id: "review" },
  shortcut_remove: { id: "custom-1" },
  strength_select: { id: "full" },
  strength_upsert: { name: "Tighten", taskId: "full", instructions: "" },
  template_select: { id: "notes" },
  template_upsert: { name: "Email", instructions: "" },
  chat_model_set: { path: null },
  protected_term_add: { term: "Stet" },
  protected_term_remove: { term: "Stet" },
  additional_instructions_set: { text: "" },
  sampling_set: { scope: "writing", key: "temperature", value: 0 },
  paths_set: { server: "", model: "" },
  recents_use: { path: "C:/m.gguf", kind: "correction" },
  hardware_set: { key: "gpu_layers", value: 0 },
  chat_send: { text: "hi" },
  chat_mode_set: { conversation: true },
  history_enable: { enabled: false },
  history_open: { id: "a" },
  update_stage: { archive: "C:/u.zip" },
  open_view: { view: "review" },
  startup_replace: { expected: '"C:/Old/stet-v2-desktop.exe" --start-in-tray' },
};

test("actionRequest wraps every contract action in the frozen envelope", () => {
  for (const name of CONTRACT_ACTIONS) {
    const args = SAMPLES[name] || {};
    const request = actionRequest(name, state, args);
    assert.equal(request.name, name);
    assert.equal(request.job, 7);
    assert.deepEqual(request.args, args);
  }
});

test("unknown actions are refused instead of being sent to the host", () => {
  assert.throws(() => actionRequest("settings_write", state, {}), /Unknown action/);
  assert.throws(() => actionRequest("", state, {}), /Unknown action/);
});

test("all shipped update buttons can dispatch their host actions", () => {
  for (const name of ["update_install", "update_restart", "update_rollback", "update_recover"]) {
    assert.equal(actionRequest(name, state, {}).name, name);
  }
});

test("download payload sends an ID and never accepts transport overrides", () => {
  assert.deepEqual(actionRequest("download_start", state, {kind:"model",id:"stetlm-1.7b-q4",url:"https://evil.invalid",sha256:"wrong"}).args,
    {kind:"model",id:"stetlm-1.7b-q4"});
  assert.throws(() => actionRequest("download_start",state,{kind:"url",id:"anything"}),/download kind/);
});

test("UI-only names are not smuggled into the host action surface", () => {
  for (const local of ["open-help", "shortcut-edit", "go-model-settings", "welcome-cta"]) {
    assert.ok(!CONTRACT_ACTIONS.includes(local), local + " is not a host action");
  }
});

test("settings_set carries a dotted path and the raw value", () => {
  assert.deepEqual(
    actionRequest("settings_set", state, { path: "general.show_welcome", value: false }).args,
    { path: "general.show_welcome", value: false },
  );
  assert.throws(() => actionRequest("settings_set", state, { path: "", value: 1 }), /path/i);
  assert.throws(() => actionRequest("settings_set", state, { path: "general.show_welcome" }), /value/i);
});

test("shortcut, strength and template payloads match the contract names", () => {
  assert.deepEqual(
    actionRequest("shortcut_set", state, { id: "review", binding: "Ctrl+F9", mode: "panel", taskId: "full" }).args,
    { id: "review", binding: "Ctrl+F9", mode: "panel", taskId: "full" },
  );
  assert.throws(() => actionRequest("shortcut_set", state, { id: "review", binding: "F9", mode: "screen", taskId: "full" }), /mode/i);
  assert.deepEqual(actionRequest("shortcut_reset", state, { id: "review" }).args, { id: "review" });
  assert.deepEqual(actionRequest("strength_select", state, { id: "rewrite" }).args, { id: "rewrite" });
  assert.deepEqual(
    actionRequest("strength_upsert", state, { name: "Tighten", taskId: "full", instructions: "Cut filler." }).args,
    { name: "Tighten", taskId: "full", instructions: "Cut filler." },
  );
  assert.deepEqual(
    actionRequest("template_upsert", state, { name: "Email", instructions: "Shorten." }).args,
    { name: "Email", instructions: "Shorten." },
  );
  assert.deepEqual(actionRequest("template_select", state, { id: "notes" }).args, { id: "notes" });
});

test("sampling_set requires an explicit scope; chat_model_set accepts null inherit", () => {
  assert.deepEqual(
    actionRequest("sampling_set", state, { scope: "writing", key: "temperature", value: 0.2 }).args,
    { scope: "writing", key: "temperature", value: 0.2 },
  );
  assert.deepEqual(
    actionRequest("sampling_set", state, { scope: "chat", key: "top_p", value: 0.9 }).args,
    { scope: "chat", key: "top_p", value: 0.9 },
  );
  assert.deepEqual(
    actionRequest("sampling_set", state, { scope: "writing", key: "temperature", value: null }).args,
    { scope: "writing", key: "temperature", value: null },
  );
  assert.throws(() => actionRequest("sampling_set", state, { key: "temperature", value: 0.2 }), /scope/i);
  assert.throws(() => actionRequest("sampling_set", state, { scope: "both", key: "temperature", value: 0.2 }), /scope/i);
  assert.deepEqual(actionRequest("chat_model_set", state, { path: null }).args, { path: null });
  assert.deepEqual(actionRequest("chat_model_set", state, { path: "C:/m.gguf" }).args, { path: "C:/m.gguf" });
});

test("history open/close carry the record id and nothing else", () => {
  assert.deepEqual(actionRequest("history_open", state, { id: "abc" }).args, { id: "abc" });
  assert.throws(() => actionRequest("history_open", state, {}), /id/i);
  assert.deepEqual(actionRequest("history_close", state, {}).args, {});
});

test("hardware Auto accepts null only for GPU layers", () => {
  assert.deepEqual(actionRequest("hardware_set", state, { key: "gpu_layers", value: null }).args,
    { key: "gpu_layers", value: null });
  for (const key of ["context", "flash_attention"]) {
    assert.throws(() => actionRequest("hardware_set", state, { key, value: null }), /hardware/i);
  }
  assert.throws(() => actionRequest("hardware_set", state, { key: "gpu_layers" }), /value/i);
});

test("backend device accepts only Auto, CPU and CUDA", () => {
  for (const device of ["auto", "cpu", "cuda"]) {
    assert.deepEqual(actionRequest("hardware_set", state, { key: "device", value: device }).args,
      { key: "device", value: device });
  }
  for (const value of ["vulkan", "AUTO", "", null, 1]) {
    assert.throws(() => actionRequest("hardware_set", state, { key: "device", value }), /backend device/i);
  }
});

test("chat payloads never carry a native authority argument", () => {
  assert.deepEqual(actionRequest("chat_send", state, { text: "Explain this." }).args, { text: "Explain this." });
  assert.deepEqual(actionRequest("chat_cancel", state, {}).args, {});
  assert.deepEqual(actionRequest("chat_mode_set", state, { conversation: false }).args, { conversation: false });
  assert.deepEqual(actionRequest("chat_clear", state, {}).args, {});
});

test("history and update payloads match the contract", () => {
  assert.deepEqual(actionRequest("history_enable", state, { enabled: true }).args, { enabled: true });
  assert.deepEqual(actionRequest("history_clear", state, {}).args, {});
  assert.deepEqual(actionRequest("update_stage", state, { archive: "C:/stet.zip" }).args, { archive: "C:/stet.zip" });
  assert.deepEqual(actionRequest("open_view", state, { view: "settings.writing" }).args, { view: "settings.writing" });
});

test("protected terms are trimmed by the UI contract, not silently empty", () => {
  assert.deepEqual(actionRequest("protected_term_add", state, { term: "  Stet  " }).args, { term: "Stet" });
  assert.throws(() => actionRequest("protected_term_add", state, { term: "   " }), /term/i);
  assert.deepEqual(actionRequest("protected_term_remove", state, { term: "Stet" }).args, { term: "Stet" });
});

test("job defaults to zero when inspect has not arrived yet", () => {
  assert.equal(actionRequest("discard", null, {}).job, 0);
  assert.equal(actionRequest("undo", { job: 4 }, {}).job, 4);
});

test("commands outside action use only the frozen §5 names", () => {
  assert.deepEqual(commandRequest("inspect", {}), { command: "inspect", payload: {} });
  assert.deepEqual(commandRequest("clipboard_copy", { source: "corrected" }), {
    command: "clipboard_copy", payload: { source: "corrected" },
  });
  assert.throws(() => commandRequest("write_file", {}), /Unknown command/);
  assert.throws(() => commandRequest("action", {}), /Unknown command/);
});
