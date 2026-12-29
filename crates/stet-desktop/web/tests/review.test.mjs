import test from "node:test";
import assert from "node:assert/strict";
import { reviewModel, reviewSegments, protectableTerm, mergeReviewSnapshot } from "../views/review.mjs";

test("late polls cannot rewind a pushed preview or restore the previous rerun output", () => {
  const current = {job: 7, revision: 9, busy: true, corrected: null, stream: "newest text", streamSequence: 12};
  const stalePoll = {...current, stream: "new", streamSequence: 7};
  assert.equal(mergeReviewSnapshot(current, stalePoll).stream, "newest text");
  assert.equal(mergeReviewSnapshot(current, {...stalePoll, revision: 8, corrected: "old correction"}), null);
  assert.equal(mergeReviewSnapshot(current, {...stalePoll, streamSequence: 13, stream: ""}).stream, "");
  const completed = {...current, revision: 10, corrected: "final text", busy: false};
  assert.equal(mergeReviewSnapshot(current, completed), completed);
});
import { inspect } from "./fixtures.mjs";

test("line recovery is limited to the current multiline layout refusal", () => {
  const failed = inspect({ job: 12, original: "teh first\r\n\r\nteh last", corrected: null,
    availability: "Ready", busy: false, rejected: {job: 12, code: "admission_layout_mismatch", text: "the first the last"} });
  assert.equal(reviewModel(failed).actions.correctEachLine.available, true);
  for (const changed of [
    {busy: true}, {availability: "Error"}, {original: "one line"},
    {rejected: {...failed.rejected,job: 11}},
    {rejected: {...failed.rejected,code: "admission_protection_mismatch"}},
  ]) assert.equal(reviewModel({...failed,...changed}).actions.correctEachLine.available, false);
});

const complete = inspect({
  job: 3, revision: 4, eligible: true, corrected: "Hello there.",
  original: "Hello their.", segments: [
    { text: "Hello " },
    { id: 1, text: "there", original: "their", restored: false },
    { text: "." },
  ], history: { enabled: true, count: 1, cap: 200, entries: [] },
});

test("contextual term protection accepts only one identifiable original term", () => {
  for (const term of ["Stet", "can't", "well-known", "مرحبا", "café", "V2"]) {
    assert.equal(protectableTerm(term), term);
  }
  for (const original of ["", " ", "two words", "foo,", "!", "😀", "a".repeat(61)]) {
    assert.equal(protectableTerm(original), null, original);
  }
});

test("recovery and fresh-selection hints use the saved review binding", () => {
  for (const extra of [{}, {retryArmed: true}, {delivery: {outcome: "verified"}}]) {
    const model = reviewModel({...complete, reviewBinding: "Ctrl+Alt+F9", ...extra});
    assert.match(model.hint, /Ctrl\+Alt\+F9/);
  }
});

test("a complete proof exposes replace and copy corrected", () => {
  const model = reviewModel(complete);
  assert.equal(model.headline, "1 change");
  assert.equal(model.documentKind, "diff");
  assert.equal(model.actions.replace.available, true);
  assert.equal(model.actions.copyCorrected.available, true);
  assert.equal(model.actions.copyOriginal.available, true);
});

test("busy disables every native action with a visible reason", () => {
  const model = reviewModel({ ...complete, busy: true });
  for (const key of ["replace", "copyCorrected", "copyOriginal", "retry", "undo", "rerun", "discard"]) {
    assert.equal(model.actions[key].available, false, key);
    assert.match(model.actions[key].reason, /wait|operation|running/i, key);
  }
  assert.equal(model.actions.cancel.visible, true);
});

test("replace needs eligibility and a complete correction", () => {
  const ineligible = reviewModel({ ...complete, eligible: false });
  assert.equal(ineligible.actions.replace.available, false);
  assert.match(ineligible.actions.replace.reason, /not eligible/i);
  const changed = reviewModel({ ...complete, eligible: false, taskChanged: true });
  assert.equal(changed.actions.replace.available, false);
  assert.equal(changed.actions.edit.available, false);
  assert.match(changed.actions.replace.reason, /rerun/i);
  assert.match(changed.actions.edit.reason, /rerun/i);
  assert.match(changed.hint, /rerun/i);
  const incomplete = reviewModel({ ...complete, corrected: null });
  assert.equal(incomplete.actions.replace.available, false);
  assert.match(incomplete.actions.replace.reason, /complete correction/i);
});

