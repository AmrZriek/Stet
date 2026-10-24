import test from "node:test";
import assert from "node:assert/strict";
import { welcomeModel } from "../views/welcome.mjs";
import { inspect } from "./fixtures.mjs";

test("the welcome sample keeps both readings in an inline diff", () => {
  const sample = welcomeModel(inspect()).sample;
  assert.ok(sample.label.length > 0, "the sample must say it is illustrative");
  assert.ok(Array.isArray(sample.segments) && sample.segments.length > 2);
  const original = sample.segments.map((segment) => (typeof segment === "string" ? segment : segment.del)).join("");
  const corrected = sample.segments.map((segment) => (typeof segment === "string" ? segment : segment.ins)).join("");
  assert.equal(original, "We was late becuase the meeting ran long.");
  assert.equal(corrected, "We were late because the meeting ran long.");
  assert.equal(sample.segments.filter((segment) => typeof segment !== "string").length, 2);
});
