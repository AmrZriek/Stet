import test from "node:test";
import assert from "node:assert/strict";
import { recordedShortcut } from "../views/shortcut-recorder.mjs";

test("records the native parser's vocabulary and canonical modifier order", () => {
  assert.deepEqual(recordedShortcut({ key: "!", code: "Digit1", shiftKey: true, altKey: true, ctrlKey: true, metaKey: true }), { binding: "Ctrl+Alt+Shift+Win+1" });
  assert.deepEqual(recordedShortcut({ key: "!", code: "Digit1", shiftKey: true, altKey: true, ctrlKey: true, metaKey: true }, "Cmd"), { binding: "Ctrl+Alt+Shift+Cmd+1" });
  assert.deepEqual(recordedShortcut({ key: "я", code: "KeyZ" }), { binding: "Z" });
  for (let number = 1; number <= 24; number++) assert.equal(recordedShortcut({ key: `F${number}` }).binding, `F${number}`);
});

test("modifier-only, repeat and composition leave the current draft intact", () => {
  for (const event of [{ key: "Control" }, { key: "Meta" }, { key: "Shift" }, { key: "AltGraph" }, { key: "F9", repeat: true }, { key: "a", code: "KeyA", isComposing: true }]) {
    assert.equal(recordedShortcut(event), null);
  }
});

test("Latin assistive key events without a physical code still record their exact chord", () => {
  assert.deepEqual(recordedShortcut({ key: "k", ctrlKey: true, altKey: true }), { binding: "Ctrl+Alt+K" });
  assert.deepEqual(recordedShortcut({ key: "k", code: "Unidentified", ctrlKey: true, altKey: true }), { binding: "Ctrl+Alt+K" });
  assert.deepEqual(recordedShortcut({ key: "7", code: "" }), { binding: "7" });
  assert.deepEqual(recordedShortcut({ key: "z", code: "KeyY" }), { binding: "Y" }, "physical code keeps priority");
  assert.ok(recordedShortcut({ key: "я", code: "" }).error, "unknown layout keys are not guessed");
});

test("unsupported keys and AltGr are refused instead of guessed", () => {
  for (const event of [{ key: "Delete" }, { key: "1", code: "Numpad1" }, { key: "F25" }, { key: "+", code: "Equal" }, { key: "a", code: "KeyA", getModifierState: () => true }]) {
    assert.ok(recordedShortcut(event).error);
  }
});