test("retry appears only after a non-verified delivery", () => {
  assert.equal(reviewModel(complete).actions.retry.visible, false);
  const failed = reviewModel({ ...complete, delivery: { outcome: "failed", clipboard: false } });
  assert.equal(failed.actions.retry.visible, true);
  const verified = reviewModel({ ...complete, delivery: { outcome: "verified", clipboard: false } });
  assert.equal(verified.actions.retry.visible, false);
  const applied = reviewModel({ ...complete, delivery: { outcome: "applied", clipboard: "restored" } });
  assert.equal(applied.actions.retry.visible, false);
  assert.equal(applied.actions.edit.available, false);
  assert.equal(applied.actions.undo.visible, false);
});

test("a clipboard-blocked replacement keeps Replace and Copy available", () => {
  const model = reviewModel({ ...complete, delivery: {
    outcome: "refused(unsupported_clipboard_format)", clipboard: "untouched",
  } });
  assert.match(model.delivery, /could not preserve a clipboard format/);
  assert.equal(model.actions.replace.available, true);
  assert.equal(model.actions.copyCorrected.available, true);
  assert.equal(model.actions.retry.visible, false);
  assert.equal(model.actions.undo.visible, false);
});

test("a replacement refused before any input keeps Replace and hides Retry", () => {
  const model = reviewModel({ ...complete, delivery: {
    outcome: "refused(clipboard_recovery_pending)", clipboard: "untouched", events: 0,
  } });
  assert.match(model.delivery, /prior clipboard is still held for recovery/);
  assert.equal(model.actions.replace.available, true);
  assert.equal(model.actions.retry.visible, false, "nothing reached the target, so Replace is the retry");
  const partial = reviewModel({ ...complete, delivery: {
    outcome: "uncertain(no_receipt)", clipboard: "deferred_unobserved", events: 2,
  } });
  assert.equal(partial.actions.retry.visible, true, "a chord that reached the target still offers Retry");
});

test("undo is exposed only while the host reports a live undo token", () => {
  const noToken = reviewModel({ ...complete, delivery: { outcome: "verified", clipboard: false }, undoAvailable: false });
  assert.equal(noToken.actions.undo.visible, false);
  const live = reviewModel({ ...complete, delivery: { outcome: "verified", clipboard: true }, undoAvailable: true });
  assert.equal(live.actions.undo.visible, true);
  assert.equal(live.actions.undo.available, true);
});

test("rerun and discard require an active job", () => {
  const idle = reviewModel(inspect({ job: 0 }));
  assert.equal(idle.actions.rerun.available, false);
  assert.equal(idle.actions.discard.available, false);
  const active = reviewModel(inspect({ job: 2, corrected: "x", availability: "Ready", modelState: "Ready" }));
  assert.equal(active.actions.rerun.available, true);
  assert.equal(active.actions.discard.available, true);
});

test("a cancelled proof with an unloaded model offers an executable recovery sequence", () => {
  const cancelled = reviewModel(inspect({job: 2, original: "saved original", corrected: null,
    cancelled: true, modelState: "Unloaded", availability: "Unloaded"}));
  assert.equal(cancelled.actions.rerun.available, false);
  assert.equal(cancelled.actions.copyOriginal.available, true);
  assert.equal(cancelled.actions.discard.available, true);
  assert.match(cancelled.hint, /load.*rerun.*retained original/i);
});

test("loading a model for a failed review keeps the recovery tied to its original", () => {
  const failed = inspect({ job: 5, original: "Captured text", corrected: null,
    availability: "Error", rejected: { job: 5, code: "server_exited", reason: "Load the model again before retrying.", text: "" } });
  const loading = reviewModel({ ...failed, busy: true, availability: "Loading", operationPhase: "Loading model", operationName: "load" });
  assert.match(loading.hint, /^Loading the model\. Cancel/);
  assert.notEqual(loading.documentKind, "streaming");
  const recovered = reviewModel({ ...failed, availability: "Ready", modelState: "Ready" });
  assert.equal(recovered.actions.rerun.available, true);
  assert.match(recovered.refusal.reason, /ready to rerun your original/);
});

