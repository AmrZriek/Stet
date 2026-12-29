// Match shortcuts.rs: canonical modifiers followed by F1–F24, A–Z or 0–9.
// `primaryModifier` is the platform label for the Meta/Command/Windows key:
// "Cmd" on macOS and "Win" on Windows. Both spellings parse on the host.
export function recordedShortcut(event, primaryModifier) {
  if (event.repeat || event.isComposing) return null;
  if (["Control", "Alt", "Shift", "Meta", "AltGraph"].includes(event.key)) return null;
  if (event.getModifierState?.("AltGraph")) return { error: "AltGr is not a supported shortcut modifier." };
  let key = null;
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(event.key)) key = event.key;
  else if (/^Key[A-Z]$/.test(event.code || "")) key = event.code.slice(3);
  else if (/^Digit[0-9]$/.test(event.code || "")) key = event.code.slice(5);
  else if ((!event.code || event.code === "Unidentified") && /^[a-z0-9]$/i.test(event.key || "")) key = event.key.toUpperCase();
  const primary = primaryModifier || "Win";
  const otherPrimary = primary === "Cmd" ? "Win on Windows" : "Cmd on macOS";
  if (!key) return { error: "Use F1–F24, a letter or a number, with optional Ctrl, Alt, Shift, " + primary + " (" + otherPrimary + ")." };
  const parts = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  if (event.metaKey) parts.push(primary);
  parts.push(key);
  return { binding: parts.join("+") };
}
