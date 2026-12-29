import test from "node:test";
import assert from "node:assert/strict";
import { clipLabel, characterCount, formatCount, plural, relativeTime } from "../views/format.mjs";

test("clipLabel never splits a surrogate pair or combining sequence", () => {
  const emoji = "😀".repeat(120); // each is one code point, two UTF-16 units
  const clipped = clipLabel(emoji, 10);
  assert.equal([...clipped].length, 11); // 10 code points + ellipsis
  assert.ok(clipped.endsWith("…"));
  assert.ok([...clipped].every((char) => char === "😀" || char === "…"));
  // A short string is returned untouched, including RTL and combining marks.
  assert.equal(clipLabel("مرحبا"), "مرحبا");
  assert.equal(clipLabel("e\u0301e\u0301"), "e\u0301e\u0301");
});

test("clipLabel preserves the original when within budget", () => {
  assert.equal(clipLabel("abc", 3), "abc");
  assert.equal(clipLabel("", 4), "");
});

test("characterCount counts scalar values, not UTF-16 units", () => {
  assert.equal(characterCount("a😀b"), 3);
  assert.equal(characterCount(""), 0);
});

test("formatCount groups thousands without locale surprises", () => {
  assert.equal(formatCount(0), "0");
  assert.equal(formatCount(999), "999");
  assert.equal(formatCount(1234), "1,234");
  assert.equal(formatCount(1234567), "1,234,567");
});

test("plural picks the right form", () => {
  assert.equal(plural(1, "change", "changes"), "change");
  assert.equal(plural(2, "change", "changes"), "changes");
  assert.equal(plural(0, "entry", "entries"), "entries");
});

test("relativeTime is deterministic against an injected now", () => {
  const now = Date.UTC(2026, 8, 13, 12, 0, 0);
  assert.equal(relativeTime(now - 5_000, now), "just now");
  assert.equal(relativeTime(now - 5 * 60_000, now), "5 min ago");
  assert.equal(relativeTime(now - 3 * 3_600_000, now), "3 h ago");
  assert.match(relativeTime(now - 30 * 86_400_000, now), /2026/);
});