test("streaming, incomplete and empty proofs are rendered honestly", () => {
  const streaming = reviewModel(inspect({ job: 4, busy: true, corrected: null, stream: "partial" }));
  assert.equal(streaming.documentKind, "streaming");
  assert.equal(streaming.documentText, "partial");
  const incomplete = reviewModel(inspect({ job: 4, busy: false, corrected: null }));
  assert.equal(incomplete.documentKind, "incomplete");
  assert.match(incomplete.documentText, /Nothing was applied/);
  const empty = reviewModel(inspect({ job: 0 }));
  assert.equal(empty.documentKind, "empty");
  assert.equal(empty.documentText, "No correction yet.");
  assert.equal(empty.headline, "");
  assert.match(empty.actions.replace.reason, /No correction yet/);
  // One instruction, in the hint; the pane is only a state label. An unloaded model
  // makes setup the next step; only a ready model names the shortcut.
  const ready = reviewModel(inspect({ job: 0, availability: "Ready", modelState: "Ready", availabilityReason: null }));
  assert.match(ready.hint, /press F9/);
  assert.match(empty.hint, /Load model/);
  assert.ok(!/press F9/i.test(empty.hint));
  assert.ok(!/press F9/i.test(empty.documentText));
});

test("ask about text is disabled with the host's chat reason", () => {
  const model = reviewModel({ ...complete, chat: { ...complete.chat, available: false, disabledReason: "No chat model configured" } });
  assert.equal(model.actions.ask.available, false);
  assert.equal(model.actions.ask.reason, "No chat model configured");
});

test("chunk diagnostics are only claimed for a real run", () => {
  assert.equal(reviewModel(inspect({ job: 0 })).chunkNote, "");
  assert.match(reviewModel(inspect({ job: 1, chunks: { count: 2, reason: "windowed" } })).chunkNote, /2 chunks · windowed/);
});

test("segments become text and change nodes with clipped aria labels", () => {
  const segments = reviewSegments(complete);
  assert.deepEqual(segments.map((segment) => segment.kind), ["text", "change", "text"]);
  assert.equal(segments[1].original, "their");
  assert.equal(segments[1].text, "there");
  assert.match(segments[1].ariaLabel, /their changed to there/);
  const long = reviewSegments(inspect({ segments: [{ id: 1, text: "x".repeat(400), original: "y".repeat(400), restored: false }] }));
  assert.ok([...long[0].ariaLabel].length <= 240);
});

test("a manual edit stays a change, says so, and restored still wins", () => {
  const segments = reviewSegments(inspect({ segments: [
    { id: 1, text: "there", original: "their", restored: false, edited: true },
    { id: 2, text: "done", original: "don", restored: false, edited: false },
    { id: 3, text: "kept", original: "kep", restored: true, edited: true },
  ] }));
  assert.equal(segments[0].kind, "change");
  assert.equal(segments[0].edited, true);
  assert.match(segments[0].ariaLabel, /their changed to there, manually edited/);
  assert.equal(segments[1].edited, false);
  assert.match(segments[1].ariaLabel, /don changed to done$/);
  // Restored text is plain regardless of the edit that preceded it.
  assert.equal(segments[2].kind, "text");
  assert.equal(segments[2].text, "kept");
});

test("restored segments render as plain text (undo state wins)", () => {
  const segments = reviewSegments(inspect({ segments: [{ id: 1, text: "fixed", original: "fied", restored: true }] }));
  assert.equal(segments[0].kind, "text");
  assert.equal(segments[0].text, "fixed");
});

test("hint text reflects the host state", () => {
  assert.match(reviewModel(inspect({ modelState: "Loading", busy: true, job: 1 })).hint, /Loading the model/);
  assert.match(reviewModel({ ...complete, delivery: { outcome: "verified", clipboard: true } }).hint, /Replacement verified/);
  assert.match(reviewModel({ ...complete, delivery: { outcome: "applied", clipboard: "restored" } }).hint, /Replacement applied/);
  assert.match(reviewModel({ ...complete, delivery: { outcome: "applied", clipboard: "restored" } }).delivery, /^Replacement applied\. The previous clipboard was restored\.$/);
  assert.match(reviewModel(inspect({ retryArmed: true })).hint, /Reselect the original text/);
});

