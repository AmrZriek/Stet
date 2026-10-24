// History render model. History is read-only: the full stored text exists in the
// webview only while history.detail is served by history_open.
import { formatCount, formatTimestamp, plural, deliveryLabel } from "./format.mjs";

function historyOf(state) {
  var history = state && state.history;
  return history && typeof history === "object" ? history : {};
}

// The store records a task for every entry, not always a strength; a null
// strength renders as "-" and is never replaced by the task id.
function strengthLabel(resolved, strengthId) {
  if (strengthId === null || strengthId === undefined || String(strengthId).trim() === "") return "-";
  return resolved.strengths.get(String(strengthId)) || String(strengthId);
}

function names(state) {
  var strengths = new Map();
  var strengthList = Array.isArray(state && state.surfaces && state.surfaces.strengths) ? state.surfaces.strengths : [];
  for (var index = 0; index < strengthList.length; index += 1) {
    var item = strengthList[index];
    if (item && item.id) strengths.set(String(item.id), String(item.name || item.id));
  }
  var tasks = new Map();
  var taskList = Array.isArray(state && state.surfaces && state.surfaces.tasks) ? state.surfaces.tasks : [];
  for (var index2 = 0; index2 < taskList.length; index2 += 1) {
    var task = taskList[index2];
    if (task && task.id) tasks.set(String(task.id), String(task.name || task.id));
  }
  return { strengths: strengths, tasks: tasks };
}

export function filterHistory(entries, query) {
  var list = Array.isArray(entries) ? entries.filter(function (entry) { return entry && typeof entry === "object"; }) : [];
  var needle = String(query == null ? "" : query).trim().toLowerCase();
  if (!needle) return list;
  return list.filter(function (entry) {
    var haystack = [entry.preview, entry.taskId, entry.strengthId, entry.delivery]
      .filter(function (value) { return typeof value === "string"; })
      .join("\n")
      .toLowerCase();
    return haystack.indexOf(needle) !== -1;
  });
}

export function historyModel(state, selection) {
  var chosen = selection && typeof selection === "object" ? selection : {};
  var history = historyOf(state);
  var enabled = history.enabled === true;
  var rawEntries = Array.isArray(history.entries)
    ? history.entries.filter(function (entry) { return entry && typeof entry === "object"; })
    : [];
  var count = Number.isFinite(Number(history.count)) ? Number(history.count) : rawEntries.length;
  var cap = Number.isFinite(Number(history.cap)) ? Number(history.cap) : 0;
  var query = typeof chosen.query === "string" ? chosen.query : "";
  var resolved = names(state);

  var rows = filterHistory(rawEntries, query).map(function (entry) {
    var taskName = resolved.tasks.get(String(entry.taskId)) || String(entry.taskId || "Unknown task");
    var strengthName = strengthLabel(resolved, entry.strengthId);
    var delivery = String(entry.delivery || "unknown");
    var metaParts = [taskName];
    if (strengthName !== "-") metaParts.push(strengthName);
    // The stored token ("refused(target_mismatch)") is an internal verdict; the row
    // says what happened in words and keeps the token only as data.
    metaParts.push(deliveryLabel(entry.delivery));
    if (entry.undone === true) metaParts.push("undone");
    var meta = metaParts.join(" \u00b7 ");
    return {
      id: String(entry.id == null ? "" : entry.id),
      timestamp: formatTimestamp(entry.ts),
      delivery: delivery,
      deliveryText: deliveryLabel(entry.delivery),
      taskName: taskName,
      strengthName: strengthName,
      preview: String(entry.preview == null ? "" : entry.preview),
      undone: entry.undone === true,
      undoAuthority: entry.undoAuthority === true,
      meta: meta,
      selected: false,
    };
  });

  var selectedId = chosen.selectedId != null && String(chosen.selectedId) !== "" ? String(chosen.selectedId) : null;
  rows.forEach(function (row) { row.selected = row.id === selectedId; });

  var rawDetail = history.detail && typeof history.detail === "object" ? history.detail : null;
  var matches = rawDetail !== null && selectedId !== null && String(rawDetail.id) === selectedId;
  var detail = null;
  if (matches) {
    detail = {
      id: String(rawDetail.id),
      timestamp: formatTimestamp(rawDetail.ts),
      taskName: resolved.tasks.get(String(rawDetail.taskId)) || String(rawDetail.taskId || "Unknown task"),
      strengthName: strengthLabel(resolved, rawDetail.strengthId),
      delivery: String(rawDetail.delivery || "unknown"),
      deliveryText: deliveryLabel(rawDetail.delivery),
      imported: rawDetail.imported === true,
      undone: rawDetail.undone === true,
      undoAuthority: rawDetail.undoAuthority === true,
      original: typeof rawDetail.original === "string" ? rawDetail.original : "",
      corrected: typeof rawDetail.corrected === "string" ? rawDetail.corrected : "",
      canCopyOriginal: state?.busy !== true && typeof rawDetail.original === "string" && rawDetail.original !== "",
      canCopyCorrected: state?.busy !== true && typeof rawDetail.corrected === "string" && rawDetail.corrected !== "",
      copyReason: state?.busy === true ? "An operation is running. Wait before copying text." : "",
      readOnly: true,
      undoText: rawDetail.undoAuthority === true
        ? "This record reports a live undo token."
        : "Read-only record; there is no undo from History.",
      note: "Stored text served by the host only while this detail is open.",
    };
  }

  var totalRaw = rawEntries.length;
  var hasStoredRecords = count > 0 || totalRaw > 0;
  var emptyReason = "";
  if (rows.length === 0) {
    if (query.trim() !== "") {
      emptyReason = "No entries match \u201c" + query.trim() + "\u201d.";
    } else if (!enabled && !hasStoredRecords) {
      emptyReason = "Nothing is stored until you enable it.";
    } else if (!enabled) {
      emptyReason = formatCount(count) + " of " + formatCount(cap)
        + " stored records are retained; nothing new is recorded until you enable it.";
    } else {
      emptyReason = "No corrections recorded yet.";
    }
  }
  // The detail pane never repeats the list's off-state sentence; it only explains
  // what selecting a record does. Recording off says nothing about records retained.
  var detailEmpty = hasStoredRecords
    ? "Choose a stored correction to read the full original and corrected text."
    : "The full original and corrected text appears here when a record is open.";

  return {
    enabled: enabled,
    count: count,
    cap: cap,
    summary: formatCount(count) + " of " + formatCount(cap) + " stored",
    consentText: "History stores the original and corrected text locally on this device for your own records.",
    disableNote: "Turning history off stops new recordings; existing records are kept.",
    entries: rows,
    selectedId: selectedId,
    detail: detail,
    pendingDetail: selectedId !== null && detail === null,
    detailNote: "The full original and corrected text is served only while a detail is open.",
    emptyReason: emptyReason,
    detailEmpty: detailEmpty,
    emptyTitle: enabled ? "Nothing recorded yet" : "History is off",
    canClear: count > 0 || totalRaw > 0,
    clearNote: "Clearing removes the stored records and the in-memory undo; the history file is kept.",
    undoAuthorityNote: "History is read-only. Imported and earlier entries never carry undo authority.",
  };
}

export function historySummaryRows(state) {
  var model = historyModel(state);
  return [model.summary, plural(model.entries.length, "entry shown", "entries shown")];
}
