import test from "node:test";
import assert from "node:assert/strict";
import { chatModel, shouldSendOnEnter } from "../views/chat.mjs";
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
