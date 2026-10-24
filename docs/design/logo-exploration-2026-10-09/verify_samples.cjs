const { chromium } = require('C:/Users/Amrzr/.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules/playwright');
const path = require('path');
const fs = require('fs');
(async () => {
  const browser = await chromium.launch({headless:true,executablePath:'C:/Program Files/Google/Chrome/Application/chrome.exe'});
  const page = await browser.newPage({viewport:{width:1440,height:1000},deviceScaleFactor:1});
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.goto('http://127.0.0.1:8766/docs/design/logo-exploration-2026-10-09/index.html');
  await page.locator('.gallery').screenshot({path:path.join(__dirname,'logo-concepts.png')});
  await page.locator('.context').screenshot({path:path.join(__dirname,'workbench-proposal.png')});
  for(let i=0;i<6;i++){
    await page.locator('.concept').nth(i).click();
    if(await page.locator('.concept[aria-pressed="true"]').count()!==1)throw Error('Selection state');
    if(!(await page.locator('#context-label').innerText()).includes(await page.locator('.concept .name').nth(i).innerText()))throw Error('Preview mismatch');
  }
  await page.locator('.concept').nth(1).click();
  await page.locator('#theme').click();
  await page.locator('.context').screenshot({path:path.join(__dirname,'workbench-proposal-light.png')});
  await page.locator('#theme').click();
  const layouts=[];
  for(const width of [1440,760,390]){
    await page.setViewportSize({width,height:900});
    layouts.push({width,overflow:await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth)});
  }
  await page.screenshot({path:path.join(__dirname,'concepts-mobile.png'),fullPage:true});
  fs.writeFileSync(path.join(__dirname,'verification.json'),JSON.stringify({errors,layouts,selectedConceptsTested:6,themeSwitchTested:true,scope:'Concept page only; no native app/backend acceptance'},null,2));
  // The native shell requires __TAURI__; only its static CSS geometry is tested here.
  page.removeAllListeners('pageerror');
  await page.goto('http://127.0.0.1:8766/crates/stet-desktop/web/index.html');
  const appLayouts=[];
  for(const [width,height] of [[620,540],[960,740],[620,540]]){
    await page.setViewportSize({width,height});
    const geometry=await page.evaluate(()=>{const r=document.querySelector('.review');const s=getComputedStyle(r);const m=document.querySelector('main');return {contentHeight:r.clientHeight-parseFloat(s.paddingTop)-parseFloat(s.paddingBottom),lineHeight:parseFloat(s.lineHeight),pageOverflow:document.documentElement.scrollWidth>innerWidth,mainScrolls:m.scrollHeight>m.clientHeight}});
    if(geometry.contentHeight<3*geometry.lineHeight||geometry.pageOverflow)throw Error('App layout regression');
    appLayouts.push({width,height,...geometry});
  }
  await page.screenshot({path:path.join(__dirname,'current-ui-compact-after.png')});
  fs.writeFileSync(path.join(__dirname,'app-layout-verification.json'),JSON.stringify({appLayouts,scope:'Static HTML/CSS geometry only; native runtime untested'},null,2));
  await browser.close();
  if(errors.length||layouts.some(x=>x.overflow))throw Error('Verification failed');
  console.log('Six selections and light/dark switch passed; no overflow at 1440, 760, 390 px.');
})();
