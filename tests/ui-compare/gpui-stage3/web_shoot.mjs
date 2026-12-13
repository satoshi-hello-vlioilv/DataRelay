// Web 版の画面を、見本の答え（fixtures/*.json）で描いて PNG にする（GPUI 版と並べる比べ用）。
// 使い方: node web_shoot.mjs <出力フォルダー>   （リポジトリの直下から。templates/index.html と static/ をそのまま読む）
// 画面は「論理 1728×1152・倍率 1.25」（利用者の PC）と「論理 1536×864・倍率 1.25」（フル HD）で撮る。/api/… は見本で返し、無い物は {} を返す。
import { createRequire } from 'module';
import fs from 'fs';
import http from 'http';
import path from 'path';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const root = process.cwd();
const here = path.dirname(new URL(import.meta.url).pathname);
const out = process.argv[2] || 'web-out';
fs.mkdirSync(out, { recursive: true });
const fx = n => fs.readFileSync(path.join(here, 'fixtures', n), 'utf8');
const SIZES = { pc: [1728, 1152], fhd: [1536, 864] };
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

const API = {
  '/api/config': () => fx('config.json'),
  '/api/log': () => fx('log.json'),
  '/api/calendar': () => fx('calendar-2026-12.json'),
  '/api/desktop-status': () => fx('desktop-status.json'),
  '/api/version': () => JSON.stringify({ version: '2.165.0', changelog: [] }),
};

// 面ごとに、開く操作と、撮る前の整え方
const SCENES = {
  logs: async page => { await page.click('nav button[data-p="logs"]'); await page.waitForSelector('#log-runs .lg-run'); await page.locator('.lg-run').nth(3).click(); await page.waitForTimeout(500); },
  calendar: async page => { await page.click('nav button[data-p="calendar"]'); await page.waitForSelector('#cal-grid .cal-cell'); },
};

const browser = await chromium.launch();
const only = process.argv.slice(3);
for (const [label, [w, h]] of Object.entries(SIZES)) {
  for (const [name, open] of Object.entries(SCENES)) {
    if (only.length && !only.includes(name)) continue;
    const ctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 1.25, locale: 'ja-JP' });
    const page = await ctx.newPage();
    await page.clock.setFixedTime(new Date('2026-12-13T10:00:00+09:00'));
    await page.route('**/api/**', route => {
      const p = new URL(route.request().url()).pathname;
      const body = API[p] ? API[p]() : '{}';
      route.fulfill({ status: 200, contentType: 'application/json', body });
    });
    await page.goto(base + '/');
    await page.waitForTimeout(600);
    await open(page);
    await page.waitForTimeout(300);
    await page.screenshot({ path: path.join(out, `${name}-${label}.png`) });
    const box = await page.evaluate(n => { const r = document.querySelector('#' + n).getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; }, name);
    console.log(name, label, 'box', JSON.stringify(box));
    await ctx.close();
  }
}
await browser.close();
server.close();
