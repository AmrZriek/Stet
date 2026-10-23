// Review render model: everything the proof surface shows and which native actions
// are live. Pure; the caller only applies DOM.
import { clipLabel, plural } from "./format.mjs";

function countChanges(state) {
  return Array.isArray(state && state.segments)
    ? state.segments.filter(function (segment) { return segment && segment.id && !segment.restored; }).length
    : 0;
}

function textOr(value, fallback) {
  if (typeof value === "string") return value;
  return fallback === undefined ? "" : fallback;
}

function action(available, reason, visible) {
  return { visible: visible === undefined ? true : visible, available: available, reason: available ? "" : reason };
}

export function reviewModel(state) {
  var data = state && typeof state === "object" ? state : {};
  var busy = data.busy === true;
  var job = Number.isFinite(Number(data.job)) ? Number(data.job) : 0;
  var corrected = typeof data.corrected === "string" ? data.corrected : null;
  var original = textOr(data.original);
  var delivery = data.delivery && typeof data.delivery === "object" ? data.delivery : null;
  var eligible = data.eligible === true;
  var undoAvailable = data.undoAvailable === true;
  var chat = data.chat && typeof data.chat === "object" ? data.chat : {};
  var changes = countChanges(data);
  var modelState = textOr(data.modelState, "Unloaded");
  var availability = textOr(data.availability, modelState);

  var busyReason = "A correction operation is running.";
  var documentKind = "empty";
  var documentText = "No correction yet.";
  if (corrected !== null) {
    documentKind = "diff";
    documentText = "";
  } else if (job !== 0) {
    documentKind = busy ? "streaming" : "incomplete";
    documentText = busy
      ? textOr(data.stream, "Waiting for model output\u2026")
      : "No complete correction was accepted. Your original is retained below.";
  }

  var hint;
  if (data.retryArmed === true) hint = "Reselect the original text in your editor, then press F9 to retry.";
  else if (delivery && delivery.outcome === "verified") hint = "Replacement verified. Select new text in your editor and press F9.";
  else if (modelState === "Loading") hint = "Loading the model, then correcting your selection. Keep the text selected; Cancel is available.";
  else if (job !== 0 && corrected !== null) hint = "Review the correction, then Replace selection. Discard review to capture new text.";
  else if (job !== 0 && busy) hint = "Correction in progress. The original is retained below.";
  else if (job !== 0 && availability !== "Ready") hint = "The model is not ready. Copy the original if needed, then discard this review and load the model before capturing again.";
  else if (job !== 0) hint = "No complete correction. Rerun from original, or discard to capture new text.";
  else hint = "Select text in an editor, then press F9.";

  var chunkCount = Number(data.chunks && data.chunks.count) || 1;
  var chunkReason = data.chunks && data.chunks.reason ? " \u00b7 " + data.chunks.reason : "";

  return {
    changes: changes,
    headline: corrected === null
      ? (job === 0 ? "" : (busy ? "Incomplete output" : "No complete correction"))
      : changes + " " + plural(changes, "change", "changes"),
    documentKind: documentKind,
    documentText: documentText,
    hint: hint,
    delivery: delivery ? "Delivery: " + delivery.outcome + " \u00b7 Clipboard: " + delivery.clipboard : "",
    chunkNote: job === 0 ? "" : "Chunking: " + chunkCount + " " + plural(chunkCount, "chunk", "chunks") + chunkReason,
    modelHint: job === 0 && availability !== "Ready"
      ? "Model is not ready. Open Model settings to choose the server and GGUF file."
      : "",
    actions: {
      replace: action(
        !busy && eligible && corrected !== null,
        busy ? busyReason : corrected === null
          ? (job === 0 ? "No correction yet to replace." : "No complete correction is available to replace.")
          : "This correction is not eligible for replacement.",
      ),
      copyCorrected: action(
        !busy && corrected !== null,
        busy ? busyReason : "No complete correction to copy.",
      ),
      copyOriginal: action(
        !busy && original.length > 0,
        busy ? busyReason : "No captured original to copy.",
      ),
      retry: (function () {
        var visible = delivery !== null && delivery.outcome !== "verified" && corrected !== null;
        return action(!busy && visible, busy ? busyReason : "No failed delivery to retry.", visible);
      })(),
      undo: (function () {
        var visible = delivery !== null && undoAvailable;
        return action(!busy && visible, busy ? busyReason : "No live undo token; Copy original is the recovery path.", visible);
      })(),
      rerun: action(!busy && job !== 0 && delivery === null && availability === "Ready", busy ? busyReason : availability !== "Ready"
        ? "Copy the original if needed, then discard this review and load the model before capturing again."
        : "No active review to rerun."),
      discard: action(!busy && job !== 0, busy ? busyReason : "There is no review to discard."),
      cancel: action(busy, "There is no operation to cancel.", busy),
      ask: (function () {
        var available = chat.available === true;
        return action(
          available && corrected !== null,
          available ? "No complete correction to ask about." : textOr(chat.disabledReason, "Chat is unavailable."),
        );
      })(),
    },
  };
}

export function reviewSegments(state) {
  var list = Array.isArray(state && state.segments) ? state.segments : [];
  var out = [];
  for (var index = 0; index < list.length; index += 1) {
    var segment = list[index];
    if (!segment || typeof segment !== "object") continue;
    var text = textOr(segment.text);
    if (!segment.id || segment.restored) {
      out.push({ kind: "text", text: text });
      continue;
    }
    var original = textOr(segment.original);
    // A change the user replaced by hand is still a change, but it is their own
    // correction rather than the model's, so the surface must say which it is.
    var edited = segment.edited === true;
    out.push({
      kind: "change",
      id: segment.id,
      original: original,
      text: text,
      edited: edited,
      ariaLabel: clipLabel(original + " changed to " + text + (edited ? ", manually edited" : ""), 220),
    });
  }
  return out;
}

// Contextual protection is deliberately narrower than the full settings list:
// a whole phrase, deletion of punctuation or blank insertion is not one term.
export function protectableTerm(original) {
  if (typeof original !== "string") return null;
  const term = original.trim();
  if ([...term].length > 60 || !/^[\p{L}\p{N}][\p{L}\p{N}\p{M}'’_-]*$/u.test(term)) return null;
  return term;
}
