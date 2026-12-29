import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

test("OSD replaces text safely, acknowledges application and ignores older messages", async () => {
  let listener;
  const events = [];
  const classes = new Set();
  const card = {classList: {
    add(...names) { for (const name of names) classes.add(name); },
    remove(...names) { for (const name of names) classes.delete(name); },
  }};
  const message = {textContent: ""};
  const body = {dataset: {}};
  const context = vm.createContext({
    window: {__TAURI__: {event: {
      async listen(name, callback) { assert.equal(name, "stet://osd"); listener = callback; },
      async emit(name, payload) { events.push({name, payload}); },
    }}},
    document: {body, getElementById(id) { return id === "card" ? card : message; }},
  });
  vm.runInContext(readFileSync(new URL("../osd.js", import.meta.url), "utf8"), context);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(events[0].name, "stet://osd-ready");
  listener({payload: {seq: 1, kind: "loading", message: "Loading…"}});
  assert.equal(classes.has("pulsing"), true);
  listener({payload: {seq: 2, kind: "success", message: "a </script> & <b>message</b>"}});
  assert.equal(message.textContent, "a </script> & <b>message</b>");
  assert.equal(classes.has("pulsing"), false);
  assert.equal(body.dataset.kind, "success");
  assert.deepEqual(events.at(-1), {name: "stet://osd-applied", payload: 2});
  listener({payload: {seq: 1, kind: "warning", message: "stale"}});
  assert.equal(message.textContent, "a </script> & <b>message</b>");
  assert.equal(events.length, 3);
});

test("OSD markup carries the app lockup, divider, flat lamp and status region", () => {
  const html = readFileSync(new URL("../osd.html", import.meta.url), "utf8");
  assert.match(html, /role="status"/);
  assert.match(html, /src="stet-lockup\.svg"/);
  assert.match(html, /id="lockup"/);
  assert.match(html, /id="divider"/);
  assert.match(html, /id="dot"/);
  assert.match(html, /id="message"/);
  assert.doesNotMatch(html, /id="label"|stet-mark\.svg/);
});

test("OSD styling matches the flat app chrome instead of glow or edge-stripe decoration", () => {
  const css = readFileSync(new URL("../osd.css", import.meta.url), "utf8");
  assert.match(css, /background:\s*var\(--panel\)/);
  assert.match(css, /font-weight:\s*400/);
  assert.doesNotMatch(css, /linear-gradient|inset 2px 0 0|--dot-bg|osd-pulse|box-shadow:\s*0 0 0 3px/);
});
