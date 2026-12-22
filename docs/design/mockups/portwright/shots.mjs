// Pictures of the mockup pages through one headless Chromium: node shots.mjs [page ...] [--out DIR] [--scale 1,1.5] [--clip x,y,w,h] [--run JS]
// Without --out they go to png/ as PAGE-dark.png and PAGE-light.png, at scale 1.
import { spawn } from 'node:child_process';
import { mkdtempSync, readdirSync, rmSync, writeFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
const here = dirname(fileURLToPath(import.meta.url)), args = process.argv.slice(2);
const opt = (k, d) => { const i = args.indexOf(k); return i < 0 ? d : args.splice(i, 2)[1]; };
const out = opt('--out', join(here, 'png')), scales = opt('--scale', '1').split(',').map(Number);
const cut = opt('--clip', null)?.split(',').map(Number); // x,y,w,h in page points: a part of the page, to look close
const run = opt('--run', null); // JavaScript for the page before its picture, such as a click
const pages = args.length ? args : readdirSync(here).filter(f => f.endsWith('.html')).map(f => f.slice(0, -5));
mkdirSync(out, { recursive: true });
const profile = mkdtempSync(join(here, '.shots-')), port = 9300 + process.pid % 600;
const chrome = spawn('chromium', ['--headless', `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, '--hide-scrollbars', 'about:blank'], { stdio: 'ignore' });
let ver; for (let k = 0; k < 100 && !ver; k++) { await new Promise(r => setTimeout(r, 200)); ver = await fetch(`http://127.0.0.1:${port}/json/version`).then(r => r.json(), () => null); }
const ws = new WebSocket(ver.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let id = 0; const wait = new Map();
ws.onmessage = m => { const d = JSON.parse(m.data); if (d.id) { wait.get(d.id)(d); wait.delete(d.id); } else if (d.method === 'Runtime.exceptionThrown') console.error('page error:', d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text); };
const send = (method, params = {}, sessionId) => new Promise((ok, no) => { wait.set(++id, d => d.error ? no(new Error(method + ': ' + d.error.message)) : ok(d.result)); ws.send(JSON.stringify({ id, method, params, sessionId })); });
async function shot(page, theme, scale) {
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' }), { sessionId: s } = await send('Target.attachToTarget', { targetId, flatten: true });
  await send('Runtime.enable', {}, s); await send('Emulation.setDeviceMetricsOverride', { width: 1400, height: 900, deviceScaleFactor: scale, mobile: false }, s);
  await send('Page.navigate', { url: `file://${here}/${page}.html?still${theme === 'light' ? '&light' : ''}` }, s); await new Promise(r => setTimeout(r, 700));
  if (run) { const r = await send('Runtime.evaluate', { expression: run, returnByValue: true }, s); console.log(page, theme, JSON.stringify(r.result.value ?? r.exceptionDetails?.exception?.description)); }
  const { result } = await send('Runtime.evaluate', { expression: 'document.fonts.ready.then(()=>[document.documentElement.scrollWidth,document.documentElement.scrollHeight])', awaitPromise: true, returnByValue: true }, s);
  const [x, y, width, height] = cut ?? [0, 0, ...result.value], { data } = await send('Page.captureScreenshot', { captureBeyondViewport: true, clip: { x, y, width, height, scale: 1 } }, s);
  const name = `${page}-${theme}${scale === 1 ? '' : '@' + scale}.png`; writeFileSync(join(out, name), Buffer.from(data, 'base64')); console.log(name, width, height);
  await send('Target.closeTarget', { targetId });
}
try { await Promise.all(pages.flatMap(p => ['dark', 'light'].flatMap(t => scales.map(z => shot(p, t, z))))); } finally { ws.close(); chrome.kill(); await new Promise(r => chrome.once('exit', r)); rmSync(profile, { recursive: true, force: true, maxRetries: 9, retryDelay: 100, maxRetries: 5, retryDelay: 200 }); }
