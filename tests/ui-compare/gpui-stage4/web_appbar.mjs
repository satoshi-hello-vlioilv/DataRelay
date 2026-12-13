import { createRequire } from 'module';
import fs from 'fs'; import http from 'http'; import path from 'path';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const root = process.cwd();
const TYPES = { '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.ico': 'image/x-icon' };
const server = http.createServer((req, res) => {
  const u = new URL(req.url, 'http://x');
  if (u.pathname === '/') { res.setHeader('content-type', 'text/html; charset=utf-8'); return res.end(fs.readFileSync(path.join(root, 'templates/index.html'))); }
  const f = path.join(root, u.pathname.replace(/^\//, ''));
  if (u.pathname.startsWith('/static/') && fs.existsSync(f)) { res.setHeader('content-type', TYPES[path.extname(f)] || 'application/octet-stream'); return res.end(fs.readFileSync(f)); }
  res.statusCode = 404; res.end();
});
await new Promise(r => server.listen(0, '127.0.0.1', r));
const base = `http://127.0.0.1:${server.address().port}`;
const fxdir = path.join(root, 'tests/ui-compare/gpui-stage3/fixtures');
const fx = n => fs.readFileSync(path.join(fxdir, n), 'utf8');
const A = JSON.parse(process.env.EXTRA || '{}');
const API = {
  '/api/config': () => fx('config.json'),
  '/api/status': () => JSON.stringify({running:false,step:'idle',step_label:'',last_finished_at:'12-13 09:30'}),
  '/api/alerts': () => JSON.stringify({count:2,worst:'error',alerts:[{kind:'error',title:'設備単位実績の抽出に失敗',detail:'x',jobs:['設備単位実績'],at:'2026-12-13T09:12:00'}],retries:[]}),
  '/api/schedule-preview': () => JSON.stringify({items:[],pause:{paused:true,until:'2026-12-13T11:00:00',since:'2026-12-13T09:55:00',jobs:3,rules:5}}),
  '/api/background-tasks': () => JSON.stringify({tasks:[{title:'RNE調査',rne:'受注残.RNE',percent:42,elapsed:75}]}),
  '/api/desktop-status': () => fx('desktop-status.json'),
  '/api/version': () => JSON.stringify({ version: '2.169.0', changelog: [] }),
};
const browser = await chromium.launch();
const ctx = await browser.newContext({ viewport: { width: 1728, height: 1152 }, deviceScaleFactor: 1.25, locale: 'ja-JP' });
const page = await ctx.newPage();
await page.clock.setFixedTime(new Date('2026-12-13T10:00:00+09:00'));
await page.route('**/api/**', route => { const p = new URL(route.request().url()).pathname; route.fulfill({ status: 200, contentType: 'application/json', body: API[p] ? API[p]() : '{}' }); });
await page.goto(base + '/'); await page.waitForTimeout(1500);

console.log(await page.evaluate(()=>{const g=(s)=>getComputedStyle(document.querySelector(s));const r=(s)=>{const b=document.querySelector(s).getBoundingClientRect();return [b.x,b.y,b.width,b.height].map(v=>Math.round(v*10)/10)};const h=g("header.appbar");return JSON.stringify({bg:h.backgroundImage,bgc:h.backgroundColor,shadow:h.boxShadow,bb:h.borderBottom,fam:h.fontFamily,navml:g("nav").marginLeft,navpl:g("nav").paddingLeft,navbl:g("nav").borderLeft,navr:r("nav"),tools:g(".appbar-tools").gap,toolsr:r(".appbar-tools"),pcic:r(".pc-ic"),pcicbg:g(".pc-ic").backgroundColor,pcicc:g(".pc-ic").color,spin:r(".bg-spin"),spinb:g(".bg-spin").border,bgtitle:g("#bg-task-title").fontSize,bgsub:g("#bg-task-sub").color,exitsvg:r("#app-exit svg"),moresvg:r("#app-exit-more svg"),extsvg:r("#pause-extend svg"),brandr:r(".brand"),pcsvg:r(".pc-ic svg")})}));
const sels = process.argv.slice(2);
for (const s of sels) {
  const r = await page.evaluate(sel => { const e = document.querySelector(sel); if (!e) return null; const b = e.getBoundingClientRect(); const c = getComputedStyle(e);
    const pick = ['display','fontSize','fontWeight','color','backgroundColor','borderTopColor','borderTopWidth','borderRadius','paddingTop','paddingLeft','paddingRight','gap','height','lineHeight','letterSpacing','minWidth','maxWidth','borderBottomWidth','borderBottomColor','boxShadow','opacity'];
    const o = {}; for (const k of pick) o[k] = c[k]; return { rect: [b.x,b.y,b.width,b.height].map(v=>Math.round(v*10)/10), text: (e.textContent||'').trim().slice(0,40), hidden: e.hidden, ...o }; }, s);
  console.log(s, JSON.stringify(r));
}
await page.screenshot({ path: process.env.SHOT || 'tests/ui-compare/gpui-stage4/shots/web-appbar-pc.png', clip: {x:0,y:0,width:1728,height:200} });
await browser.close(); server.close();
