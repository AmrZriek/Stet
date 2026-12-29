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

// ---------------------------------------------------------------------------
// Launch and context disclosure for Chat. Each value keeps its own source: the stored
// request, the resolved launch flags, what the server reported at startup, or the
// capacity the engine measured from `/slots` before a run. This model never derives one
// from another, and it never presents a preserved MTP value as active.

function at(root, path) {
  var node = root;
  var parts = path.split(".");
  for (var index = 0; index < parts.length; index += 1) {
    if (!node || typeof node !== "object") return undefined;
    node = node[parts[index]];
  }
  return node;
}

function leaf(value, key) {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    if (value.v1_value !== undefined) {
      // Mirrors hardware.rs: an imported 99/999 layer request becomes Auto, and an imported
      // Flash Attention boolean becomes Auto/Off. Any other imported count stays explicit.
      if (key === "gpu_layers" && (value.v1_value === 99 || value.v1_value === 999)) return "auto";
      if (key === "flash_attn") return value.v1_value === false ? "off" : "auto";
      return value.v1_value;
    }
    if (value.effective !== undefined && value.effective !== null) return value.effective;
    return null;
  }
  return value;
}

function text(value) {
  if (value === null || value === undefined || value === "") return null;
  if (typeof value === "boolean") return value ? "On" : "Off";
  if (typeof value === "number" || typeof value === "string") return String(value);
  return null;
}

export function launchContextModel(state) {
  var data = state || {};
  var hardware = object(data.hardware);
  var chatRuntime = object(hardware.chat);
  var separate = typeof data.chat?.modelPath === "string" && data.chat.modelPath !== "";
  // A separate chat model has its own launch. A shared backend's launch is the correction one.
  var launched = object(separate ? chatRuntime.launched : hardware.launched);
  var observed = object(separate ? chatRuntime.observed : hardware.observed);
  var shared = object(at(data, "settings.models.shared_hardware"));
  var overrides = object(at(data, "settings.models.chat.hardware_overrides"));
  var stored = function (key) {
    var overridden = separate && overrides[key] !== undefined && overrides[key] !== null;
    return {
      value: text(leaf(overridden ? overrides[key] : shared[key], key)),
      source: overridden ? "chat override" : "shared request",
    };
  };
  // Context is always the shared request: `hardware::requested` never reads a chat context
  // override. A stored override is disclosed but not shown as the requested value.
  var contextSetting = { value: text(leaf(shared.context_size, "context_size")), source: "shared request" };
  var contextOverridden = separate && overrides.context_size !== undefined && overrides.context_size !== null;
  var flashSetting = stored("flash_attn");
  var layersSetting = stored("gpu_layers");
  var measured = object(hardware.context);
  var chatMeasured = object(measured.chat);
  var writingMeasured = object(measured.writing);
  var capacity = null;
  if (text(chatMeasured.slot_capacity) !== null) {
    capacity = { value: text(chatMeasured.slot_capacity), source: "last chat turn" };
  } else if (!separate && text(writingMeasured.slot_capacity) !== null) {
    // The correction and chat backends are the same process here, and `/slots` capacity is
    // a property of that process. Label which run measured it.
    capacity = { value: text(writingMeasured.slot_capacity), source: "last correction attempt on the same server" };
  }
  var properties = object(launched.backend_properties);
  var defaults = object(properties.default_generation_settings);
  var serverContext = text(properties.n_ctx === undefined ? defaults.n_ctx : properties.n_ctx);
  var slots = text(properties.total_slots);
  var layers = null;
  if (text(observed.layers_on_gpu) !== null) {
    layers = text(observed.layers_on_gpu) + (text(observed.total_layers) === null ? "" : " of " + text(observed.total_layers)) + " layers";
  }
  var device = text(at(data, "settings.backend.device")) || "auto";
  var preservedMtp = ["mtp_enabled", "mtp_max_draft", "mtp_min_draft", "mtp_p_min"].filter(function (key) {
    return shared[key] !== undefined && shared[key] !== null;
  }).length;
  return {
    separate: separate,
    sourceLine: separate
      ? "Chat uses its own model. Launch values come from the chat server; the context request stays shared."
      : "Chat uses the correction server. Launch values and the measured capacity come from that same server.",
    rows: [
      {
        key: "context",
        label: "Context window",
        cells: [
          { label: "Requested", value: contextSetting.value, detail: contextSetting.source },
          { label: "Launched", value: text(launched.context_size), detail: "resolved launch" },
          { label: "Server-reported", value: serverContext, detail: slots === null ? "backend /props" : slots + " slot(s)" },
          { label: "Measured", value: capacity === null ? null : capacity.value, detail: capacity === null ? "no run measured" : capacity.source },
        ],
        note: contextOverridden
          ? "A chat context override is stored but not applied; context stays shared by correction and chat."
          : "Context is shared by correction and chat.",
      },
      {
        key: "flash",
        label: "Flash attention",
        cells: [
          { label: "Requested", value: flashSetting.value, detail: flashSetting.source },
          { label: "Launched", value: text(launched.flash_attention), detail: "resolved launch" },
          { label: "Reported", value: text(observed.flash_attention), detail: "server startup" },
        ],
        note: "A launched flag is what Stet passed; only the server report is an observation.",
      },
      {
        key: "layers",
        label: "GPU layers",
        cells: [
          { label: "Requested", value: layersSetting.value, detail: layersSetting.source },
          { label: "Launched", value: text(launched.gpu_layers), detail: "resolved launch" },
          { label: "Reported", value: layers, detail: "server startup" },
        ],
        note: "Auto is a request, not a claim that any layer ran on the GPU.",
      },
      {
        key: "device",
        label: "Device",
        cells: [
          { label: "Requested", value: device, detail: "shared by correction and chat" },
          { label: "Launched", value: text(launched.device), detail: "resolved launch" },
          { label: "Reported", value: text(observed.device), detail: "server startup" },
        ],
        note: "The device setting is shared; a chat model does not override it.",
      },
    ],
    mtp: {
      label: "MTP / speculative decoding",
      sent: false,
      preserved: preservedMtp,
      note: "Stet sends no draft-model or MTP options. Stored MTP values are preserved and not applied.",
    },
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
