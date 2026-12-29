/* Browser-only iteration harness: a mocked __TAURI__ bridge for web/dev.html.
   Not referenced by index.html and never shipped in the app root. Every action is
   recorded in window.__mock.log so a person or script can confirm the control
   actually dispatches the frozen contract name. */
(function () {
  "use strict";
  var params = new URLSearchParams(window.location.search);
  var scenario = params.get("scenario") || "";
  var navigateListeners = [];
  var noticeListeners = [];
  var mock = { log: [], state: null, emitNotice: emitNotice };
  window.__mock = mock;

  function deepClone(value) { return JSON.parse(JSON.stringify(value)); }

  function setPath(root, path, value) {
    var parts = String(path).split(".");
    var cursor = root;
    for (var index = 0; index < parts.length - 1; index += 1) {
      if (!cursor[parts[index]] || typeof cursor[parts[index]] !== "object") cursor[parts[index]] = {};
      cursor = cursor[parts[index]];
    }
    cursor[parts[parts.length - 1]] = value;
  }

  function getPath(root, path) {
    var cursor = root;
    for (var part of String(path).split(".")) {
      if (!cursor || typeof cursor !== "object") return undefined;
      cursor = cursor[part];
    }
    return cursor;
  }

  var settings = {
    general: { show_welcome: scenario === "welcome", startup_requested: false },
    backend: {
      executable: { path: "C:/llama/llama-server.exe", unavailable: false },
      device: "auto",
      preference: { requested: "auto", active_on_this_platform: false, detail: "inert on Windows; kept visible" }
    },
    models: {
      correction: { path: "C:/models/qwen2.5-7b-instruct-q4_k_m.gguf", unavailable: false, autoload: true, keep_loaded: true, idle_seconds: 300 },
      chat: { path: "", unavailable: false, separate: false, keep_loaded: false, idle_seconds: 60 },
      shared_hardware: {
        context_size_auto: { v1_value: true }, context_size: { v1_value: 12800 },
        gpu_layers: { v1_value: -1 }, flash_attn: { v1_value: false },
        threads: 8, batch: 512, ubatch: 256, parallel: 1, kv_cache_type_k: "q8_0",
        mtp_enabled: false, rope_freq_base: 0
      },
      recents: [
        { path: "C:/models/qwen2.5-7b-instruct-q4_k_m.gguf", unavailable: false },
        { path: "C:/models/old-model.gguf", unavailable: true }
      ]
    },
    inference: { base_sampling: { temperature: 0.8, top_k: 40 } },
    writing: {
      sampling: { temperature: 0, top_k: 1, top_p: 0.95, min_p: 0 },
      additional_instructions: "",
      protected_terms: ["Stet", "Obsidian"],
      tasks: [
        { id: "spelling", name: "Spelling Only", prompt: "Fix obvious typing and spelling errors." },
        { id: "full", name: "Full Correction", prompt: "Correct grammar and punctuation with minimal style change." },
        { id: "rewrite", name: "Rewrite & Polish", prompt: "Improve clarity and flow while retaining the writer's voice." }
      ],
      templates: [
        { id: "dictation", name: "Dictation Cleanup", prompt: "Clean up dictated text and punctuation." },
        { id: "notes", name: "Notes", prompt: "Convert prose to notes." }
      ],
      default_strength: "full",
      default_template: null,
      large_selection_warning_words: 1000
    },
    chat: { session_mode: scenario === "chat-single" ? "single" : "conversation", sampling: { temperature: 0.8, top_k: 40, top_p: 0.95, min_p: 0.05 } },
    shortcuts: { bindings: [] },
    history: { requested_enabled: true, limit: 200 }
  };

  var segments = [
    { text: "The algorithm " },
    { id: 1, text: "performance", original: "performence", restored: false },
    { text: " is great, but we need to fix the " },
    { id: 2, text: "memory", original: "memry", restored: false },
    { text: " leak before release.\n\nPlease " },
    { id: 3, text: "confirm", original: "give me a sign off", restored: false },
    { text: " when the issue is resolved." }
  ];

  var original = segments.map(function (segment) { return segment.original || segment.text; }).join("");
  var corrected = segments.map(function (segment) { return segment.text; }).join("");

  function entries() {
    return [
      { id: "a", ts: Date.now() - 600000, taskId: "full", strengthId: "full", delivery: "verified",
        preview: "The algorithm performance is great, but we need to fix the memory leak before release.",
        undone: false, undoAuthority: false },
      { id: "b", ts: Date.now() - 3600000, taskId: "spelling", strengthId: null, delivery: "failed",
        preview: "Draft was already clear; nothing was replaced.", undone: true, undoAuthority: false }
    ];
  }

  function detailFor(id) {
    if (scenario === "history-detail-missing") return { id: id, ts: Date.now(), taskId: "full", strengthId: "full", delivery: "verified", imported: true, undone: false, undoAuthority: false, original: "", corrected: "" };
    return {
      id: id, ts: Date.now() - 600000, taskId: "full", strengthId: "full", delivery: "verified",
      imported: false, undone: false, undoAuthority: false,
      original: original,
      corrected: corrected
    };
  }

  function baseState() {
    var failed = scenario === "error";
    var busy = scenario === "busy";
    var idle = scenario === "idle";
    return {
      busy: busy, job: idle ? 0 : 3, revision: idle ? 0 : 2,
      segments: idle ? [] : segments, original: idle ? "" : original,
      corrected: idle ? null : (busy ? null : corrected), stream: "The algorithm performance is great, but\u2026",
      eligible: !busy && !idle, delivery: scenario === "delivery-failed" ? { outcome: "failed", clipboard: false } : null,
      undoAvailable: scenario === "undo-live", retryArmed: false,
      status: busy ? "Correcting the selection locally." : "Ready. Select text in an editor and press F9.",
      modelState: failed ? "Error" : (idle ? "Unloaded" : "Ready"), availability: failed ? "Error" : (idle ? "Unloaded" : "Ready"),
      availabilityReason: failed ? "engine exited with code 1" : (idle ? "no model file" : null),
      server: settings.backend.executable.path, model: settings.models.correction.path,
      pathsRevision: 1, nativeReady: true, nativeError: null,
      diagnostics: scenario === "diagnostics", diagnosticError: scenario === "diagnostics" ? "" : null,
      hotkey: "F9",
      view: params.get("view") || (scenario === "welcome" ? "welcome" : "review"),
      settings: settings,
      hardware: {
        requested: { device: settings.backend.device, gpu_layers: settings.models.shared_hardware.gpu_layers, flash_attention: settings.models.shared_hardware.flash_attn },
        launched: { status: "launched", source: "launch-args", device: settings.backend.device === "cpu" ? "none" : "auto", gpu_layers: settings.models.shared_hardware.gpu_layers.auto === true ? "auto" : settings.models.shared_hardware.gpu_layers, flash_attention: settings.models.shared_hardware.flash_attn, fit: "on" },
        observed: { status: "unknown", source: null, layers_on_gpu: null, total_layers: null, device: null, flash_attention: null, flash_note: null },
        error: null
      },
      surfaces: {
        tasks: [
          { id: "spelling", name: "Spelling Only", builtin: true, available: true },
          { id: "full", name: "Full Correction", builtin: true, available: true },
          { id: "rewrite", name: "Rewrite & Polish", builtin: true, available: true },
          { id: "notes_prose", name: "Notes from prose", builtin: true, available: false, reason: "the Notes task body is not shipped in this build" }
        ],
        strengths: [
          { id: "spelling", name: "Spelling Only", builtin: true, available: true, taskId: "spelling", instructions: "Fix obvious typing and spelling errors." },
          { id: "full", name: "Full Correction", builtin: true, available: true, taskId: "full", instructions: "Correct grammar and punctuation with minimal style change." },
          { id: "rewrite", name: "Rewrite & Polish", builtin: true, available: true, taskId: "rewrite", instructions: "Improve clarity and flow while retaining the writer's voice." },
          { id: "custom-tighten", name: "Tighten", builtin: false, available: true, taskId: "full", instructions: "Cut filler and keep the point." },
          { id: "notes-prose", name: "Notes from Prose", builtin: false, taskId: "notes_prose", instructions: "Convert prose into notes.", available: false, reason: "the Notes task body is not shipped in this build" }
        ],
        templates: [
          { id: "dictation", name: "Dictation Cleanup", builtin: true, available: true, instructions: "Clean up dictated text and punctuation." },
          { id: "notes", name: "Notes", builtin: true, available: true, instructions: "Convert prose to notes." },
          { id: "professional", name: "Professional Tone", builtin: true, available: true, instructions: "Use a polished, professional tone." },
          { id: "notes-existing", name: "Edit existing notes", builtin: false, available: false, reason: "the Edit-notes task body is not shipped in this build", instructions: "Apply changes to existing notes." }
        ]
      },
      shortcuts: [
        { id: "review", binding: "F9", mode: "panel", taskId: "full", conflict: null },
        { id: "silent", binding: "F10", mode: "silent", taskId: "spelling", conflict: scenario === "conflict" ? "F10 is already used by another application" : null },
        { id: "rewrite", binding: "Shift+F9", mode: "panel", taskId: "rewrite", conflict: null }
      ],
      history: {
        enabled: scenario !== "history-off",
        count: entries().length, cap: 200, entries: entries(), detail: null
      },
      settingsPaths: [
        "general.show_welcome", "general.startup_requested", "general.startup_registered_when_imported",
        "backend.executable", "backend.device", "backend.preference", "models.correction.path", "models.chat.path",
        "models.correction.keep_loaded", "models.correction.idle_seconds", "models.chat.separate",
        "models.correction.autoload", "models.chat.keep_loaded", "models.chat.idle_seconds",
        "models.shared_hardware.gpu_layers", "models.shared_hardware.context_size",
        "models.shared_hardware.flash_attn", "models.shared_hardware.context_size_auto",
        "writing.additional_instructions", "writing.sampling", "writing.sampling.temperature",
        "writing.sampling.top_k", "writing.sampling.top_p", "writing.sampling.min_p",
        "writing.default_strength", "writing.default_template",
        "chat.session_mode", "chat.sampling", "chat.sampling.temperature", "chat.sampling.top_k",
        "chat.sampling.top_p", "chat.sampling.min_p", "history.requested_enabled"
      ],
      settingsReadonlyPaths: [
        "models.shared_hardware.threads", "models.shared_hardware.batch", "models.shared_hardware.ubatch",
        "models.shared_hardware.parallel", "models.shared_hardware.kv_cache_type_k",
        "models.shared_hardware.mtp_enabled", "models.shared_hardware.rope_freq_base",
        "models.shared_hardware.mtp_max_draft", "models.shared_hardware.mtp_min_draft",
        "models.shared_hardware.rope_freq_scale", "models.chat.hardware_overrides.kv_cache_type_k",
        "history.limit", "writing.large_selection_warning_words", "inference.base_sampling.temperature",
        "inference.base_sampling.top_k", "inference.cache_prompt"
      ],
      chat: {
        available: scenario !== "chat-unavailable",
        disabledReason: scenario === "chat-unavailable" ? "No chat model is configured and the correction model is not loaded." : null,
        conversationMode: settings.chat.session_mode !== "single",
        modelPath: null,
        messages: scenario === "chat-messages" ? [
          { role: "user", text: "What is this paragraph asking me to do?" },
          { role: "assistant", text: "It asks you to review the correction and confirm when the issue is resolved." }
        ] : [],
        busy: false,
        modelState: "Ready"
      },
      update: {
        phase: scenario === "update" ? "staged" : "idle",
        currentVersion: "0.1.0",
        installedVersion: "0.1.0",
        availableVersion: scenario === "update" ? "0.2.0" : null,
        stagedVersion: scenario === "update" ? "0.2.0" : null,
        signatureStatus: "unsigned", error: null, busy: false,
        restartRequired: false, pendingStaging: [], pointerPartial: null
      },
      tray: { available: true },
      chunks: { count: 1, reason: null }
    };
  }

  var state = baseState();
  state.download = {status:"idle",receivedBytes:0,totalBytes:0};
  state.downloadCatalog = {
    backends:[
      {id:"llama-b13368-cuda-12.4-x64",name:"NVIDIA CUDA 12 (GPU)",recommended:true,bytes:780986837,licenses:[{name:"MIT (llama.cpp project)",url:"https://raw.githubusercontent.com/ggml-org/llama.cpp/b13368/LICENSE"},{name:"NVIDIA CUDA Toolkit 12.4 EULA",url:"https://docs.nvidia.com/cuda/archive/12.4.0/eula/index.html"}]},
      {id:"llama-b13368-cpu-x64",name:"CPU",recommended:false,bytes:27446602,licenses:[{name:"MIT (llama.cpp project)",url:"https://raw.githubusercontent.com/ggml-org/llama.cpp/b13368/LICENSE"}]}
    ],
    models:[
      {id:"stetlm-1.7b-q4",name:"StetLM-1.7B-UD-Q4_K_XL.gguf",bytes:1717836864,candidate:false,recommended:true,license:"LFM Open License v1.0",licenseUrl:"https://huggingface.co/LiquidAI/LFM3-1.7B/blob/main/LICENSE",samplingPreset:{temperature:0.1,top_k:1,top_p:1,min_p:0}},
      {id:"stetlm-1.7b-q8",name:"StetLM-1.7B-Q8_0.gguf",bytes:2214768736,candidate:true,recommended:false,license:"LFM Open License v1.0",licenseUrl:"https://huggingface.co/LiquidAI/LFM3-1.7B/blob/main/LICENSE",samplingPreset:{temperature:0.1,top_k:1,top_p:1,min_p:0}}
    ]
  };
  if (scenario === "missing" || scenario === "missing-model" || scenario === "missing-downloading") {
    state.job = 0; state.segments = []; state.original = ""; state.corrected = null; state.eligible = false;
    var requestedView = params.get("view");
    state.settings.general.show_welcome = !requestedView || requestedView === "welcome";
    state.settings.backend.executable = scenario === "missing-model"
      ? { path: "C:/Users/demo/AppData/Local/Stet/V2/downloads/runtime/llama-server.exe", unavailable: false }
      : { path: "", unavailable: true };
    state.settings.models.correction.path = "";
    state.settings.models.correction.unavailable = true;
    state.settings.models.recents = [];
    state.server = state.settings.backend.executable.path;
    state.model = "";
    state.availability = "Missing";
    state.modelState = "Unloaded";
    state.availabilityReason = scenario === "missing-model" ? "no model file" : "no server path";
    state.hardware.launched = null;
    state.hardware.observed = null;
    state.chat.available = false;
    state.chat.disabledReason = "Choose a local server and GGUF model to use Chat.";
    if (!params.get("view")) state.view = "welcome";
    if (scenario === "missing-downloading") {
      state.busy = true;
      state.download = { status: "downloading", name: "llama-b13368-bin-win-cuda-12.4-x64.zip", receivedBytes: 312000000, totalBytes: 780986837, error: null };
    }
  }
  if (scenario === "download" || scenario === "download-error") {
    state.job = 0; state.busy = scenario === "download";
    state.availability = "Unloaded"; state.modelState = "Unloaded";
    state.hardware.launched = null;
    state.hardware.observed = null;
    state.download = {status:scenario === "download" ? "downloading" : "error",
      name:"Qwen3.8-2B-Q8_0.gguf",receivedBytes:1200000000,totalBytes:2076674432,
      error:scenario === "download-error" ? "Connection stopped. Partial files were retained; retry or choose a local file." : null};
  }
  if (scenario === "clipboard-recovery") {
    state.captureInfo = { method: "clipboard_capture", controlType: "NonUia", className: "Window", replaceable: true, selectionVerified: false, verificationMode: "window_only" };
    state.delivery = {
      outcome: "uncertain(verify_unavailable)",
      clipboard: "deferred_unobserved",
      events: 4,
      proofConsumed: true,
      checks: {
        window_exists: true,
        process_alive: true,
        foreground_window_matches: true,
        foreground_process_matches: true,
        admitted_on_window_only: true,
        paste_inserted_events: 4,
        paste_receipt: false,
        paste_selection_proven: false
      }
    };
    state.clipboardRecovery = true;
    state.clipboardRecoveryRestorable = true;
    state.eligible = false;
    state.status = "Check the result in your editor before starting another replacement. Copy corrected remains available for recovery.";
  }
  if (scenario === "refused") {
    // A refused correction keeps the model's output as evidence and states why nothing
    // was applied. This is the layout the owner asked to be readable at 760x560.
    state.corrected = null;
    state.delivery = null;
    state.rejected = {
      job: state.job,
      code: "admission_syntax_mismatch",
      reason: "The model's output was rejected: it changed the document's formatted syntax or markup. Nothing was replaced and your original is retained.",
      text: "The algorithm performance is great, but we need to fix the memry bottleneck before the next release.\n\nThe model also returned a note about its own reasoning, which is refused as evidence."
    };
  }
  mock.state = state;

  function emitNotice(text) {
    for (var listener of noticeListeners) listener({ payload: { text: text } });
  }

  function emitNavigate(view) {
    for (var listener of navigateListeners) listener({ payload: { view: view } });
  }

  var handlers = {
    download_start: function () { throw new Error("Browser preview only: downloads run in the Windows app."); },
    open_view: function (args) { state.view = args.view; },
    settings_set: function (args) { setPath(state.settings, args.path, args.value); },
    settings_reset: function (args) { emitNotice("Section " + args.section + " reset to defaults (mock)."); },
    shortcut_set: function (args) {
      var row = state.shortcuts.find(function (item) { return item.id === args.id; });
      if (!row) return;
      if (state.shortcuts.some(function (item) { return item.id !== args.id && item.binding.toLowerCase() === args.binding.toLowerCase(); })) {
        row.conflict = args.binding + " is already assigned";
        emitNotice("Shortcut conflict: " + row.conflict + " (not applied)");
        return;
      }
      row.conflict = null;
      row.binding = args.binding;
      row.mode = args.mode;
      row.taskId = args.taskId;
    },
    shortcut_add: function (args) {
      var count = state.shortcuts.filter(function (item) { return /^custom-\d+$/.test(item.id); }).length;
      state.shortcuts.push({ id: "custom-" + (count + 1), binding: args.binding, mode: args.mode,
        taskId: args.taskId, taskName: "Full Correction", taskKind: "task", taskAvailable: true,
        taskReason: null, conflict: null });
    },
    shortcut_reset: function (args) {
      var defaults = { review: "F9", silent: "F10", rewrite: "Shift+F9" };
      var row = state.shortcuts.find(function (item) { return item.id === args.id; });
      if (row && defaults[args.id]) { row.binding = defaults[args.id]; row.conflict = null; }
    },
    shortcut_remove: function (args) {
      state.shortcuts = state.shortcuts.filter(function (item) { return item.id !== args.id; });
    },
    strength_select: function (args) { state.settings.writing.default_strength = args.id; state.settings.writing.default_template = null; },
    strength_upsert: function (args) {
      var id = args.id || "custom-" + String(args.name).toLowerCase().replace(/[^a-z0-9]+/g, "-");
      var rows = state.surfaces.strengths;
      var row = rows.find(function (item) { return item.id === id; });
      if (row) { row.name = args.name; row.instructions = args.instructions; }
      else rows.push({ id: id, name: args.name, builtin: false, taskId: args.taskId, instructions: args.instructions });
    },
    template_select: function (args) { state.settings.writing.default_template = args.id; },
    template_upsert: function (args) {
      var id = args.id || "custom-" + String(args.name).toLowerCase().replace(/[^a-z0-9]+/g, "-");
      var rows = state.surfaces.templates;
      var row = rows.find(function (item) { return item.id === id; });
      if (row) { row.name = args.name; row.instructions = args.instructions; }
      else rows.push({ id: id, name: args.name, builtin: false, instructions: args.instructions });
    },
    chat_model_set: function (args) {
      state.chat.modelPath = args.path;
      state.settings.models.chat.path = args.path || "";
    },
    protected_term_add: function (args) { if (!state.settings.writing.protected_terms.includes(args.term)) state.settings.writing.protected_terms.push(args.term); },
    protected_term_remove: function (args) {
      state.settings.writing.protected_terms = state.settings.writing.protected_terms.filter(function (term) { return term !== args.term; });
    },
    additional_instructions_set: function (args) { state.settings.writing.additional_instructions = args.text; },
    sampling_preset: function (args) {
      var entry = state.downloadCatalog.models.find(function (item) { return item.id === args.id; });
      if (!entry || !entry.samplingPreset || ["writing","chat"].indexOf(args.scope) < 0) throw new Error("Choose an active model and sampling scope.");
      setPath(state.settings, args.scope + ".sampling", JSON.parse(JSON.stringify(entry.samplingPreset)));
    },
    sampling_set: function (args) { setPath(state.settings, args.scope + ".sampling." + args.key, args.value); },
    paths_set: function (args) {
      state.settings.backend.executable.path = args.server;
      state.settings.backend.executable.unavailable = !args.server;
      state.settings.models.correction.path = args.model;
      state.settings.models.correction.unavailable = !args.model;
      state.server = args.server;
      state.model = args.model;
      state.pathsRevision += 1;
    },
    recents_use: function (args) {
      state.settings.models.correction.path = args.path;
      state.model = args.path;
      state.pathsRevision += 1;
    },
    hardware_set: function (args) {
      if (args.key === "device") {
        state.settings.backend.device = args.value;
        state.hardware.requested.device = args.value;
        state.hardware.launched.device = args.value === "cpu" ? "none" : "auto";
        if (args.value === "cuda") state.hardware.error = "CUDA was requested, but the selected server reported no usable CUDA device. The request was kept.";
        else state.hardware.error = null;
      } else {
        state.settings.models.shared_hardware[args.key] = args.value;
        state.hardware.requested[args.key] = args.value;
      }
    },
    model_unload: function () { state.availability = "Unloaded"; state.modelState = "Unloaded"; state.availabilityReason = "no model file"; },
    model_restart: function () { state.availability = "Loading"; state.modelState = "Loading"; state.availabilityReason = null; },
    chat_send: function (args) {
      state.chat.messages.push({ role: "user", text: args.text });
      state.chat.busy = true;
      setTimeout(function () {
        state.chat.messages.push({ role: "assistant", text: "Mock answer about: " + args.text + " The running app would answer locally with the selected text as context." });
        state.chat.busy = false;
        emitNotice("Mock chat reply arrived. No clipboard or document was touched.");
      }, 700);
    },
    chat_cancel: function () { state.chat.busy = false; },
    chat_mode_set: function (args) {
      state.chat.conversationMode = args.conversation;
      state.settings.chat.session_mode = args.conversation ? "conversation" : "single";
    },
    chat_clear: function () { state.chat.messages = []; },
    history_enable: function (args) {
      state.history.enabled = args.enabled;
      state.settings.history.requested_enabled = args.enabled;
      if (args.enabled && state.history.entries.length === 0) {
        state.history.entries = entries();
        state.history.count = 2;
      }
    },
    history_clear: function () { state.history.entries = []; state.history.count = 0; state.history.detail = null; },
    history_open: function (args) { state.history.detail = detailFor(args.id); },
    history_close: function () { state.history.detail = null; },
    update_check: function () { state.update.availableVersion = "0.2.0"; state.update.stagedVersion = null; state.update.phase = "idle"; },
    update_stage: function (args) { state.update.stagedVersion = "0.2.0"; state.update.phase = "staged"; emitNotice("Mock archive staged: " + args.archive); },
    update_install: function () { state.update.stagedVersion = null; state.update.phase = "restart-required"; state.update.restartRequired = true; emitNotice("Mock update published; restart required."); },
    update_restart: function () { emitNotice("Mock restart requested."); },
    update_rollback: function () { state.update.phase = "restart-required"; state.update.restartRequired = true; emitNotice("Mock rollback published; restart required."); },
    update_recover: function () { emitNotice("Mock recovery report refreshed."); },
    welcome_dismiss: function () { state.settings.general.show_welcome = false; },
    open_help: function () { state.view = "about"; },
    choose_server: function () { state.settings.backend.executable.path = "C:/mock/llama-server.exe"; state.settings.backend.executable.unavailable = false; state.server = state.settings.backend.executable.path; state.pathsRevision += 1; },
    choose_model: function () { state.settings.models.correction.path = "C:/mock/model.gguf"; state.settings.models.correction.unavailable = false; state.model = state.settings.models.correction.path; state.pathsRevision += 1; },
    load: function () { state.availability = "Ready"; state.modelState = "Ready"; state.availabilityReason = null; },
    clipboard_restore: function () { state.clipboardRecovery = false; state.clipboardRecoveryRestorable = false; state.status = "Prior clipboard restored (mock)."; },
    clipboard_keep: function () { state.clipboardRecovery = false; state.clipboardRecoveryRestorable = false; state.status = "Current clipboard kept (mock)."; },
    replace: function () { state.delivery = { outcome: "verified", clipboard: false }; state.undoAvailable = true; state.status = "Replacement verified (mock)."; },
    retry: function () { state.delivery = { outcome: "verified", clipboard: false }; },
    undo: function () { state.undoAvailable = false; state.status = "Replacement undone (mock)."; },
    rerun: function () { state.busy = true; state.corrected = null; state.eligible = false; setTimeout(function () { state.busy = false; state.corrected = corrected; state.eligible = true; }, 600); },
    discard: function () {
      state.job = 0; state.corrected = null; state.segments = []; state.original = "";
      state.delivery = null; state.undoAvailable = false; state.eligible = false; state.busy = false;
    },
    cancel: function () { state.busy = false; state.corrected = corrected; state.eligible = true; },
    edit: function (args) {
      if (args.restore) {
        var kept = state.segments.find(function (segment) { return segment.id === args.id; });
        if (kept) { kept.text = kept.original; kept.restored = true; }
      } else {
        var changed = state.segments.find(function (segment) { return segment.id === args.id; });
        if (changed) changed.text = args.text;
      }
      state.corrected = state.segments.map(function (segment) { return segment.text; }).join("");
      state.revision += 1;
    }
  };

  async function invoke(command, payload) {
    payload = payload || {};
    mock.log.push({ command: command, payload: deepClone(payload), at: Date.now() });
    if (command === "inspect") return deepClone(state);
    if (command === "save_edit") {
      if (payload.job !== state.job || payload.args?.revision !== state.revision) {
        throw new Error("The proof changed. Review the current result before acting.");
      }
      handlers.edit(payload.args);
      return null;
    }
    if (command === "action") {
      var handler = handlers[payload.name];
      if (!handler) throw new Error("Mock host does not implement action " + payload.name);
      handler(payload.args || {});
      return null;
    }
    if (command === "clipboard_copy") {
      if (payload.source === "chat") {
        var msgs = state.chat && Array.isArray(state.chat.messages) ? state.chat.messages : [];
        var chosen = typeof payload.messageIndex === "number" && msgs[payload.messageIndex] && msgs[payload.messageIndex].role === "assistant"
          ? msgs[payload.messageIndex]
          : msgs.filter(function (turn) { return turn.role === "assistant"; }).pop();
        return chosen && chosen.text ? [...chosen.text].length : 0;
      }
      var selection = payload.selection;
      var text = typeof selection === "string" && selection.length > 0 ? selection : "";
      return text ? [...text].length : 0;
    }
    if (command === "window_command") return null;
    if (command === "set_diagnostics") { state.diagnostics = payload.enabled === true; return null; }
    if (command === "shortcut_recording") return null; // DOM recording only; no OS hotkeys in the preview.
    if (command === "choose_update_archive") return "C:/mock/stet-v2-0.2.0.zip";
    if (command === "choose_chat_model") return "C:/mock/chat-model.gguf";
    if (command === "export_diagnostics") return "C:/mock/stet-diagnostics-redacted.txt";
    if (command === "open_logs") { emitNotice("Mock: the native app would open the log folder."); return null; }
    throw new Error("Mock host does not implement command " + command);
  }

  window.__TAURI__ = {
    core: { invoke: invoke },
    event: {
      listen: async function (name, handler) {
        if (name === "stet://navigate") navigateListeners.push(handler);
        if (name === "stet://notice") noticeListeners.push(handler);
        return function () {};
      }
    }
  };

  if (params.get("view")) {
    state.view = params.get("view");
  }

  // Dev-only: scroll every scrollable surface so a capture can prove the bottom
  // of a short window is reachable rather than clipped.
  if (params.get("scroll") === "bottom" || params.get("scroll") === "downloads") {
    window.addEventListener("load", function () {
      setTimeout(function () {
        if (params.get("scroll") === "downloads") {
          var dl = document.getElementById("model-downloads");
          if (dl && typeof dl.scrollIntoView === "function") dl.scrollIntoView({ block: "start" });
          return;
        }
        var nodes = document.querySelectorAll("main, .setting-panel, .review-document, .history-detail, .chat-surface, .about-mount");
        nodes.forEach(function (node) { node.scrollTop = node.scrollHeight; });
        document.body.dataset.scrollinfo = Array.prototype.map.call(nodes, function (node) {
          return (node.id || node.className) + "=" + node.scrollTop + "/" + Math.max(0, node.scrollHeight - node.clientHeight);
        }).join("|");
      }, 900);
    });
  }

  // Dev-only layout probe for the harness (metrics only, no product behaviour).
  if (params.get("layout") === "1") {
    window.addEventListener("load", function () {
      setTimeout(function () {
        var selectors = [".view.active", ".settings-grid", ".setting-panel", "main", "#view-settings"];
        var reviewWindow = document.querySelector("#view-review .window");
        var foot = document.querySelector("#view-review .window-foot");
        var actions = document.getElementById("review-actions");
        var rect = function (node) { return node ? Math.round(node.getBoundingClientRect().bottom) : -1; };
        document.body.dataset.layout = "inner=" + window.innerHeight + "x" + window.innerWidth
          + "|windowBottom=" + rect(reviewWindow)
          + "|footBottom=" + rect(foot)
          + "|actionsBottom=" + rect(actions)
          + "|" + selectors.map(function (selector) {
          var node = document.querySelector(selector);
          if (!node) return selector + "=null";
          var style = getComputedStyle(node);
          return selector + "=" + [node.clientHeight, node.scrollHeight, style.display, style.flex, style.minHeight, style.overflowY].join(",");
        }).join("|");
      }, 1400);
    });
  }

  // Automated dispatch evidence for the harness: click every enabled control,
  // then write the frozen action names the app actually sent into the DOM.
  if (params.get("autodispatch") === "1") {
    window.addEventListener("load", function () {
      setTimeout(function () {
        var clicked = [];
        document.querySelectorAll("[data-action]").forEach(function (node) {
          if (!node.disabled) {
            node.click();
            clicked.push(node.dataset.action);
          }
        });
        setTimeout(function () {
          var actions = mock.log
            .filter(function (entry) { return entry.command === "action"; })
            .map(function (entry) { return entry.payload.name; });
          var result = document.createElement("pre");
          result.id = "dispatch-result";
          result.textContent = JSON.stringify({ clicked: clicked, actions: actions });
          document.body.append(result);
        }, 900);
      }, 1200);
    });
  }
  mock.emitNavigate = emitNavigate;
  mock.emitNotice = emitNotice;
  mock.scenario = scenario;
})();
