import test from "node:test";
import assert from "node:assert/strict";
import { downloadModel, downloadSize, modelControlState } from "../views/settings.mjs";

const idle = {job:0,busy:false,availability:"Unloaded",chat:{busy:false},download:{status:"idle"}};
test("model lifecycle controls honor the host busy gate", () => {
  for (const changed of [{busy:true},{chat:{busy:true}},{availability:"Loading"},{availability:"Stopping"}]) {
    const controls=modelControlState({...idle,...changed});
    assert.ok(Object.values(controls).every(control=>control.enabled===false && control.reason));
  }
});
test("downloads require an idle unloaded host and no retained proof", () => {
  assert.equal(downloadModel(idle).canStart,true);
  for (const changed of [{busy:true},{job:4},{chat:{busy:true}},{availability:"Ready"},{availability:"Loading"},{availability:"Stopping"},{downloadBlockedReason:"Settings are read-only"}]) {
    const model=downloadModel({...idle,...changed});
    assert.equal(model.canStart,false);
    assert.ok(model.reason);
  }
});
test("full byte progress still reports checking, not verified or Ready", () => {
  const state={...idle,busy:true,download:{status:"downloading",name:"backend.zip",receivedBytes:100,totalBytes:100}};
  const model=downloadModel(state);
  assert.equal(model.active,true);
  assert.equal(model.canCancel,true);
  assert.match(model.text,/Receiving and checking/);
  assert.doesNotMatch(model.text,/verified|Ready/);
  assert.equal(downloadModel({...state,cancelled:true}).canCancel,false);
  assert.match(downloadModel({...state,cancelled:true}).text,/not selected/);
});
test("verification failure and cancellation remain distinct from completion", () => {
  assert.match(downloadModel({...idle,download:{status:"error",error:"hash mismatch",receivedBytes:100,totalBytes:100}}).text,/stopped.*hash mismatch/);
  assert.match(downloadModel({...idle,download:{status:"cancelled"}}).text,/selection was not changed/);
  assert.match(downloadModel({...idle,download:{status:"complete"}}).text,/Load the model to check compatibility/);
});
test("missing or future-shaped catalog and progress values stay renderable", () => {
  for (const value of [null,undefined,{}, {downloadCatalog:{models:1,backends:[null,{}, {id:"cpu"}]},download:{receivedBytes:-1,totalBytes:"no"}}]) {
    const model=downloadModel(value);
    assert.ok(Array.isArray(model.models));
    assert.ok(Number.isFinite(model.received));
    assert.ok(Number.isFinite(model.total));
  }
  assert.equal(downloadSize(3184496736),"3.18 GB");
  assert.equal(downloadSize(-1),"size unknown");
});
