// App recording for run 107: the App in a headless Chromium (Playwright video), talking to the Engine on
// 127.0.0.1:8011 (SSH tunnel to the VM). Requests to ports 8000 and 3000 are blocked, so the App can never
// reach the owner's Engine. One real theme, picked by clicking it in Settings > Theme; nothing injected
// into the App's store. Usage: node record.mjs <out dir> <model text to pick> <theme card name> [shots]
import { chromium } from 'playwright-core';
import { mkdirSync } from 'node:fs';
const [outDir, modelText, themeName, shots] = process.argv.slice(2);
mkdirSync(outDir, { recursive: true });
const exe = process.env.LOCALAPPDATA + '/ms-playwright/chromium-1208/chrome-win64/chrome.exe';
const browser = await chromium.launch({ executablePath: exe, headless: true });
const ctx = await browser.newContext({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 1,
  recordVideo: shots ? undefined : { dir: outDir, size: { width: 1600, height: 1000 } } });
const blocked = [];
await ctx.route(/:(8000|3000)\//, r => { blocked.push(r.request().url()); return r.abort('blockedbyclient'); });
await ctx.addInitScript(() => localStorage.setItem('cluaiz_connection_fallback', JSON.stringify({ protocol: 'http', host: '127.0.0.1', port: 8011 })));
const page = await ctx.newPage();
const hosts = new Set(); page.on('request', r => hosts.add(new URL(r.url()).host));
let n = 0; const shot = async name => { if (shots) await page.screenshot({ path: `${outDir}/${String(++n).padStart(2, '0')}-${name}.png` }); };
const pause = ms => page.waitForTimeout(ms);

await page.goto('http://localhost:1420/', { waitUntil: 'domcontentloaded', timeout: 180000 });
await page.getByRole('button', { name: /^Unload / }).waitFor({ timeout: 120000 });   // Engine online (offline shows no placeholder)
await pause(1500); await shot('start');

// theme: Settings > Theme > the card, by clicking
await page.getByRole('button', { name: 'Settings', exact: true }).first().click(); await pause(800);
await page.getByText('Theme', { exact: true }).first().click(); await pause(800); await shot('theme-tab');
await page.getByText(themeName, { exact: true }).first().click(); await pause(1200); await shot('theme-picked');
await page.getByRole('button', { name: 'New Chat', exact: true }).first().click(); await pause(1500); await shot('after-close');

// model
await page.getByText(/^(Select model|Qwen4 .*)$/).first().click({ timeout: 90000 }); await pause(800); await shot('model-menu');
await page.getByText(new RegExp(modelText, 'i')).first().click(); await pause(1500); await shot('model-picked');

async function ask(text, maxWaitS) {
  const box = page.locator('textarea, [contenteditable="true"]').first();
  await box.click(); await box.pressSequentially(text, { delay: 18 }); await pause(400);
  await page.keyboard.press('Enter');
  // done when the page text has not changed for 5 s (or after maxWaitS)
  let last = '', still = 0;
  for (let i = 0; i < maxWaitS * 2 && still < 10; i++) {
    await pause(500);
    await page.mouse.move(1000, 500); await page.mouse.wheel(0, 4000);
    const now = await page.locator('main').innerText().catch(() => '');
    const waiting = /Waiting for (response|engine)/.test(now);
    still = now === last && !waiting ? still + 1 : 0; last = now;
  }
  await pause(2500);
}
await ask('Write a Python script that downloads a CSV file from a URL, cleans the rows, computes per-column statistics (mean, median, min, max), and prints a formatted report. Include type hints, error handling and a short usage example.', 400);
await shot('code-answer');
await ask('In three short paragraphs, explain how a refrigerator keeps food cold.', 200);
await page.mouse.wheel(0, 20000); await pause(1500); await shot('chat-answer');
console.log(JSON.stringify({ hosts: [...hosts], blocked: blocked.length }));
await ctx.close(); await browser.close();
