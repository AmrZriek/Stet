import test from "node:test";
import assert from "node:assert/strict";
import { reviewModel, reviewSegments } from "../views/review.mjs";
import { historyModel } from "../views/history.mjs";
import {
  availabilityModel, hardwareRows, modelPaths, samplingRows, shortcutRows, strengthRows,
  templateRows, protectedTerms, additionalInstructions, importModel, updateModel,
  diagnosticsModel, generalModel, chatSettingsModel, aboutModel, readonlyRows,
  isSettable, currentStrengthId, currentTemplateId, backendDeviceModel,
} from "../views/settings.mjs";
import { chatModel } from "../views/chat.mjs";
import { welcomeModel } from "../views/welcome.mjs";
import { inspect } from "./fixtures.mjs";

const nulled = () => {
  const state = inspect();
  for (const key of Object.keys(state)) state[key] = null;
  return state;
};

const calls = {
  reviewModel: (state) => reviewModel(state),
  reviewSegments: (state) => reviewSegments(state),
  historyModel: (state) => historyModel(state, {}),
  availabilityModel: (state) => availabilityModel(state),
  hardwareRows: (state) => hardwareRows(state),
  backendDeviceModel: (state) => backendDeviceModel(state),
  modelPaths: (state) => modelPaths(state),
  samplingRows: (state) => samplingRows(state, "chat"),
  shortcutRows: (state) => shortcutRows(state),
  strengthRows: (state) => strengthRows(state),
  templateRows: (state) => templateRows(state),
  protectedTerms: (state) => protectedTerms(state),
  additionalInstructions: (state) => additionalInstructions(state),
  importModel: (state) => importModel(state),
  updateModel: (state) => updateModel(state),
  diagnosticsModel: (state) => diagnosticsModel(state),
  generalModel: (state) => generalModel(state),
  chatSettingsModel: (state) => chatSettingsModel(state),
  aboutModel: (state) => aboutModel(state),
  readonlyRows: (state) => readonlyRows(state),
  isSettable: (state) => isSettable(state, "general.show_welcome"),
  currentStrengthId: (state) => currentStrengthId(state),
  currentTemplateId: (state) => currentTemplateId(state),
  chatModel: (state) => chatModel(state, ""),
  welcomeModel: (state) => welcomeModel(state),
};

const missingSections = () => {
  const state = inspect();
  delete state.settings;
  delete state.surfaces;
  delete state.shortcuts;
  delete state.settingsPaths;
  delete state.settingsReadonlyPaths;
  return state;
};

for (const [name, call] of Object.entries(calls)) {
  test(name + " survives a null, empty or partly missing state", () => {
    for (const state of [null, undefined, {}, nulled(), { busy: true }, missingSections()]) {
      assert.doesNotThrow(() => call(state), name + " threw for " + String(JSON.stringify(state)?.slice(0, 40)));
    }
  });
}

test("nulled state never invents a delivery or an undo", () => {
  const model = reviewModel(nulled());
  assert.equal(model.actions.undo.visible, false);
  assert.equal(model.actions.replace.available, false);
  assert.equal(model.delivery, "");
});

test("nulled history does not claim recording is enabled", () => {
  const model = historyModel(nulled(), {});
  assert.equal(model.enabled, false);
  assert.equal(model.entries.length, 0);
});
