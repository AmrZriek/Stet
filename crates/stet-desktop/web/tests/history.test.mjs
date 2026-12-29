import test from "node:test";
import assert from "node:assert/strict";
import { historyModel, filterHistory } from "../views/history.mjs";
import { inspect } from "./fixtures.mjs";

const entries = [
  { id: "a", ts: 1791900000000, taskId: "full", strengthId: "full", delivery: "verified", preview: "The algorithm performance is great.", undone: false, undoAuthority: false },
  { id: "b", ts: 1791800000000, taskId: "spelling", strengthId: "spelling", delivery: "failed", preview: "Draft was already clear.", undone: true, undoAuthority: false },
];
const enabled = inspect({ history: { enabled: true, count: 2, cap: 200, entries, detail: null } });

test("History Copy needs the open record and stays disabled while an operation runs", () => {
  const state = inspect({ job: 0, history: { detail: { id: "saved", original: "teh", corrected: "the" } } });
  const idle = historyModel(state, { selectedId: "saved" }).detail;
  assert.equal(idle.canCopyOriginal, true);
  assert.equal(idle.canCopyCorrected, true);
  const busy = historyModel({ ...state, busy: true }, { selectedId: "saved" }).detail;
  assert.equal(busy.canCopyOriginal, false);
  assert.equal(busy.canCopyCorrected, false);
  assert.match(busy.copyReason, /operation is running/i);
  assert.equal(historyModel(state, { selectedId: "other" }).detail, null);
});

test("a fresh profile explains why nothing is recorded", () => {
  const model = historyModel(inspect());
  assert.equal(model.enabled, false);
  assert.equal(model.entries.length, 0);
  assert.match(model.emptyTitle, /off/i);
  assert.match(model.emptyReason, /nothing is stored/i);
  assert.match(model.consentText, /original and corrected text/i);
  assert.equal(model.canClear, false);
  // Recording off still reports the retained count and cap, never a blank/off summary.
  assert.match(model.summary, /0 of 200 stored/);
  assert.doesNotMatch(model.detailEmpty, /recording is off/i);
});

test("recording off keeps retained count/cap and states the off rule once", () => {
  const retained = historyModel(inspect({ history: { enabled: false, count: 2, cap: 200, entries, detail: null } }));
  assert.equal(retained.enabled, false);
  assert.match(retained.summary, /2 of 200 stored/);
  assert.equal(retained.entries.length, 2, "recording off must not hide retained entries");
  assert.match(retained.detailEmpty, /choose a stored correction/i);
  assert.equal(retained.canClear, true);

  const noRows = historyModel(inspect({ history: { enabled: false, count: 2, cap: 200, entries: [], detail: null } }));
  assert.match(noRows.summary, /2 of 200 stored/);
  assert.match(noRows.emptyTitle, /off/i);
  assert.match(noRows.emptyReason, /2 of 200/);
  assert.match(noRows.emptyReason, /retained/i);
  assert.doesNotMatch(noRows.detailEmpty, /recording is off/i);
});

test("enabling states the disable-retains rule and count/cap", () => {
  const model = historyModel(enabled);
  assert.equal(model.enabled, true);
  assert.match(model.summary, /2 of 200/);
  assert.match(model.disableNote, /stops new recordings/i);
  assert.match(model.disableNote, /kept/i);
  assert.equal(model.canClear, true);
});

test("enabled but empty is distinct from disabled", () => {
  const model = historyModel(inspect({ history: { enabled: true, count: 0, cap: 200, entries: [], detail: null } }));
  assert.match(model.emptyReason, /No corrections recorded yet/i);
});

test("entries carry task, strength, delivery and read timestamps as milliseconds", () => {
  const model = historyModel(enabled);
  const row = model.entries.find((entry) => entry.id === "a");
  assert.equal(row.delivery, "verified");
  assert.match(row.meta, /Full Correction/);
  assert.match(row.meta, /Verified/);
  assert.equal(row.undoAuthority, false);
  assert.match(row.timestamp, /2026/); // ms since epoch, not seconds (seconds would land in 1970)
  assert.equal(row.timestamp.length > 8, true);
  const failed = model.entries.find((entry) => entry.id === "b");
  assert.equal(failed.undone, true);
  // The undone marker appears exactly once (meta), not twice appended by the view.
  assert.equal((failed.meta.match(/undone/g) || []).length, 1);
});