test("a verified Undo is labelled Undo in both review messages", () => {
  const model = reviewModel({ ...complete, operationName: "undo", eligible: false,
    delivery: { outcome: "verified", clipboard: "restored" } });
  assert.match(model.hint, /^Undo verified\./);
  assert.match(model.delivery, /^Undo verified\./);
});

test("captureNote identifies the capture method and any previous failed attempt", () => {
  assert.equal(reviewModel(inspect({ job: 0, captureInfo: { method: "uia" } })).captureNote, "");
  const uia = reviewModel(inspect({
    job: 1,
    captureInfo: { method: "uia", controlType: 50030, className: "RichEditD2DPT" },
  }));
  assert.equal(uia.captureNote, "Captured via UIA (50030 \u00b7 RichEditD2DPT)");
  const recovered = reviewModel(inspect({
    job: 2,
    captureInfo: { method: "clipboard_capture", controlType: 50025, className: "Chrome_RenderWidgetHostHWND" },
    previousFailure: {
      operation: "capture",
      reason: "Stet was the active window when you pressed the shortcut. Focus your editor first.",
    },
  }));
  assert.equal(
    recovered.captureNote,
    "Captured via Clipboard fallback (50025 \u00b7 Chrome_RenderWidgetHostHWND) \u00b7 Previous attempt failed: Stet was the active window when you pressed the shortcut",
  );
  // A web or Electron app reports its DOM class list as the class name. A utility list is
  // framework noise, not a control the owner can read, so it never reaches the note.
  const web = reviewModel(inspect({
    job: 3,
    captureInfo: { method: "uia", controlType: 50030,
      className: "max-h-[300px] rounded-md cursor-text overflow-y-auto leading-6 p-2 outline-none transition-all duration-100 text-sm pointer-coarse:text-base" },
  }));
  assert.equal(web.captureNote, "Captured via UIA (50030)");
  // A single long token is not a control class name either.
  const longName = "SomeVeryLongCustomControlClassNameThatNoStandardControlUses";
  assert.equal(
    reviewModel(inspect({ job: 3, captureInfo: { method: "uia", className: longName } })).captureNote,
    "Captured via UIA",
  );
});


test("an unverifiable selection can be corrected and copied but cannot be replaced", () => {
  const state = reviewModel(inspect({
    job: 3, corrected: "Fixed.", eligible: true, captureInfo: { replaceable: false },
  }));
  assert.equal(state.actions.replace.available, false);
  assert.match(state.actions.replace.reason, /Copy the correction/);
  assert.equal(state.actions.copyCorrected.available, true);
});

test("proofConsumed controls Retry visibility even when events count is zero", () => {
  const unconsumed = reviewModel({
    ...complete,
    delivery: { outcome: "refused(target_mismatch)", clipboard: "untouched", events: 0, proofConsumed: false },
  });
  assert.equal(unconsumed.actions.retry.visible, false);

  const staleJob = reviewModel({
    ...complete,
    eligible: false,
    delivery: { outcome: "refused(stale_job)", clipboard: "untouched", events: 0, proofConsumed: true },
  });
  assert.equal(staleJob.actions.retry.visible, true);
  assert.match(staleJob.delivery, /saved editor target changed/);
});

test("load_on_capture loading phase renders preparing state instead of incomplete failure copy", () => {
  const loadingOnCapture = reviewModel(inspect({
    job: 8,
    busy: true,
    corrected: null,
    original: "Captured text",
    availability: "Loading",
    operationName: "load_on_capture",
    operationPhase: "Loading model",
    operationStartedAt: 1000,
  }), 4000);
  assert.equal(loadingOnCapture.documentKind, "loading");
  assert.match(loadingOnCapture.documentText, /Loading the local model/);
  assert.doesNotMatch(loadingOnCapture.documentText, /Nothing was applied/);
  assert.match(loadingOnCapture.headline, /Preparing model/);
});

test("correct_each_line failure belongs to the Review refusal banner", () => {
  const refused = reviewModel(inspect({
    job: 9,
    busy: false,
    corrected: null,
    original: "line 1\nline 2",
    lastFailure: { operation: "correct_each_line", reason: "Line correction exceeded context." },
  }));
  assert.equal(refused.refusal?.kind, "refused");
  assert.equal(refused.refusal?.reason, "Line correction exceeded context.");
});
