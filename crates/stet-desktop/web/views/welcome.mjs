// First-run welcome model. It shows only while general.show_welcome is true and
// never blocks Review: the nav and the dismiss path stay available.
import { availabilityModel, shortcutRows } from "./settings.mjs";

export function welcomeModel(state) {
  var availability = availabilityModel(state);
  var settings = state && state.settings && typeof state.settings === "object" ? state.settings : {};
  var general = settings.general && typeof settings.general === "object" ? settings.general : {};
  var models = settings.models && typeof settings.models === "object" ? settings.models : {};
  var correction = models.correction && typeof models.correction === "object" ? models.correction : {};
  var history = state && state.history && typeof state.history === "object" ? state.history : {};
  return {
    showWelcome: general.show_welcome === true,
    autoload: correction.autoload !== false,
    modelReady: availability.level === "ok",
    modelLabel: availability.text,
    modelReason: availability.reason,
    historyEnabled: history.enabled === true,
    shortcuts: shortcutRows(state).map(function (row) {
      return { binding: row.binding, modeLabel: row.modeLabel, taskName: row.taskName };
    }),
    // Clearly labelled illustrative sample: not the user's text and not a model run.
    // Segments keep both readings intact so the renderer can show an inline diff.
    sample: {
      label: "Illustrative sample \u2014 not your text",
      segments: [
        "We ",
        { del: "was", ins: "were" },
        " late ",
        { del: "becuase", ins: "because" },
        " the meeting ran long.",
      ],
    },
  };
}
