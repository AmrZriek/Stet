// Review render model: everything the review surface shows and which native actions
// are live. Pure; the caller only applies DOM. Terminology: "correction" is the text,
// "review" is this surface; "proof" is an internal word and never reaches a string.
import { clipLabel, plural, operationLine, isLoadPhase, deliveryProse } from "./format.mjs";

// Poll snapshots and pushed token frames travel independently. A late snapshot
// must not repaint an older proof or roll a preview back between tokens.
export function mergeReviewSnapshot(current, incoming) {
  if (!current || !incoming) return incoming;
  if (Number(incoming.revision) < Number(current.revision)) return null;
  if (incoming.job === current.job && incoming.revision === current.revision &&
      incoming.busy === true && incoming.corrected === null &&
      Number(incoming.streamSequence || 0) < Number(current.streamSequence || 0)) {
    return Object.assign({}, incoming, {stream: current.stream,
      streamSequence: current.streamSequence, streamSegments: current.streamSegments});
  }
  return incoming;
}
// Operation codes that produce (or re-produce) the correction currently in review.
var CORRECTION_OPERATIONS = [
  "capture", "retry_capture", "rerun", "correct_each_line", "edit", "keep_all", "replace",
];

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

function object(value) {
  return value && typeof value === "object" ? value : null;
}

// Measured phase line: phase plus the time since the host started the operation.
// A load also states its own fixed budget (120 s); nothing is estimated as a share.
export function phaseLine(state, now) {
  var data = state && typeof state === "object" ? state : {};
  return operationLine(textOr(data.operationPhase, ""), data.operationStartedAt, now);
}

function rejectedOf(state, job) {
  var rejected = object(state && state.rejected);
  if (!rejected) return null;
  if (Number(rejected.job) !== job) return null;
  if (typeof rejected.text !== "string") return null;
  return rejected;
}

// A failure only belongs on this review when it happened to this correction. A
// failed load or download must not repaint a retained correction as refused.
function failureForReview(lastFailure) {
  var failure = object(lastFailure);
  if (!failure || typeof failure.reason !== "string" || failure.reason === "") return null;
  if (CORRECTION_OPERATIONS.indexOf(textOr(failure.operation, "")) === -1) return null;
  return failure.reason;
}

// Web and Electron hosts report whatever their accessibility node carries. A utility
// class list (Tailwind and friends) is framework noise, not a control name the owner
// can read, so only a short, ordinary class name survives.
function controlClass(value) {
  var name = typeof value === "string" ? value.trim() : "";
  if (name === "" || name.length > 32 || !/^[A-Za-z][A-Za-z0-9_.-]*$/.test(name)) return "";
  return name;
}

function captureNoteOf(state, job) {
  if (job === 0) return "";
  var info = object(state && state.captureInfo);
  if (!info || typeof info.method !== "string" || info.method === "") return "";
  var method = info.method === "clipboard_capture" ? "Clipboard fallback" : "UIA";
  var controlType = info.controlType !== undefined && info.controlType !== null && info.controlType !== ""
    ? String(info.controlType)
    : "";
  var control = [controlType, controlClass(info.className)].filter(Boolean).join(" \u00b7 ");
  var line = "Captured via " + method + (control ? " (" + control + ")" : "");
  var previous = object(state && state.previousFailure);
  if (previous && typeof previous.reason === "string" && previous.reason !== "") {
    var summary = previous.reason.split(". ")[0].replace(/\.$/, "");
    line += " \u00b7 Previous attempt failed: " + summary;
  }
  return line;
}

