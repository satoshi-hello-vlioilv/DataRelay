// 2.204.0: 実行ボタンの後の表示が「前の表示へ戻る」回数を数える評価関数（実機の不具合の再現と、直しの守り）。
// 本物の Rust コアを HTTP で出す橋（窓の代わり。リポジトリには入れていない）の上で、Playwright の Chromium から押す。
// 通信を遅らせる条件（delay）で、古い応答が遅れて届く順序を作る。結果は 試行のうち「戻り」が出た回数。直した後は全条件で 0。
// 評価関数: 押した後の表示が「前の表示へ戻る」回数を数える
// 使い方: node flicker.js <port> <jobs数> <small|big> <試行回数> <delay: none|fixed:350|jitter:700> <repeat 0|1> <run-all|run-selected> [outjson]
// 2.219.0: 「遅い開始」（橋の START_DELAY_MS。ワーカーの起動・設定読みが遅く、受け付けてから実行中になるまでが数秒かかる状況）で、
//   (a) 押す → 「開始中」→ 戻り → 処理中 の各区間（ms）と、(b) 受け付けた（POST /api/run が返った）後にサーバーが「何も無い」状態
//   （running=false かつ受付済み印 run_pending なし）を返した /api/status の数（serverBlank）を出す。env: SCRATCH（作業の置き場）
const { chromium } = require('playwright');
const [port, nJobs, inp, trials, delay, repeat, btn, outFile] = [process.argv[2] || '18765', +(process.argv[3] || 1), process.argv[4] || 'small', +(process.argv[5] || 10), process.argv[6] || 'none', process.argv[7] === '1', process.argv[8] || 'run-all', process.argv[9]];
const S = process.env.SCRATCH || '/tmp/claude-0/s/317216924312/scratchpad';
const base = `http://127.0.0.1:${port}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const delayMs = () => { if (delay === 'none') return 0; const [k, v] = delay.split(':'); return k === 'fixed' ? +v : Math.random() * +v; };

// 表示の段階: 0=前の表示（待機・何も出ていない）、1=実行後の表示（開始中・処理中・順番待ち）、2=完了表示
const rank = {
  st: (v) => (/開始中|処理中/.test(v) ? 1 : 0),
  runall: (v) => (/開始中|^完了 \d/.test(v) ? 1 : 0),
  qsum: (v) => (/開始中|処理中/.test(v) ? 1 : 0),
  cq: (v) => (v === 'visible' ? 1 : 0),
};
const rowRank = (v) => (v.startsWith('is-done') ? 2 : v.startsWith('|') || !v ? 0 : 1);

(async () => {
  const browser = await chromium.launch({ executablePath: '/opt/pw-browsers/chromium-1243/chrome-linux64/chrome', args: ['--no-sandbox'] });
  const ctx = await browser.newContext({ viewport: { width: 1536, height: 864 } });
  const page = await ctx.newPage();
  await page.addInitScript(() => {
    window.__S = [];
    window.__T = () => performance.timeOrigin + performance.now();
    const snap = () => {
      const o = {};
      o.st = document.querySelector('#st')?.textContent || '';
      o.runall = document.querySelector('#run-all')?.textContent || '';
      o.qsum = document.querySelector('#queue-summary')?.textContent || '';
      const cq = document.querySelector('#command-queue');
      o.cq = cq && !cq.hidden ? 'visible' : '';
      document.querySelectorAll('.rowprogress').forEach((el) => {
        const c = ['is-running', 'is-wait', 'is-done', 'is-error'].find((x) => el.classList.contains(x)) || '';
        o['row:' + el.dataset.jobid] = c + '|' + (el.querySelector('.rp-state')?.textContent || '');
      });
      return o;
    };
    window.__snap = snap;
    window.__L = [];
    const of = window.fetch;
    window.fetch = async (u, o) => {
      const url = String(u); const e = { url: url.replace(/\?.*/, ''), t0: window.__T() };
      const r = await of(u, o);
      if (/api\/run$/.test(e.url) && o && o.method === 'POST') window.__postDone = window.__T();
      if (/api\/(status|execution-queue)$/.test(e.url) && !(o && o.method && o.method !== 'GET')) {
        r.clone().json().then((j) => { e.tR = window.__T(); if (e.url.endsWith('status')) { e.run = j.running; e.rid = j.run_id; e.pend = j.run_pending; e.step = j.step; e.nb = (j.batch_job_ids || []).length; e.done = (j.queue_completed_ids || []).length; } else { e.items = (j.items || []).map((x) => x.state); } window.__L.push(e); }).catch(() => {});
      }
      return r;
    };
    window.__rec = false;
    window.addEventListener('DOMContentLoaded', () => {
      new MutationObserver(() => { if (window.__rec) window.__S.push({ t: window.__T(), s: snap() }); }).observe(document.body, { attributes: true, childList: true, subtree: true, characterData: true });
    });
  });
  page.on('pageerror', (e) => console.error('PAGEERR', String(e).slice(0, 200)));
  if (delay !== 'none') {
    await page.route(/\/api\/(status|execution-queue)(\?|$)/, async (route) => {
      if (route.request().method() !== 'GET') return route.continue();
      let resp; try { resp = await route.fetch(); } catch { return route.abort(); }
      await sleep(delayMs());
      try { await route.fulfill({ response: resp }); } catch {}
    });
  }
  await page.goto(base + '/');
  await page.waitForSelector('#jobs-body', { state: 'attached', timeout: 30000 });
  await sleep(1500);
  const inPath = `${S}/in/${inp}.csv`;
  await page.evaluate(async ({ inPath, nJobs, S }) => {
    const json = (b) => ({ method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(b) });
    const cfg = await (await fetch('/api/config')).json();
    const lay = await (await fetch('/api/text-layouts', json({ name: '計測', mode: 'delimited', delimiter: 'comma', header_row: true, encoding: 'cp932', columns: [{ name: '番号', field: 1 }, { name: '品名', field: 2 }] }))).json();
    cfg.jobs = Array.from({ length: nJobs }, (_, i) => ({ id: 'm' + i, name: '計測' + (i + 1), enabled: true, source: 'text', text_path: inPath, layout_id: lay.layout.id, rne: '', rne_path: '', output_folder: S + '/out', output_format: 'csv', output_file: 'm' + i + '.csv', naming_mode: 'fixed', schedules: [] }));
    const r = await fetch('/api/config', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(cfg) });
    return r.status;
  }, { inPath, nJobs, S });

  const srvStatus = async () => { try { const j = await (await fetch(base + '/api/status')).json(); return { run: j.running, rid: j.run_id }; } catch { return null; } };
  const results = [];
  for (let n = 0; n < trials + 1; n++) {
    await page.goto(base + '/');
    await page.waitForSelector('#jobs-body tr', { timeout: 30000 });
    await sleep(2500);
    await page.evaluate(() => { const d = document.querySelector('#login-dialog'); if (d && d.open) d.close(); });
    const sel = async () => { if (btn === 'run-selected') { await page.click('#jobs-body tr:first-child'); await sleep(200); await page.evaluate(() => document.querySelectorAll('#jobs-body tr').forEach((tr) => { if (!tr.classList.contains('selected')) tr.click(); })); await sleep(200); } };
    const waitFinish = async (rid0, maxMs) => {
      const t0 = Date.now(); let started = false;
      while (Date.now() - t0 < maxMs) { const s = await srvStatus(); if (s) { if (s.run || (s.rid && s.rid !== rid0)) started = true; if (started && !s.run) return Date.now(); } await sleep(20); }
      return null;
    };
    if (repeat) {   // 前回の完了表示が残っている状態をつくる
      await sel();
      const r0 = (await srvStatus()).rid;
      await page.click('#' + btn);
      await waitFinish(r0, 120000);
      for (let i = 0; i < 100; i++) { if (await page.evaluate(() => document.querySelector('#st')?.textContent === '待機中')) break; await sleep(100); }   // 画面も終わりを見るまで待つ（押した時に画面が「待機」の状態にそろえる）
      await sleep(900);
    }
    await sel();
    // 外から 10ms 刻みでサーバーの真の状態を見る
    let stop = false; const srv = [];
    const poller = (async () => { while (!stop) { const t = Date.now(); const s = await srvStatus(); if (s) srv.push({ t, ...s }); await sleep(10); } })();
    await sleep(Math.random() * 1000);   // 押す位相（poll の周期のどこか）
    const rid0 = (srv[srv.length - 1] || {}).rid;
    await page.evaluate(() => { window.__S.length = 0; window.__rec = true; window.__S.push({ t: window.__T(), s: window.__snap(), base: true }); });
    const clickAt = Date.now();
    const clickT = await page.evaluate(() => window.__T());
    await page.click('#' + btn, { timeout: 5000 });
    const finishAt = await waitFinish(rid0, 120000);
    await sleep(1800);   // 遅れて届く古い応答を待つ
    stop = true; await poller;
    const snaps = await page.evaluate(() => { window.__rec = false; return window.__S; });
    const Ls = await page.evaluate(() => window.__L);
    const base0 = snaps[0].s;
    const keys = new Set(); snaps.forEach((x) => Object.keys(x.s).forEach((k) => keys.add(k)));
    const flips = []; const finishT = finishAt ? finishAt : Infinity;
    for (const k of keys) {
      const rk = k.startsWith('row:') ? rowRank : rank[k];
      let prev = rk(base0[k] ?? ''), reached = false;
      for (const x of snaps.slice(1)) {
        const v = x.s[k] ?? ''; const r = rk(v);
        if (r !== prev) {
          if (prev >= 1 && r === 0 && reached && x.t < finishT - 100) flips.push({ key: k, at: Math.round(x.t - clickT), to: v });
          if (r >= 1) reached = true;
          prev = r;
        }
      }
    }
    if (process.env.DEBUG && flips.length) { const fk = flips[0].key; console.error('--- timeline', fk); snaps.forEach((x) => console.error(Math.round(x.t - clickT), JSON.stringify(x.s[fk]), x.s.st)); Ls.sort((a,b)=>a.tR-b.tR).forEach((e) => console.error('resp', e.url.slice(-6), 'sent', Math.round(e.t0 - clickT), 'got', Math.round(e.tR - clickT), JSON.stringify({run:e.run,rid:e.rid&&e.rid.slice(-4),step:e.step,nb:e.nb,done:e.done,items:e.items}))); }
    // 区間: 押す → 「開始中」→ 戻り（待機中）→ 処理中
    const stT = (pred, from = 0) => { const x = snaps.find((y) => y.t - clickT >= from && pred(y.s.st)); return x ? Math.round(x.t - clickT) : null; };
    const tPend = stT((v) => v === '開始中'); const tRun = stT((v) => v === '処理中');
    const tBack = tPend === null ? null : stT((v) => v === '待機中', tPend);
    const postDone = await page.evaluate(() => window.__postDone || 0);
    const firstRunR = Ls.filter((e) => e.url.endsWith('status') && e.run).map((e) => e.tR).sort((a, b) => a - b)[0] || Infinity;
    const blank = Ls.filter((e) => e.url.endsWith('status') && !e.run && !e.pend && e.t0 > postDone && e.tR < firstRunR && e.tR > clickT).length;
    const srvRunAt = Math.round(firstRunR - clickT);
    results.push({ n, tPend, tBack, tRun, backMs: tBack !== null && tRun !== null && tBack < tRun ? tRun - tBack : 0, serverBlank: blank, srvRunAt, flips: flips.length, flipDetail: flips.slice(0, 6), finishMs: finishAt ? finishAt - clickAt : null, nSnaps: snaps.length });
    process.stderr.write(`trial ${n} pend=${tPend} back=${tBack} run=${tRun} srvRun=${srvRunAt} blank=${blank} flips=${flips.length} fin=${finishAt ? finishAt - clickAt : null} ${flips.slice(0, 3).map((f) => f.key + '@' + f.at + '→' + f.to).join(' ')}\n`);
  }
  const rs = results.slice(1);
  const sum = { cond: { nJobs, inp, delay, repeat, btn }, trials: rs.length, trialsWithFlip: rs.filter((r) => r.flips > 0).length, totalFlips: rs.reduce((a, r) => a + r.flips, 0), maxBackMs: Math.max(0, ...rs.map((r) => r.backMs)), totalServerBlank: rs.reduce((a, r) => a + r.serverBlank, 0), medFinishMs: (() => { const v = rs.map((r) => r.finishMs).filter(Boolean).sort((a, b) => a - b); return v[Math.floor(v.length / 2)]; })() };
  console.log(JSON.stringify(sum));
  if (outFile) require('fs').writeFileSync(outFile, JSON.stringify({ sum, rs }, null, 1));
  await browser.close();
})().catch((e) => { console.error(e); process.exit(1); });
