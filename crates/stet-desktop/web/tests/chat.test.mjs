import test from "node:test";
import assert from "node:assert/strict";
import { chatModel, shouldSendOnEnter, launchContextModel } from "../views/chat.mjs";
import { inspect } from "./fixtures.mjs";

const withMessages = inspect({ chat: {
  available: true, disabledReason: null, conversationMode: true, modelPath: null,
  messages: [{ role: "user", text: "What does this mean?" }, { role: "assistant", text: "It asks you to review." }],
  busy: false, modelState: "Ready",
} });

test("messages render as role-labelled turns with their exact text", () => {
  const model = chatModel(withMessages, "hello");
  assert.deepEqual(model.turns.map((turn) => turn.role), ["user", "assistant"]);
  assert.deepEqual(model.turns.map((turn) => turn.label), ["You", "Stet"]);
  assert.equal(model.turns[1].text, "It asks you to review.");
  assert.equal(model.empty, false);
});

test("streaming replies and failures reach the render model", () => {
  const busy = chatModel(inspect({ chat: { available: true, busy: true, stream: "Partial 😀", error: null } }), "");
  assert.equal(busy.stream, "Partial 😀");
  const failed = chatModel(inspect({ chat: { busy: false, stream: "discarded", error: "Chat cancelled" } }), "");
  assert.equal(failed.stream, "");
  assert.equal(failed.error, "Chat cancelled");
});

test("composer rules: send only when available, idle, non-empty and focused", () => {
  assert.equal(chatModel(withMessages, "  ").canSend, false);
  assert.equal(chatModel(withMessages, "hi").canSend, true);
  assert.equal(chatModel({ ...withMessages, chat: { ...withMessages.chat, busy: true } }, "hi").canSend, false);
  assert.equal(chatModel({ ...withMessages, chat: { ...withMessages.chat, available: false, disabledReason: "No chat model" } }, "hi").canSend, false);
});

test("unavailable chat exposes the host's disabled reason", () => {
  const model = chatModel(inspect({ chat: { available: false, disabledReason: "No chat model configured" } }), "");
  assert.equal(model.available, false);
  assert.equal(model.disabledReason, "No chat model configured");
  assert.match(model.emptyTitle, /unavailable/i);
});

test("empty conversation is explained, not faked", () => {
  const model = chatModel(inspect(), "");
  assert.equal(model.empty, true);
  assert.match(model.emptyTitle, /Ask about/i);
  // Clear conversation is only offered while there is something to clear.
  assert.equal(model.canClear, false);
  assert.equal(chatModel(withMessages, "").canClear, true);
});

test("mode line distinguishes conversation and single response", () => {
  assert.match(chatModel(withMessages, "").modeLabel, /Conversation/);
  const single = chatModel({ ...withMessages, chat: { ...withMessages.chat, conversationMode: false } }, "");
  assert.match(single.modeLabel, /Single response/);
});

test("model path null means inherit, a path means its own model", () => {
  assert.match(chatModel(withMessages, "").modelLine, /inherit/i);
  const own = chatModel({ ...withMessages, chat: { ...withMessages.chat, modelPath: "C:/models/chat.gguf" } }, "");
  assert.match(own.modelLine, /chat\.gguf/);
  assert.equal(own.usesSeparateModel, true);
});

test("Enter sends only in the composer, without modifiers or composition", () => {
  assert.equal(shouldSendOnEnter({ key: "Enter" }), true);
  assert.equal(shouldSendOnEnter({ key: "Enter", shiftKey: true }), false);
  assert.equal(shouldSendOnEnter({ key: "Enter", ctrlKey: true }), false);
  assert.equal(shouldSendOnEnter({ key: "Enter", isComposing: true }), false);
  assert.equal(shouldSendOnEnter({ key: "Enter", targetIsComposer: false }), false);
  assert.equal(shouldSendOnEnter({ key: "a" }), false);
});

test("messages keep Unicode and RTL content intact", () => {
  const text = "مرحبا 😀 e\u0301";
  const model = chatModel(inspect({ chat: { available: true, disabledReason: null, conversationMode: true, modelPath: null, messages: [{ role: "assistant", text }], busy: false, modelState: "Ready" } }), "");
  assert.equal(model.turns[0].text, text);
});

test("a busy turn offers cancel and never offers a paste path", () => {
  const model = chatModel({ ...withMessages, chat: { ...withMessages.chat, busy: true } }, "");
  assert.equal(model.canCancel, true);
  assert.equal(model.copyAction, null);
});

