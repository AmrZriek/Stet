// Real native bridge + embedded HTML, isolated by the PowerShell parent. No OS input.
import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';
const [port, modulePath] = process.argv.slice(2);
const { chromium } = await import(pathToFileURL(modulePath).href);
const endpoint = `http://127.0.0.1:${Number(port)}`;
const deadline = Date.now() + 30000;
while (true) {
  try { const response = await fetch(endpoint + '/json'); await response.json(); break; }
  catch (error) { if (Date.now() >= deadline) throw error; await new Promise(r => setTimeout(r, 100)); }
}
const browser = await chromium.connectOverCDP(endpoint);
try {
  const page = browser.contexts().flatMap(c => c.pages()).find(p => !p.url().includes('osd'));
  assert.ok(page, 'the native main WebView2 must exist');
  await page.waitForFunction(() => document.body.dataset.boot === 'ready');
  async function inspectUntil(predicate, timeout) {
    const end = Date.now() + timeout;
    while (true) {
      const state = await page.evaluate(() => __TAURI__.core.invoke('inspect'));
      if (predicate(state)) return state;
      if (Date.now() >= end) throw new Error(`Native state timed out: ${state.modelState}: ${state.modelStatus}`);
      await new Promise(r => setTimeout(r, 50));
    }
  }
  await page.evaluate(() => __TAURI__.core.invoke('action', { name: 'load', job: 0, args: {} }));
  await inspectUntil(state => state.modelState === 'Loading', 10000);
  // Click through the shipped handler. CDP targets only this private WebView2.
  await page.locator('#app-close').click();
  const state = await inspectUntil(state => !state.busy && ['Ready', 'Error'].includes(state.modelState), 150000);
  assert.equal(state.modelState, 'Ready', state.modelStatus);
  assert.equal(state.windowDismissed, true, 'load completion must retain the close intent');
  // Round-trip the main event loop after settlement before the parent reads visibility.
  await page.evaluate(() => __TAURI__.core.invoke('inspect'));
} finally { await browser.close(); }
