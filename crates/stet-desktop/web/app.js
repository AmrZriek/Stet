"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
// Assigning even identical text replaces its nodes and clears a user's selection.
function setText(id, text) { if ($(id).textContent !== text) $(id).textContent = text; }
let data = null, renderedRevision = -1, pathsRevision = -1, polling = false;
let activeId, activeJob, activeRevision, returnFocus;
let localStatus = null;
const tell = text => { localStatus = {text, serverStatus:data?.status}; setText("status", text); };
async function act(name, args = {}, job = data?.job ?? 0) {
  if (name === "cancel") args = {...args, operation:data?.operation};
  try { await invoke("action", {name, job, args}); await poll(); }
  catch (error) { tell(String(error)); }
}
function render(value) {
  const previousModelState = data?.modelState;
  data = value;
  $("diagnostics").checked = data.diagnostics === true;
  $("diagnostic-error").hidden = !data.diagnosticError;
  setText("diagnostic-error", data.diagnosticError || "");
  if (data.modelState === "Ready" && previousModelState !== "Ready") $("model-panel").open = false;
  if (data.modelState === "Unloaded" && previousModelState === "Loading") $("model-panel").open = true;
  $("model-summary").textContent = data.modelState === "Ready" ? "Model ready · Setup" : "Model setup";
  if (pathsRevision !== data.pathsRevision) {
    $("server").value = data.server; $("model").value = data.model;
    pathsRevision = data.pathsRevision;
  }
  $("model-state").textContent = `Model: ${data.modelState}`;
  $("native-state").hidden = data.nativeReady;
  $("native-state").textContent = data.nativeReady ? "" : `Capture unavailable: ${data.nativeError ?? "starting"}`;
  setText("hotkey", data.hotkey);
  if (localStatus && localStatus.serverStatus !== data.status) localStatus = null;
  setText("status", localStatus?.text ?? data.status);
  $("size").textContent = data.original ? `${[...data.original].length.toLocaleString()} characters` : "";
  for (const id of ["server", "model", "choose-server", "choose-model", "load"]) $(id).disabled = data.busy || data.job !== 0;
  $("cancel").disabled = !data.busy;
  $("cancel").hidden = !data.busy;
  $("review-tools").hidden = data.job === 0;
  $("original-panel").hidden = data.job === 0;
  $("retry").hidden = data.delivery === null || data.delivery.outcome === "verified" || data.corrected === null;
  // §8: Undo exists only while the verified replacement's single-use token is
  // live (≤5 min, unchanged range). When it is not, Copy original is the path.
  $("undo").hidden = data.delivery === null || !data.undoAvailable;
  $("undo").disabled = data.busy || !data.undoAvailable;
  $("copy-original").hidden = data.delivery === null && data.corrected !== null;
  $("capture-help").textContent = data.retryArmed
    ? "Reselect the original text in your editor, then press F9 to retry."
    : data.delivery?.outcome === "verified" ? "Replacement verified. Select new text in your editor and press F9."
    : data.job && data.corrected !== null ? "Review the correction, then Replace selection. Discard review to capture new text."
    : data.job ? (data.busy ? "Correction in progress. The original is retained below." : "No complete correction. Rerun from original, or discard to capture new text.")
    : data.modelState === "Loading" ? "Loading the model, then correcting your selection. Keep the text selected; Cancel is available."
    : "Select text in your editor, then press F9.";
  $("replace").disabled = data.busy || !data.eligible;
  $("retry").disabled = data.busy || data.delivery === null || data.corrected === null;
  $("copy-all").disabled = data.busy || data.corrected === null;
  for (const id of ["rerun", "copy-original", "discard"]) $(id).disabled = data.busy || data.job === 0;
  $("rerun").disabled ||= data.delivery !== null;
  $("rerun").textContent = data.modelState === "Ready" ? "Rerun from original" : "Reload and rerun";
  $("delivery").hidden = data.delivery === null;
  setText("delivery", data.delivery ? `Delivery: ${data.delivery.outcome} · Clipboard: ${data.delivery.clipboard}` : "");
  setText("original", data.original);
  if (renderedRevision !== data.revision) {
    closeMenu(false);
    const fragment = document.createDocumentFragment();
    for (const segment of data.segments) {
      if (!segment.id || segment.restored) { fragment.append(document.createTextNode(segment.text)); continue; }
      const span = document.createElement("span"); span.className = "change"; span.dataset.id = segment.id; span.tabIndex = 0;
      span.setAttribute("aria-label", `${segment.original} changed to ${segment.text}`);
      const removed = document.createElement("del"); removed.textContent = segment.original;
      const added = document.createElement("ins"); added.textContent = segment.text;
      span.append(removed, added); fragment.append(span);
    }
    $("review").replaceChildren(fragment); renderedRevision = data.revision;
  }
  if (data.corrected === null && data.job) setText("review", data.busy
    ? data.stream || "Waiting for model output…"
    : "No complete correction was accepted. Your original is retained below.");
  else if (!data.job) setText("review", "Choose your model above. Select text in an editor and press F9 to begin.");
  $("changes").textContent = data.corrected === null ? (data.busy && data.job ? "Incomplete output" : "No complete correction") : `${data.segments.filter(segment => segment.id && !segment.restored).length} changes`;
}
async function poll() {
  if (polling) return;
  polling = true;
  try { render(await invoke("inspect")); } catch (error) { tell(`Application unavailable: ${error}`); }
  finally { polling = false; }
}
for (const [id, action] of [["choose-server", "choose_server"], ["choose-model", "choose_model"], ["cancel", "cancel"], ["rerun", "rerun"], ["retry", "retry"], ["undo", "undo"], ["discard", "discard"]]) $(id).onclick = () => act(action, {revision:data.revision});
$("load").onclick = () => act("load", {server:$("server").value, model:$("model").value});
$("replace").onclick = () => act("replace", {revision:data.revision});
async function copy(source, selection = null, job = data.job, revision = data.revision) {
  try {
    const count = await invoke("clipboard_copy", {source, selection, job, revision});
    tell(count ? `Copied ${count.toLocaleString()} characters to the clipboard.` : "No corrected text selected. Clipboard unchanged.");
  } catch (error) { tell(String(error)); }
}
$("copy-all").onclick = () => copy("corrected");
$("copy-original").onclick = () => copy("original");
function closeMenu(focus = true) { $("actions").hidden = true; if (focus && returnFocus?.isConnected) returnFocus.focus(); }
function openMenu(target, x, y, focus = true) {
  if (data.busy || !data.eligible) return;
  activeId = Number(target.dataset.id); activeJob = data.job; activeRevision = data.revision; returnFocus = target;
  const menu = $("actions"); menu.hidden = false;
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - menu.offsetWidth - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - menu.offsetHeight - 4))}px`;
  if (focus) $("keep").focus();
}
$("review").addEventListener("click", event => {
  const target = event.target.closest(".change"); if (!target) return;
  if (event.detail > 1 || !getSelection()?.isCollapsed) { closeMenu(false); return; }
  const rect = target.getBoundingClientRect(); openMenu(target, rect.left, rect.bottom, false);
});
$("review").addEventListener("contextmenu", event => { event.preventDefault(); const target = event.target.closest(".change"); if (target) openMenu(target, event.clientX, event.clientY); });
$("review").addEventListener("keydown", event => {
  if ((event.shiftKey && event.key === "F10") || event.key === "ContextMenu" || event.key === "Enter") {
    const target = event.target.closest(".change"); if (target) { event.preventDefault(); const rect = target.getBoundingClientRect(); openMenu(target, rect.left, rect.bottom); }
  }
});
document.addEventListener("pointerdown", event => { if (!$("actions").contains(event.target)) closeMenu(false); });
$("actions").addEventListener("keydown", event => {
  const buttons = [...$("actions").querySelectorAll("button")];
  if (event.key === "Escape") { event.preventDefault(); closeMenu(); }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") { event.preventDefault(); const step = event.key === "ArrowDown" ? 1 : -1; buttons[(buttons.indexOf(document.activeElement) + step + buttons.length) % buttons.length].focus(); }
  if (event.key === "Tab") closeMenu(false);
});
$("keep").onclick = () => { closeMenu(false); act("edit", {id:activeId, restore:true, revision:activeRevision}, activeJob); };
$("edit").onclick = () => { closeMenu(false); $("replacement").value = data.segments.find(segment => segment.id === activeId).text; $("editor").returnValue = ""; $("editor").showModal(); $("replacement").focus(); $("replacement").select(); };
$("editor").addEventListener("close", () => {
  if ($("editor").returnValue === "save") act("edit", {id:activeId, text:$("replacement").value, revision:activeRevision}, activeJob);
  else if (returnFocus?.isConnected) returnFocus.focus();
});
$("replacement").addEventListener("keydown", event => { if (event.key === "Enter" && !event.shiftKey && !event.isComposing) { event.preventDefault(); $("editor").close("save"); } });
document.addEventListener("keydown", event => {
  if (event.key !== "Enter" || event.defaultPrevented || event.isComposing || event.repeat || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
  if ($("editor").open || !$("actions").hidden || !data || data.busy || !data.eligible || data.corrected === null) return;
  if (event.target !== document.body && event.target !== $("review")) return;
  event.preventDefault();
  act("replace", {revision:data.revision});
});
$("copy-change").onclick = () => { const text = data.segments.find(segment => segment.id === activeId)?.text; closeMenu(); if (text !== undefined) copy("corrected", text, activeJob, activeRevision); };
document.addEventListener("copy", event => {
  if (document.activeElement instanceof HTMLTextAreaElement || document.activeElement instanceof HTMLInputElement) return;
  const selection = getSelection();
  if (!selection.rangeCount || !$("review").contains(selection.anchorNode) || !$("review").contains(selection.focusNode)) return;
  event.preventDefault();
  const range = selection.getRangeAt(0); const walker = document.createTreeWalker($("review"), NodeFilter.SHOW_TEXT); let text = "";
  while (walker.nextNode()) { const node = walker.currentNode; if (node.parentElement.closest("del") || !range.intersectsNode(node)) continue;
    text += node.textContent.slice(range.startContainer === node ? range.startOffset : 0, range.endContainer === node ? range.endOffset : node.length);
  }
  copy("corrected", text);
});
setInterval(poll, 100); poll();

$("diagnostics").onchange = async event => {
  try { await invoke("set_diagnostics", {enabled:event.target.checked}); await poll(); }
  catch (error) { tell(String(error)); }
};
