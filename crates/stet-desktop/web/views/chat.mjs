// Chat render model. Chat has no native authority: it never pastes, replaces or
// injects input, and it exposes no copy action of its own.
function object(value) {
  return value && typeof value === "object" ? value : {};
}

export function chatModel(state, draft) {
  var chat = object(state && state.chat);
  var available = chat.available === true;
  var busy = chat.busy === true;
  var messages = Array.isArray(chat.messages) ? chat.messages : [];
  var turns = messages.filter(function (message) {
    return message && typeof message.text === "string";
  }).map(function (message) {
    var assistant = message.role === "assistant";
    return { role: assistant ? "assistant" : "user", label: assistant ? "Stet" : "You", text: message.text };
  });
  var modelPath = typeof chat.modelPath === "string" && chat.modelPath !== "" ? chat.modelPath : null;
  var text = typeof draft === "string" ? draft : "";
  var disabledReason = typeof chat.disabledReason === "string" && chat.disabledReason !== ""
    ? chat.disabledReason
    : "Chat is unavailable.";
  return {
    available: available,
    disabledReason: available ? null : disabledReason,
    busy: busy,
    stream: busy && typeof chat.stream === "string" ? chat.stream : "",
    error: typeof chat.error === "string" ? chat.error : null,
    turns: turns,
    empty: turns.length === 0,
    emptyTitle: available ? "Ask about your selected text" : "Chat is unavailable",
    emptyBody: available
      ? "The answer appears here. Chat reads the selection you are reviewing; it never edits another app."
      : disabledReason,
    modeLabel: chat.conversationMode === false
      ? "Single response \u00b7 each message starts fresh"
      : "Conversation \u00b7 remembers earlier messages",
    usesSeparateModel: modelPath !== null,
    modelLine: modelPath === null ? "Chat uses the correction model (inherit)." : "Chat model: " + modelPath,
    modelState: typeof chat.modelState === "string" ? chat.modelState : "Unknown",
    canSend: available && !busy && text.trim() !== "",
    canCancel: busy,
    canClear: turns.length > 0 && !busy,
    copyAction: null,
  };
}

// Enter sends only while the composer owns focus, without modifiers, and never
// while an IME composition is open.
export function shouldSendOnEnter(event) {
  var source = event && typeof event === "object" ? event : {};
  return source.key === "Enter"
    && source.targetIsComposer !== false
    && source.shiftKey !== true
    && source.ctrlKey !== true
    && source.altKey !== true
    && source.metaKey !== true
    && source.isComposing !== true;
}
