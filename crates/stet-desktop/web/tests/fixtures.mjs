// Shared inspect-payload fixtures for the pure view-model tests.
// Shape follows crates/stet-desktop/UI-CONTRACT.md §3 (incl. §14 rulings) exactly.
function merge(base, extra) {
  if (Array.isArray(base) || Array.isArray(extra)) return extra === undefined ? base : extra;
  if (base && typeof base === "object" && extra && typeof extra === "object") {
    const out = { ...base };
    for (const [key, value] of Object.entries(extra)) out[key] = merge(base[key], value);
    return out;
  }
  return extra === undefined ? base : extra;
}

export function inspect(overrides = {}) {
  const base = {
    platform: "windows",
    busy: false, job: 0, revision: 0, segments: [], original: "", corrected: null,
    eligible: false, delivery: null, undoAvailable: false, retryArmed: false,
    status: "Ready", modelState: "Unloaded", server: "", model: "", pathsRevision: 0,
    nativeReady: true, nativeError: null, diagnostics: false, diagnosticError: null,
    hotkey: "F9",
    availability: "Unloaded", availabilityReason: "no server path", view: "review",
    settings: {
      general: { show_welcome: true, startup_requested: false },
      backend: {
        executable: { path: "", unavailable: true },
        device: "auto",
        preference: { requested: "auto", active_on_this_platform: false, detail: "inert on Windows" },
      },
      models: {
        correction: { path: "", unavailable: true, autoload: true, keep_loaded: true, idle_seconds: 300 },
        chat: { path: "", unavailable: true, separate: false, keep_loaded: false, idle_seconds: 60 },
        shared_hardware: {
          context_size_auto: { v1_value: true }, context_size: { v1_value: 12800 },
          gpu_layers: { v1_value: -1 }, flash_attn: { v1_value: "auto" },
          threads: 4, batch: 512, ubatch: 256, parallel: 1,
        },
        recents: [],
      },
      inference: { base_sampling: { temperature: 0.8 } },
      writing: {
        sampling: { temperature: 0, top_k: 1, top_p: 0.95, min_p: 0 },
        additional_instructions: "", protected_terms: [],
        tasks: [], templates: [],
        default_strength: "full", default_template: null,
        default_task: { v1_value: "rewrite", resolved: "rewrite" },
        large_selection_warning_words: 1000,
      },
      chat: { session_mode: "conversation", sampling: { temperature: 0.8 } },
      shortcuts: { bindings: [] },
      history: { requested_enabled: false, limit: 200 },
    },
    surfaces: {
      tasks: [{ id: "full", name: "Full Correction", builtin: true }],
      strengths: [
        { id: "spelling", name: "Spelling Only", builtin: true, available: true, taskId: "spelling", instructions: "Fix obvious typing and spelling errors." },
        { id: "full", name: "Full Correction", builtin: true, available: true, taskId: "full", instructions: "Correct grammar and punctuation." },
        { id: "rewrite", name: "Rewrite & Polish", builtin: true, available: true, taskId: "rewrite", instructions: "Improve clarity while keeping voice." },
        { id: "tighten", name: "Tighten", builtin: false, available: true, taskId: "full", instructions: "Cut filler and keep the point." },
      ],
      templates: [
        { id: "dictation", name: "Dictation Cleanup", builtin: true, available: true, instructions: "Clean dictated text." },
        { id: "notes", name: "Notes", builtin: true, available: true, instructions: "Convert prose to notes." },
        { id: "professional", name: "Professional Tone", builtin: true, available: true, instructions: "Use a professional tone." },
        { id: "memo", name: "Memo", builtin: false, available: true, instructions: "Turn this into a short memo." },
      ],
    },
    shortcuts: [
      { id: "review", binding: "F9", mode: "panel", taskId: "full", conflict: null },
      { id: "silent", binding: "F10", mode: "silent", taskId: "spelling", conflict: null },
      { id: "rewrite", binding: "Shift+F9", mode: "panel", taskId: "rewrite", conflict: null },
    ],
    history: { enabled: false, count: 0, cap: 200, entries: [], detail: null },
    hardware: {
      requested: { device: "auto", gpu_layers: null, flash_attention: "auto" },
      launched: null,
      observed: null,
      error: null,
    },
    settingsPaths: [
      "general.show_welcome", "general.startup_requested",
      "backend.executable", "backend.device", "models.correction.path", "models.chat.path",
      "models.correction.autoload", "models.correction.keep_loaded", "models.correction.idle_seconds",
      "models.chat.keep_loaded", "models.chat.idle_seconds",
      "models.shared_hardware.gpu_layers", "models.shared_hardware.context_size",
      "models.shared_hardware.flash_attn",
      "writing.additional_instructions", "writing.sampling",
      "history.requested_enabled",
    ],
    settingsReadonlyPaths: [
      "models.shared_hardware.threads", "models.shared_hardware.batch",
      "models.shared_hardware.ubatch", "models.shared_hardware.parallel",
      "models.shared_hardware.kv_cache_type_k", "models.shared_hardware.mtp_enabled",
      "models.shared_hardware.rope_freq_base", "history.limit",
      "writing.large_selection_warning_words", "inference.base_sampling",
    ],
    chat: {
      available: true, disabledReason: null, conversationMode: true, modelPath: null,
      messages: [], busy: false, modelState: "Unloaded",
    },
    update: {
      currentVersion: "0.1.0", availableVersion: null, stagedVersion: null,
      signatureStatus: "unsigned", error: null, busy: false, pendingStaging: [],
    },
    tray: { available: true },
    chunks: { count: 1, reason: null },
    // Last completed run's measured sampler; effective null means not measured yet.
    sampling: {
      writing: { requested: { temperature: 0, top_k: 1, top_p: 0.95, min_p: 0 }, effective: null },
      chat: { requested: { temperature: 0.8, top_k: 40, top_p: 0.95, min_p: 0.05 }, effective: null },
    },
    hostWarning: null,
  };
  return merge(base, overrides);
}
