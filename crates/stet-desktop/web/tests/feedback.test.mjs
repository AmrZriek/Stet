// Feedback models: what a running operation says, what a refusal says, and the
// owner-facing vocabulary every string in these surfaces must keep.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as review from "../views/review.mjs";
import * as settings from "../views/settings.mjs";
import * as format from "../views/format.mjs";
import { inspect } from "./fixtures.mjs";

const web = new URL("..", import.meta.url);
const read = (name) => readFileSync(new URL(name, web), "utf8");

// Every owner-facing string this pass added or changed.
const BANNED = [
  [/\bproof\b/i, "proof"],
  [/\bpass\b/i, "pass"],
  [/\bowned\b/i, "owned"],
  [/\bcandidate\b/i, "candidate"],
  [/\bbackend\b/i, "backend"],
  [/\bllama\.cpp\b/i, "llama.cpp"],
  [/\bleaf\b/i, "leaf"],
  [/(?:[A-Z][a-z]+)+[(]/, "a Rust Debug token"],
];

function stringsOf(value, key, out) {
  if (typeof value === "string") {
    out.push([key, value]);
    return out;
  }
  if (Array.isArray(value)) {
    value.forEach(function (item) { stringsOf(item, key, out); });
    return out;
  }
  if (value && typeof value === "object") {
    for (const [childKey, child] of Object.entries(value)) stringsOf(child, childKey, out);
  }
  return out;
}

test("no surface says proof, pass, owned, candidate, backend or a host token", () => {
  const states = [
    inspect(),
    inspect({ availability: "Missing", modelState: "Missing", availabilityReason: "the selected files are absent" }),
    inspect({ availability: "Error", modelState: "Error", availabilityReason: "engine crashed",
      lastFailure: { operation: "load", reason: "The local server stopped answering." } }),
    inspect({ availability: "Ready", modelState: "Ready", availabilityReason: null, job: 3, original: "text",
      delivery: { outcome: "refused(target_mismatch)", clipboard: "untouched" } }),
    inspect({ job: 4, busy: true, corrected: null, stream: "partial", operationName: "capture",
      operationPhase: "Correcting", operationStartedAt: 1000 }),
    inspect({ job: 5, busy: false, corrected: null, cancelled: true, original: "text" }),
    inspect({ job: 6, busy: false, corrected: null, rejected: { job: 6, code: "unsupported", reason: "The selection could not be read again.", text: "draft" } }),
  ];
  const models = [];
  for (const state of states) {
    models.push(review.reviewModel(state, 14000));
    models.push(settings.availabilityModel(state));
    models.push(settings.modelControlState(state));
    models.push(settings.downloadModel(state));
    models.push(settings.aboutModel(state));
    models.push(settings.modelOperationModel(state, 14000));
  }
  const found = [];
  for (const model of models) {
    for (const [key, text] of stringsOf(model, "", [])) {
      for (const [pattern, label] of BANNED) {
        if (pattern.test(text)) found.push(label + " in " + key + ": " + text);
      }
    }
  }
  assert.deepEqual(found, []);
});

test("a load states its phase, the measured time and the fixed budget", () => {
  const loading = inspect({ busy: true, availability: "Loading", modelState: "Loading", availabilityReason: null,
    operationName: "load_on_capture", operationPhase: "Loading model", operationStartedAt: 1000 });
  const line = review.phaseLine(loading, 14000);
  assert.equal(line, "Loading model\u2026 13 s \u00b7 up to 2 min");
  assert.equal(review.reviewModel(loading, 14000).statusLine, line);
  assert.equal(settings.modelOperationModel(loading, 14000).status, line);
  assert.equal(settings.modelOperationModel(loading, 14000).cancellable, true);
  // The native picker owns the interaction until it closes; the worker cannot service a
  // Cancel request while the modal dialog is open, so no Cancel is offered. The host
  // publishes operationName "choose_model" and phase "Choosing a file"; both are covered,
  // and the internal "file_picker" code is never used as a phase.
  const picking = inspect({ busy: true, operationName: "choose_model", operationPhase: "Choosing a file", operationStartedAt: 1000 });
  assert.equal(settings.modelOperationModel(picking, 14000).cancellable, false);
  const pickingByPhase = inspect({ busy: true, operationName: "choose_server", operationPhase: "Choosing a file", operationStartedAt: 1000 });
  assert.equal(settings.modelOperationModel(pickingByPhase, 14000).cancellable, false);
  const downloading = inspect({ busy: true, operationName: "download_start", operationPhase: "Downloading", operationStartedAt: 1000 });
  assert.equal(settings.modelOperationModel(downloading, 14000).cancellable, true);
  // No phase, no line: an idle window never invents progress.
  assert.equal(review.phaseLine(inspect({ busy: false }), 14000), "");
});

test("the same measured line follows whatever phase the host publishes", () => {
  const correcting = inspect({ busy: true, job: 5, corrected: null, operationName: "capture",
    operationPhase: "Correcting", operationStartedAt: 1000 });
  assert.equal(review.phaseLine(correcting, 2500), "Correcting\u2026 2 s");
  assert.equal(review.reviewModel(correcting, 2500).statusLine, "Correcting\u2026 2 s");
  assert.match(review.reviewModel(correcting, 2500).hint, /Correcting/);
  const trimming = inspect({ busy: true, job: 5, corrected: null, operationPhase: "Replacing selection", operationStartedAt: 1999000 });
  assert.equal(review.phaseLine(trimming, 2129000), "Replacing selection\u2026 2 min 10 s");
});

test("Models shows the same failure reason the Review refusal shows", () => {
  const state = inspect({ job: 6, busy: false, corrected: null, original: "text",
    availability: "Error", modelState: "Error", availabilityReason: "engine crashed",
    lastFailure: { operation: "capture", reason: "The local server stopped answering." } });
  assert.equal(review.reviewModel(state).refusal.reason, "The local server stopped answering.");
  assert.equal(settings.modelOperationModel(state).failure, "The local server stopped answering.");
  // A load failure belongs to Models, not to a correction that is still on screen.
  const loadFailure = inspect({ job: 6, busy: false, corrected: "done", original: "text",
    availability: "Ready", modelState: "Ready", availabilityReason: null,
    lastFailure: { operation: "load", reason: "The local server did not start." } });
  assert.equal(review.reviewModel(loadFailure).refusal, null);
  assert.equal(settings.modelOperationModel(loadFailure).failure, null, "a ready model states its result instead");
});

test("one failure is stated once: the badge keeps the state word, one line keeps the sentence", () => {
  const reason = "The selected server does not support this model's architecture (exit code 1).";
  const failure = "Model load failed: " + reason;
  const state = inspect({ availability: "Error", modelState: "Error", availabilityReason: reason,
    modelStatus: failure, lastFailure: { operation: "model_load", reason: failure } });
  const notices = settings.modelNotices(state, 14000);
  assert.equal(notices.failure, failure);
  assert.equal(notices.badgeReason, null, "the badge must not repeat the alert sentence");
  assert.equal(notices.status, "", "the status line must not repeat the alert sentence");

  // A short reason the alert does not contain still reaches the badge, in owner-facing prose.
  const short = inspect({ availability: "Error", modelState: "Error", availabilityReason: "the selected files are absent" });
  const shortNotices = settings.modelNotices(short, 14000);
  assert.equal(shortNotices.badgeReason, "the chosen files are missing");
  assert.equal(shortNotices.failure, "");
  // Guidance that is longer than the failure is not a copy, so it stays.
  const guided = inspect({ availability: "Error", modelState: "Error", availabilityReason: "engine crashed",
    modelStatus: "Model load failed: The local server stopped answering. Press Load model to try again.",
    lastFailure: { operation: "load", reason: "The local server stopped answering." } });
  assert.match(settings.modelNotices(guided, 14000).status, /try again/);
});

test("a cancelled correction is never reported as unaccepted work", () => {
  const model = review.reviewModel(inspect({ job: 4, busy: false, cancelled: true, corrected: null, original: "text" }));
  assert.equal(model.documentKind, "cancelled");
  assert.equal(model.refusal.kind, "cancelled");
  assert.match(model.refusal.reason, /cancelled/i);
  assert.doesNotMatch(model.refusal.reason, /No complete correction/i);
  assert.equal(model.documentText, "", "the banner states the outcome once; the pane is the model output");
  assert.equal(model.statusLine, "Cancelled");
  assert.equal(model.actions.replace.available, false);
  assert.equal(model.actions.copyCorrected.available, false);
  assert.equal(model.actions.copyOriginal.available, true);
});

test("a refusal keeps the model output as evidence and nothing else", () => {
  const model = review.reviewModel(inspect({ job: 6, busy: false, corrected: null, original: "text",
    rejected: { job: 6, code: "target_mismatch", reason: "The selection changed.", text: "teh package" } }));
  assert.equal(model.documentKind, "rejected");
  assert.equal(model.documentPreview, "teh package");
  assert.equal(model.documentText, "", "the banner states the outcome; the pane is the evidence");
  assert.equal(model.actions.replace.available, false);
  assert.equal(model.actions.copyCorrected.available, false);
  assert.equal(model.refusal.reason, "The selection changed.");
  assert.equal(model.statusLine, "Correction refused");
  assert.equal(model.headline, "", "the heading must not repeat the refusal");
});

test("delivery verdicts reach the owner as words", () => {
  assert.match(format.deliveryProse("refused(target_mismatch)", "untouched"), /selection changed/);
  assert.match(format.deliveryProse("refused(clipboard_recovery_pending)", "untouched"), /prior clipboard is still held for recovery/);
  assert.match(format.deliveryProse("refused(stale_job)", "untouched"), /saved editor target changed/);
  assert.match(format.deliveryProse("refused(shortcut_target_changed)", "untouched"), /focus moved before pasting/);
  assert.match(format.deliveryProse("sidecar unresponsive", "untouched"), /refused before any text was inserted/);
  assert.match(format.deliveryProse("refused(unsupported)", "restored"), /previous clipboard was restored/);
  assert.match(format.deliveryProse("verified", "untouched"), /^Replacement verified\./);
  assert.match(format.deliveryProse("applied", "restored"), /^Replacement applied\. The previous clipboard was restored\.$/);
  assert.match(format.deliveryProse("applied", "restored", "undo"), /^Undo applied\. The previous clipboard was restored\.$/);
  assert.match(format.deliveryProse("uncertain(readback_mismatch)", "newer_copy_preserved"), /newer clipboard copy was preserved/);
  assert.doesNotMatch(format.deliveryProse("uncertain(readback_mismatch)", "newer_copy_preserved"), /held for recovery/);
  assert.match(format.deliveryProse("uncertain(readback_mismatch)", "failed(restore_failed)"), /previous clipboard could not be restored/);
  assert.doesNotMatch(format.deliveryProse("uncertain(readback_mismatch)", "failed(restore_failed)"), /held for recovery/);
  assert.match(format.deliveryProse("applied", "not_restorable"), /previous clipboard could not be restored/);
  assert.match(format.deliveryProse("uncertain(no_receipt)", "deferred_unobserved"), /clipboard was held for recovery/);
  assert.doesNotMatch(format.deliveryProse("refused(target_mismatch)", "untouched"), /refused\(/);
  assert.equal(format.deliveryLabel("refused(target_mismatch)"), "Refused");
  assert.equal(format.deliveryLabel("applied"), "Applied");
  assert.equal(format.deliveryLabel("failed"), "Unverified");
  assert.equal(format.deliveryLabel("uncertain"), "Unverified");
  assert.equal(format.availabilityReasonLabel("no server path"), "no local server chosen");
  // An unknown host reason is passed through rather than hidden.
  assert.equal(format.availabilityReasonLabel("the disk is full"), "the disk is full");
});

test("the markup carries the setup sentence, refusal block and retry", () => {
  const html = read("index.html");
  assert.ok(html.includes(settings.SETUP_SENTENCE), "the first run must name the two choices");
  for (const id of ["review-refusal", "review-refusal-title", "review-refusal-reason",
    "review-refusal-lines",
    "boot-error", "boot-error-text", "worker-stopped", "worker-stopped-text",
    "model-operation-failure", "welcome-model-failure"]) {
    assert.ok(html.includes('id="' + id + '"'), "missing element " + id);
  }
  assert.ok(html.includes('data-action="boot-retry"'), "a failed read must offer a retry");
  assert.ok(html.includes("Restart local server"), "the restart control names the local server");
  assert.ok(html.includes('aria-label="Back to review"'), "Chat returns to the review, not to proof");
  assert.ok(!html.includes("Back to proof"), "no surface may call the destination proof");
  assert.ok(!/\bthis pass\b/.test(html), "no surface may say \"this pass\"");
});
