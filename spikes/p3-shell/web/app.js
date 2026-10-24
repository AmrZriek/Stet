"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
let data, activeId, returnFocus;
let changing = false;
const tell = text => { $("status").textContent = text; };
function render(value) {
  data = value;
  const fragment = document.createDocumentFragment();
  for (const segment of data.segments) {
    if (!segment.id || segment.restored) { fragment.append(document.createTextNode(segment.text)); continue; }
    const span = document.createElement("span");
    span.className = "change"; span.dataset.id = segment.id; span.tabIndex = 0;
    span.setAttribute("aria-label", `${segment.original} changed to ${segment.text}`);
    const removed = document.createElement("del"); removed.textContent = segment.original;
    const added = document.createElement("ins"); added.textContent = segment.text;
    span.append(removed, added); fragment.append(span);
  }
  const top = $("review").scrollTop;
  $("review").replaceChildren(fragment); $("review").scrollTop = top;
  $("size").textContent = `${data.scalars.toLocaleString()} characters`;
  $("changes").textContent = `${data.segments.filter(s => s.id && !s.restored).length} changes`;
  $("hotkey").textContent = data.hotkey;
}
async function run(operation) {
  if (changing) return;
  changing = true;
  try { await operation(); } catch (error) { tell(`Fixture error: ${error}`); }
  finally { changing = false; }
}
function closeMenu(focus = true) {
  $("actions").hidden = true;
  if (focus && returnFocus?.isConnected) returnFocus.focus();
}
function openMenu(target, x, y) {
  activeId = Number(target.dataset.id); returnFocus = target;
  const menu = $("actions"); menu.hidden = false;
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - menu.offsetWidth - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - menu.offsetHeight - 4))}px`;
  $("keep").focus();
}
$("review").addEventListener("contextmenu", event => {
  const target = event.target.closest(".change");
  event.preventDefault();
  if (target) openMenu(target, event.clientX, event.clientY);
});
$("review").addEventListener("keydown", event => {
  if ((event.shiftKey && event.key === "F10") || event.key === "ContextMenu" || event.key === "Enter") {
    const target = event.target.closest(".change");
    if (target) { event.preventDefault(); const rect = target.getBoundingClientRect(); openMenu(target, rect.left, rect.bottom); }
  }
});
document.addEventListener("pointerdown", event => { if (!$("actions").contains(event.target)) closeMenu(false); });
$("actions").addEventListener("keydown", event => {
  const buttons = [...$("actions").querySelectorAll("button")];
  if (event.key === "Escape") { event.preventDefault(); closeMenu(); }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault(); const delta = event.key === "ArrowDown" ? 1 : -1;
    buttons[(buttons.indexOf(document.activeElement) + delta + buttons.length) % buttons.length].focus();
  }
  if (event.key === "Tab") closeMenu(false);
});
$("keep").onclick = () => run(async () => {
  closeMenu(false); render(await invoke("change", {id:activeId, replacement:null}));
  $("review").focus(); tell("Original wording restored.");
});
$("edit").onclick = () => {
  closeMenu(false); $("replacement").value = data.segments.find(s => s.id === activeId).text;
  $("editor").returnValue = ""; $("editor").showModal(); $("replacement").focus(); $("replacement").select();
};
$("editor").addEventListener("close", () => {
  if ($("editor").returnValue === "save") run(async () => {
    render(await invoke("change", {id:activeId, replacement:$("replacement").value}));
    $("review").querySelector(`[data-id="${activeId}"]`)?.focus(); tell("Replacement saved.");
  });
  else if (returnFocus?.isConnected) returnFocus.focus();
});
$("replacement").addEventListener("keydown", event => {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) { event.preventDefault(); $("editor").close("save"); }
});
async function clipboardCopy(text) {
  const count = await invoke("clipboard_copy", {text});
  tell(count ? `Copied ${count.toLocaleString()} characters to the clipboard.` : "No corrected text selected. Clipboard unchanged.");
}
$("copy-all").onclick = () => run(() => clipboardCopy(data.corrected));
$("copy-change").onclick = () => run(async () => { closeMenu(); await clipboardCopy(data.segments.find(s => s.id === activeId).text); });
// Inline review copy excludes deleted text. Editable fields use native copy/paste.
document.addEventListener("copy", event => {
  const field = document.activeElement;
  if (field instanceof HTMLTextAreaElement) return;
  const selection = getSelection();
  if (!selection.rangeCount || !$("review").contains(selection.anchorNode) || !$("review").contains(selection.focusNode)) return;
  event.preventDefault();
  const range = selection.getRangeAt(0);
  const walker = document.createTreeWalker($("review"), NodeFilter.SHOW_TEXT);
  let text = "";
  while (walker.nextNode()) {
    const node = walker.currentNode;
    // A cloned partial text node loses its <del> ancestor. Read the live tree.
    if (node.parentElement.closest("del") || !range.intersectsNode(node)) continue;
    const start = range.startContainer === node ? range.startOffset : 0;
    const end = range.endContainer === node ? range.endOffset : node.length;
    text += node.textContent.slice(start, end);
  }
  run(() => clipboardCopy(text));
});
for (const [id, large] of [["small", false], ["large", true]]) $(id).onclick = () => run(async () => {
  closeMenu(false); render(await invoke("fixture", {large})); $("review").scrollTop = 0;
  tell("Fixture loaded. Text can be selected; changes can be restored or edited.");
});
let polling = false;
setInterval(async () => {
  if (polling) return;
  polling = true;
  try {
    const state = await invoke("poll");
    $("activation").textContent = `${state.activations} activations`;
    if (state.elapsedMs !== null) tell(`Hotkey delivered in ${state.elapsedMs.toFixed(1)} ms (pump to poll; fixture only).`);
  } catch (error) { tell(`Hotkey polling failed: ${error}`); }
  finally { polling = false; }
}, 30);
run(async () => { render(await invoke("fixture", {large:false})); tell("Fixture ready. No model or document access."); });