test("detail is only the host-served record; null never borrows the preview as full text", () => {
  const closed = historyModel(enabled, { selectedId: "a" });
  assert.equal(closed.detail, null);
  assert.equal(closed.pendingDetail, true);
  assert.match(closed.detailNote, /open|load/i);

  const detailPayload = {
    id: "a", ts: 1791900000000, taskId: "full", strengthId: "full", delivery: "verified",
    imported: false, undone: false, undoAuthority: false,
    original: "The algorithm performence is great.", corrected: "The algorithm performance is great.",
  };
  const opened = historyModel(inspect({ history: { enabled: true, count: 2, cap: 200, entries, detail: detailPayload } }), { selectedId: "a" });
  assert.equal(opened.detail.id, "a");
  assert.equal(opened.detail.original, detailPayload.original);
  assert.equal(opened.detail.corrected, detailPayload.corrected);
  assert.equal(opened.detail.undoAuthority, false);
  assert.equal(opened.detail.readOnly, true);
  assert.equal(opened.pendingDetail, false);
});

test("a detail for another record is not shown as the selected one", () => {
  const detailPayload = { id: "b", ts: 1, taskId: "full", strengthId: "full", delivery: "verified", imported: true, undone: false, undoAuthority: false, original: "o", corrected: "c" };
  const model = historyModel(inspect({ history: { enabled: true, count: 2, cap: 200, entries, detail: detailPayload } }), { selectedId: "a" });
  assert.equal(model.detail, null);
  assert.equal(model.pendingDetail, true);
});

test("imported records carry no undo authority and say so", () => {
  const detailPayload = { id: "a", ts: 1, taskId: "full", strengthId: "full", delivery: "verified", imported: true, undone: false, undoAuthority: false, original: "o", corrected: "c" };
  const model = historyModel(inspect({ history: { enabled: true, count: 1, cap: 200, entries: [entries[0]], detail: detailPayload } }), { selectedId: "a" });
  assert.equal(model.detail.imported, true);
  assert.match(model.detail.undoText, /no undo|read-only/i);
});

test("search filters client-side and reports no matches", () => {
  assert.equal(filterHistory(entries, "ALGORITHM").length, 1);
  assert.deepEqual(filterHistory(entries, "zzz"), []);
  const noMatch = historyModel(enabled, { query: "zzz" });
  assert.match(noMatch.emptyReason, /match/i);
});

test("filtering preserves Unicode, RTL and astral text byte-for-byte", () => {
  const rtl = [{ id: "r", ts: 1, taskId: "full", strengthId: "full", delivery: "verified", preview: "😀 مرحبا e\u0301", undone: false, undoAuthority: false }];
  const state = inspect({ history: { enabled: true, count: 1, cap: 200, entries: rtl, detail: null } });
  assert.equal(filterHistory(rtl, "مرحبا")[0].id, "r");
  assert.equal(filterHistory(rtl, "😀")[0].id, "r");
  assert.equal(filterHistory(rtl, "e\u0301")[0].id, "r");
  assert.equal(historyModel(state).entries[0].preview, "😀 مرحبا e\u0301");
});

test("a null strength renders as a dash, never as the task id", () => {
  const noStrength = [{ id: "n", ts: 1791900000000, taskId: "full", strengthId: null, delivery: "verified", preview: "text", undone: false, undoAuthority: false }];
  const model = historyModel(inspect({ history: { enabled: true, count: 1, cap: 200, entries: noStrength, detail: null } }));
  assert.equal(model.entries[0].strengthName, "-");
  assert.ok(model.entries[0].meta.includes("Full Correction"));
  assert.equal((model.entries[0].meta.match(/-/g) || []).length, 0);
  assert.ok(!model.entries[0].meta.includes("\u00b7  \u00b7"));
  assert.equal(model.entries[0].meta.split(" \u00b7 ").length, 2); // task + delivery only
  assert.ok(model.entries[0].meta.includes("Verified"));
  const detailPayload = { id: "n", ts: 1, taskId: "full", strengthId: null, delivery: "verified", imported: false, undone: false, undoAuthority: false, original: "o", corrected: "c" };
  const opened = historyModel(inspect({ history: { enabled: true, count: 1, cap: 200, entries: noStrength, detail: detailPayload } }), { selectedId: "n" });
  assert.equal(opened.detail.strengthName, "-");
});

test("null entries and counts are tolerated without inventing history", () => {
  const model = historyModel(inspect({ history: { enabled: true, count: null, cap: null, entries: null, detail: null } }));
  assert.equal(model.entries.length, 0);
  assert.equal(model.count, 0);
  assert.equal(model.cap, 0);
});
