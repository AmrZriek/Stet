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