export function reviewModel(state, now) {
  var data = state && typeof state === "object" ? state : {};
  var binding = typeof data.reviewBinding === "string" ? data.reviewBinding : (Array.isArray(data.shortcuts) ? data.shortcuts : []).find(function (row) { return row.id === "review"; })?.binding || "your Review shortcut";
  var busy = data.busy === true;
  var job = Number.isFinite(Number(data.job)) ? Number(data.job) : 0;
  var corrected = typeof data.corrected === "string" ? data.corrected : null;
  var original = textOr(data.original);
  var delivery = object(data.delivery);
  var clipboardBlockedReplace = delivery?.outcome === "refused(unsupported_clipboard_format)" && !delivery.undoCopyOriginal;
  // A refusal that inserted no input event never edited the target: Replace is still
  // the right action, and Retry would only ask for a reselection it does not need.
  var deliveredNothing = delivery?.events !== undefined && Number(delivery.events) === 0;
  var proofConsumed = typeof delivery?.proofConsumed === "boolean" ? delivery.proofConsumed : !deliveredNothing;
  var eligible = data.eligible === true;
  var replaceable = data.captureInfo?.replaceable !== false;
  var selectionVerified = data.captureInfo?.selectionVerified !== false
    && data.captureInfo?.verificationMode !== "window_only";
  var copyOnlyReason = "Stet cannot verify the live selection. Copy the correction and paste it in your editor.";
  var deliverySettled = delivery?.outcome === "verified" || delivery?.outcome === "applied";
  var editable = !busy && corrected !== null && data.workerAlive !== false && !deliverySettled && data.taskChanged !== true;
  var undoAvailable = data.undoAvailable === true;
  var chat = object(data.chat) || {};
  var changes = countChanges(data);
  var modelState = textOr(data.modelState, "Unloaded");
  var availability = textOr(data.availability, modelState);
  var availabilityReason = textOr(data.availabilityReason, "");
  var cancelled = data.cancelled === true;
  var workerStopped = data.workerStopped === true;
  var operation = textOr(data.operationName, "");
  var phase = textOr(data.operationPhase, "");
  var rejected = rejectedOf(data, job);
  var rejectedText = rejected ? rejected.text : "";
  var failure = failureForReview(data.lastFailure);
  var livePhase = busy ? (phase || "Working") : "";

  var busyReason = livePhase
    ? "Wait for " + livePhase + " to finish, or cancel it."
    : "Wait for the current operation to finish, or cancel it.";

  var documentKind = "empty";
  var documentText = "No correction yet.";
  var documentLabel = "Selected text";
  var documentPreview = "";
  if (corrected !== null) {
    documentKind = "diff";
    documentText = "";
    documentLabel = "Correction";
  } else if (job === 0) {
    documentKind = "empty";
    documentText = "No correction yet.";
    documentLabel = "Selected text";
  } else if (busy && !isLoadPhase(phase)) {
    documentKind = "streaming";
    documentText = textOr(data.stream, "Waiting for the model\u2026");
    documentLabel = "Model output \u2014 provisional, not accepted";
  } else if (cancelled) {
    documentKind = "cancelled";
    documentText = "";
    documentLabel = "Model output \u2014 stopped, not applied";
    documentPreview = rejectedText;
  } else if (rejected !== null) {
    documentKind = "rejected";
    documentText = "";
    documentLabel = "Model output \u2014 refused";
    documentPreview = rejectedText;
  } else if (busy && isLoadPhase(phase)) {
    documentKind = "loading";
    documentText = textOr(data.stream, "") || "Loading the local model\u2026";
    documentLabel = "Model output \u2014 preparing";
  } else {
    documentKind = "incomplete";
    documentText = "Nothing was applied. Your original is unchanged.";
    documentLabel = "Model output \u2014 not accepted";
  }

  // A refused capture never produced a correction, so the review has no job to attach the
  // reason to. The banner still states it there: the press selects Review, and the reason it
  // could not capture belongs on the surface that press opened, not only in the status line.
  var refusal = null;
  if (!busy && corrected === null && (job !== 0 || failure !== null)) {
    if (cancelled) {
      refusal = {
        kind: "cancelled",
        reason: "You cancelled this correction. Nothing was applied and your original is unchanged.",
      };
    } else {
      refusal = {
        kind: "refused",
        reason: !failure && availability === "Ready" && rejected
          && ["server_exited", "http", "protocol", "backend_status"].includes(rejected.code)
          ? "The previous request stopped. The model is ready to rerun your original."
          : failure || (rejected && typeof rejected.reason === "string" && rejected.reason !== "" ? rejected.reason : "")
            || "The model's output was not accepted. Nothing was applied and your original is unchanged.",
      };
    }
  }

  var taskChangedReason = "Writing settings or protected terms changed. Click Rerun to update this correction.";
  var hint;
  if (workerStopped) hint = "Stet's operation worker stopped. Copy the original if you need it; the next action will start a fresh worker.";
  else if (data.retryArmed === true) hint = "Reselect the original text in your editor, then press " + binding + " to retry.";
  else if (delivery && delivery.outcome === "verified") hint = (data.operationName === "undo" ? "Undo" : "Replacement") + " verified. Select new text in your editor and press " + binding + ".";
  else if (delivery && delivery.outcome === "applied") hint = (data.operationName === "undo" ? "Undo" : "Replacement") + " applied. Select new text in your editor and press " + binding + ".";
  else if (busy && (availability === "Loading" || modelState === "Loading" || isLoadPhase(phase))) {
    hint = data.operationName === "load_on_capture"
      ? "Loading the model, then correcting your selection. Keep the text selected; cancel is available."
      : "Loading the model. Cancel is available.";
  } else if (busy) hint = (phase ? phase + "\u2026 " : "Working\u2026 ") + "The text shown now is provisional and cannot be copied or replaced.";
  else if (job !== 0 && corrected !== null && data.taskChanged === true) hint = taskChangedReason;
  else if (job !== 0 && corrected !== null && !replaceable) hint = copyOnlyReason;
  else if (job !== 0 && corrected !== null && !selectionVerified) {
    hint = "Review the correction, then Replace selection. Stet cannot verify the paste in this editor, so check the result after replacing; Copy corrected remains available.";
  } else if (job !== 0 && corrected !== null) hint = "Review the correction, then Replace selection. Select new text and press " + binding + " to start a fresh review.";
  else if (job !== 0 && availability !== "Ready") {
    hint = "Load the model in Settings, then rerun your retained original.";
  } else if (job !== 0) hint = "Nothing was applied. Rerun from original, or discard to capture new text.";
  else hint = availability === "Ready" ? "Select text in an editor, then press " + binding + "." : "Choose a local server and a GGUF model, then press Load model.";

  var chunkCount = Number(data.chunks && data.chunks.count) || 1;
  var chunkReason = data.chunks && data.chunks.reason ? " \u00b7 " + data.chunks.reason : "";

  var statusLine;
  if (busy) statusLine = phaseLine(data, now);
  else if (workerStopped) statusLine = "Operation worker stopped";
  else if (job !== 0) statusLine = corrected !== null ? "Reviewing correction" : (cancelled ? "Cancelled" : "Correction refused");
  else statusLine = delivery ? "Delivered" : "No correction yet";

  var modelHint = "";
  if (job === 0 && availability !== "Ready") {
    modelHint = availability === "Missing"
      ? "Choose a local server and a GGUF model, then press Load model."
      : "The model is not ready" + (availabilityReason ? ": " + availabilityReason : "") + ". Open Model settings.";
  }

  return {
    operation: operation,
    phase: phase,
    changes: changes,
    // The banner above the document states the outcome once; the heading keeps only the
    // document's name, so a refusal is not repeated across the same screen.
    headline: corrected === null
      ? (busy ? (isLoadPhase(phase) ? "Preparing model\u2026" : "Provisional \u2014 not accepted yet") : "")
      : (changes === 0 ? "No changes found" : changes + " " + plural(changes, "change", "changes")),
    documentKind: documentKind,
    documentLabel: documentLabel,
    documentText: documentText,
    documentPreview: documentPreview,
    statusLine: statusLine,
    refusal: refusal,
    hint: hint,
    delivery: delivery ? deliveryProse(delivery.outcome, delivery.clipboard, data.operationName) : "",
    captureNote: captureNoteOf(data, job),
    chunkNote: job === 0 ? "" : "Chunking: " + chunkCount + " " + plural(chunkCount, "chunk", "chunks") + chunkReason,
    modelHint: modelHint,
    actions: {
      edit: action(editable, busy ? busyReason : data.taskChanged === true ? taskChangedReason : "No editable correction is available."),
      replace: action(
        !busy && eligible && corrected !== null && replaceable,
        busy ? busyReason : corrected === null
          ? (job === 0 ? "No correction yet to replace." : "No complete correction is available to replace.")
          : data.taskChanged === true
            ? taskChangedReason
            : !replaceable
              ? copyOnlyReason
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
        var visible = delivery !== null && !deliverySettled && corrected !== null && !clipboardBlockedReplace && proofConsumed;
        return action(!busy && visible, busy ? busyReason : "No failed delivery to retry.", visible);
      })(),
      undo: (function () {
        var visible = delivery !== null && undoAvailable;
        return action(!busy && visible, busy ? busyReason : "No live undo token; Copy original is the recovery path.", visible);
      })(),
      rerun: action(!busy && job !== 0 && delivery === null && availability === "Ready", busy ? busyReason : availability !== "Ready"
        ? corrected === null ? "Load the model in Settings, then rerun your retained original."
          : "Copy the original if needed, then discard this review before loading a model."
        : "No active review to rerun."),
      correctEachLine: (function () {
        var visible = rejected !== null && rejected.code === "admission_layout_mismatch" && /[\r\n]/.test(original);
        return action(visible && !busy && availability === "Ready", busy ? busyReason : "Line recovery requires a ready model and a multiline layout refusal.", visible);
      })(),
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
  if ([...term].length > 60 || !/^[\p{L}\p{N}][\p{L}\p{N}\p{M}'\u2019_-]*$/u.test(term)) return null;
  return term;
}