function contextRow(model, key) {
  return model.rows.find((row) => row.key === key);
}

test("launch disclosure keeps requested, launched, server-reported and measured apart", () => {
  const state = inspect({
    settings: { models: { shared_hardware: { context_size: 8192, flash_attn: true, gpu_layers: 20 } } },
    hardware: {
      launched: {
        status: "launched", context_size: 8192, flash_attention: "on", gpu_layers: 20,
        device: "cuda", backend_properties: { default_generation_settings: { n_ctx: 4096 }, total_slots: 1 },
      },
      observed: { flash_attention: "on", device: "cuda0", layers_on_gpu: 20, total_layers: 33 },
      context: { writing: { slot_capacity: 4096, input_tokens: 120 }, chat: null },
    },
  });
  const model = launchContextModel(state);
  const context = contextRow(model, "context");
  assert.deepEqual(context.cells.map((cell) => cell.value), ["8192", "8192", "4096", "4096"]);
  assert.equal(context.cells[2].detail, "1 slot(s)");
  assert.match(context.cells[3].detail, /last correction attempt/);
  const flash = contextRow(model, "flash");
  assert.deepEqual(flash.cells.map((cell) => cell.value), ["On", "on", "on"]);
  const layers = contextRow(model, "layers");
  assert.equal(layers.cells[2].value, "20 of 33 layers");
});

test("a separate chat model uses its own launch and never borrows the correction measurement", () => {
  const state = inspect({
    chat: { modelPath: "C:/models/chat.gguf" },
    settings: { models: {
      shared_hardware: { context_size: 8192, flash_attn: true, gpu_layers: 20 },
      chat: { hardware_overrides: { context_size: 16384, flash_attn: false, gpu_layers: 0 } },
    } },
    hardware: {
      chat: {
        launched: { context_size: 8192, flash_attention: "off", gpu_layers: 0, device: "cpu" },
        observed: { flash_attention: "off", device: "cpu" },
      },
      context: { writing: { slot_capacity: 8192 }, chat: null },
    },
  });
  const model = launchContextModel(state);
  assert.equal(model.separate, true);
  assert.match(model.sourceLine, /own model/);
  const flash = contextRow(model, "flash");
  assert.equal(flash.cells[0].value, "Off");
  assert.equal(flash.cells[0].detail, "chat override");
  const context = contextRow(model, "context");
  assert.equal(context.cells[0].value, "8192", "a chat context override is not applied");
  assert.match(context.note, /not applied/);
  assert.equal(context.cells[3].value, null, "a correction run is not a chat measurement");
  assert.match(context.cells[3].detail, /no run measured/);
});

test("a chat measurement wins over an older correction run on the same server", () => {
  const state = inspect({
    hardware: { context: { chat: { slot_capacity: 2048 }, writing: { slot_capacity: 8192 } } },
  });
  const context = contextRow(launchContextModel(state), "context");
  assert.equal(context.cells[3].value, "2048");
  assert.match(context.cells[3].detail, /last chat turn/);
});

test("an unmeasured launch reports nothing instead of borrowing the request", () => {
  const model = launchContextModel(inspect());
  const context = contextRow(model, "context");
  assert.equal(context.cells[1].value, null);
  assert.equal(context.cells[2].value, null);
  assert.equal(context.cells[3].value, null);
  assert.doesNotThrow(() => launchContextModel({}));
});

test("imported launch values show the request the host actually applies", () => {
  const imported = launchContextModel(inspect({ settings: { models: { shared_hardware: {
    gpu_layers: { v1_value: 999 }, flash_attn: { v1_value: true },
  } } } }));
  assert.equal(contextRow(imported, "layers").cells[0].value, "auto");
  assert.equal(contextRow(imported, "flash").cells[0].value, "auto");
  const explicit = launchContextModel(inspect({ settings: { models: { shared_hardware: { gpu_layers: { v1_value: 12 } } } } }));
  assert.equal(contextRow(explicit, "layers").cells[0].value, "12");
});

test("MTP is stated as not sent and its preserved values are not called active", () => {
  const state = inspect({ settings: { models: { shared_hardware: { mtp_enabled: false, mtp_max_draft: 3 } } } });
  const model = launchContextModel(state);
  assert.equal(model.mtp.sent, false);
  assert.equal(model.mtp.preserved, 2);
  assert.match(model.mtp.note, /not applied/);
});
