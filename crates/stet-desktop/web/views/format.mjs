// Text and number formatting shared by every surface. Pure; no DOM, no host access.
export function clipLabel(text, max = 180) {
  var chars = [...String(text == null ? "" : text)];
  if (chars.length <= max) return chars.join("");
  return chars.slice(0, max).join("") + "\u2026";
}

export function characterCount(text) {
  return [...String(text == null ? "" : text)].length;
}

export function formatCount(value) {
  var number = Number(value);
  if (!Number.isFinite(number)) return "0";
  return Math.trunc(number).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}

export function plural(count, one, many) {
  return Number(count) === 1 ? one : many;
}

export function relativeTime(timestamp, now = Date.now()) {
  var value = Number(timestamp);
  if (!Number.isFinite(value)) return "";
  var delta = Math.max(0, now - value);
  var minute = 60000;
  var hour = 3600000;
  if (delta < minute) return "just now";
  if (delta < hour) return Math.round(delta / minute) + " min ago";
  if (delta < 24 * hour) return Math.round(delta / hour) + " h ago";
  return new Date(value).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

// History timestamps are milliseconds since epoch; seconds would render 1970.
export function formatTimestamp(timestamp) {
  var value = Number(timestamp);
  if (!Number.isFinite(value) || value <= 0) return "Unknown time";
  return new Date(value).toLocaleString(undefined, {
    day: "2-digit", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit",
  });
}

// ---------------------------------------------------------------------------
// Measured elapsed time. The only progress this build can show is time since
// the host started the current operation; no percentage exists anywhere, so
// none is ever formatted here.
export function elapsedLabel(startedAt, now) {
  var start = Number(startedAt);
  var current = Number(now);
  if (!Number.isFinite(current)) current = Date.now();
  if (!Number.isFinite(start) || start <= 0) return "";
  var seconds = Math.max(0, Math.round((current - start) / 1000));
  if (seconds < 1) return "just started";
  if (seconds < 60) return seconds + " s";
  var minutes = Math.floor(seconds / 60);
  var rest = seconds % 60;
  return minutes + " min" + (rest ? " " + rest + " s" : "");
}

// Phases that carry the host's own fixed time budget. A load states the budget it
// was started with; nothing here estimates a share of it.
var LOAD_PHASES = { "Loading model": true, "Restarting model": true };

export function isLoadPhase(phase) {
  return LOAD_PHASES[phase] === true;
}

// One phrasing for a running operation on every surface: the host's phase name, the
// measured time since the host started it, and the stated budget when there is one.
export function operationLine(phase, startedAt, now) {
  var name = String(phase == null ? "" : phase);
  if (name === "") return "";
  var elapsed = elapsedLabel(startedAt, now);
  var line = name + "\u2026" + (elapsed ? " " + elapsed : "");
  if (LOAD_PHASES[name]) line += " \u00b7 up to 2 min";
  return line;
}

// Host delivery verdicts are internal tokens ("refused(target_mismatch)",
// "untouched"). Every surface renders prose instead; the token itself only ever
// reaches the routine log.
export function deliveryProse(outcome, clipboard, operation) {
  var verdict = String(outcome == null ? "" : outcome);
  var clip = String(clipboard == null ? "" : clipboard);
  var action = operation === "undo" ? "Undo" : "Replacement";
  var line;
  if (verdict === "verified") line = action + " verified.";
  else if (verdict === "applied") line = action + " applied.";
  else if (verdict === "failed") line = action + " attempted; the result could not be verified.";
  else if (verdict === "cancelled") line = action + " cancelled before pasting.";
  else if (verdict.indexOf("refused(stale_job)") === 0) line = action + " refused: the saved editor target changed. Choose Retry replacement or Discard.";
  else if (verdict.indexOf("refused(shortcut_target_changed)") === 0) line = action + " refused: focus moved before pasting.";
  else if (verdict.indexOf("refused(unsupported_clipboard_format)") === 0) line = action + " stopped because Stet could not preserve a clipboard format.";
  else if (verdict.indexOf("refused(clipboard_recovery_pending)") === 0) line = action + " refused: a prior clipboard is still held for recovery.";
  else if (verdict.indexOf("refused(target_mismatch)") === 0) line = action + " refused: the selection changed.";
  else if (verdict.indexOf("refused(unsupported)") === 0) line = action + " refused: the editor selection could not be read again.";
  else if (verdict.indexOf("refused(") === 0 || verdict.indexOf("sidecar ") === 0) line = action + " refused before any text was inserted.";
  else line = action + " outcome unverified.";
  var clipLine;
  if (clip === "untouched") clipLine = "the clipboard was not changed";
  else if (clip === "restored") clipLine = "the previous clipboard was restored";
  else if (clip === "newer_copy_preserved") clipLine = "a newer clipboard copy was preserved";
  else if (clip === "deferred_unobserved") clipLine = "the clipboard was held for recovery";
  else if (clip === "not_restorable" || clip.indexOf("failed(") === 0) clipLine = "the previous clipboard could not be restored";
  else clipLine = "the clipboard state is unknown";
  return line + " " + clipLine.charAt(0).toUpperCase() + clipLine.slice(1) + ".";
}

// The host publishes availabilityReason as a terse internal token ("no server
// path", "no model file"). Every surface renders owner-facing prose for the
// tokens this build knows and passes an unknown reason through unchanged, so a
// new host reason is still shown rather than swallowed.
var AVAILABILITY_REASON_PROSE = {
  "no server path": "no local server chosen",
  "no model file": "no model file chosen",
  "the selected files are absent": "the chosen files are missing",
  "engine crashed": "the local server stopped",
};

export function availabilityReasonLabel(reason) {
  if (typeof reason !== "string" || reason === "") return "";
  var known = AVAILABILITY_REASON_PROSE[reason];
  return known === undefined ? reason : known;
}

// Short label for History rows.
export function deliveryLabel(delivery) {
  var value = String(delivery == null ? "" : delivery);
  if (value === "verified") return "Verified";
  if (value === "applied") return "Applied";
  if (value === "copied") return "Copied";
  if (value === "failed" || value === "uncertain") return "Unverified";
  if (value.indexOf("refused") === 0) return "Refused";
  return "Recorded";
}
