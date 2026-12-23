// 対象ファイルの「知らせ」（失敗・未実行）の見せ方の案（CLAUDE.md §3）。
// いま: 同じ失敗を、上の帯の「処理失敗」「要対応 2件」、一覧の上の「確認待ち 30件」と、別の言葉と数で 3 か所に出している。
// 撮り方: 本物の画面に読み込み、window.NT.use('A')。知らせの中身（件数・名前）は、本物の /api/freshness の答えを使う。
// 全案に共通の直し: 言葉は「失敗」「未実行」「遅れ」の 3 つだけ・行の「未実行 [未実行]」を 1 つに・上の帯で文を切らない。
(() => {
 const $ = s => document.querySelector(s), $$ = s => [...document.querySelectorAll(s)], E = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
 const CAUSE = '入力のファイルが見つかりません';
 const tri = n => `<svg viewBox="0 0 24 24" width="${n}" height="${n}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 4l9 16H3z"/><path d="M12 10v4.5M12 17.4v.1"/></svg>`;
 const clk = n => `<svg viewBox="0 0 24 24" width="${n}" height="${n}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/></svg>`;
 const COMMON = `
 .rp-age.none+.rp-flag{display:none}
 .rp-age.none{font-weight:700}
 .rt-text span{font-size:11px;overflow:visible}.runtime{min-width:0}
 #alert-badge .ab-text b{font-size:13px}#alert-badge .ab-text span{display:none}
 `;
 const BAR = `
 .nt{display:flex;align-items:center;gap:10px;min-height:38px;margin:0 0 8px;padding:0 8px 0 12px;box-sizing:border-box;border-radius:9px;font-size:13px;border:1px solid #f0c9c3;background:#fdf1ef;color:#22404d}
 .nt .sp{flex:1}.nt b{font-weight:800}.nt .ng{color:#a4362c}.nt .wa{color:#8a5a0c}.nt svg{flex:none}
 .nt button,.nt-b{height:28px;min-height:0;padding:0 12px;font-size:12.5px;font-weight:700;border-radius:7px;background:#fff;color:#a4362c;border:1px solid #e7b5ad;white-space:nowrap}
 .nt button.go{background:#b23f33;color:#fff;border-color:#b23f33}
 .nt a{color:#22404d;font-weight:700;text-decoration:none}.nt small{font-size:12px;color:#5b6b73}
 `;
 let bad = [], ng = [], nv = [];
 const names = a => a.map(x => `<a>${E(x.name)}</a>`).join('、');
 const word = () => { $$('.rp-flag').forEach(e => { if (e.textContent === '前回失敗') e.textContent = '失敗' }) };
 const head = (st, sub, alert) => {
  $('#st').textContent = st; $('#sub').textContent = sub; $('#dot').style.background = '#3ed1a0';
  const b = $('#alert-badge'); b.hidden = !alert; if (alert) { b.className = 'ctl alert-badge ab-error'; $('#alert-title').textContent = alert }
 };
 const band = h => { const o = $('#fresh-board'); o.hidden = true; const d = document.createElement('div'); d.id = 'nt-box'; d.innerHTML = h; o.after(d); return d };
 const V = {
  // 言葉と数だけをそろえる。帯は 1 本のまま
  A: { css: BAR, run() {
   head('待機中', '前回 12/23 11:56', `失敗 ${ng.length}件`);
   band(`<div class="nt"><span class="ng">${tri(16)}</span><b class="ng">失敗 ${ng.length}件</b><span>${names(ng)}</span><span class="sp"></span><b class="wa">未実行 ${nv.length}件</b><button type="button">失敗だけを見る</button><button type="button">未実行だけを見る</button></div>`) } },
  // 数が、そのまま絞り込み。帯は無い
  B: { css: `#fresh-board,#summary{display:none!important}.nt-tabs{display:flex;gap:2px;padding:3px;border-radius:10px;background:#e6edf0;border:1px solid #d5dfe4}
   .nt-tabs button{display:flex;align-items:center;gap:7px;height:30px;min-height:0;padding:0 13px;border-radius:7px;background:transparent;color:#3c5561;font-size:13px;font-weight:700;border:0}
   .nt-tabs button.on{background:#fff;color:#0b5a66;box-shadow:0 1px 3px #123c4826}.nt-tabs b{font-size:14px;font-weight:800;font-variant-numeric:tabular-nums}
   .nt-tabs .ng b{color:#fff;background:#b23f33;border-radius:999px;padding:1px 8px}.nt-tabs .ng{color:#a4362c}.nt-tabs .wa b{color:#8a5a0c}`, run() {
   head('待機中', '前回 12/23 11:56', `失敗 ${ng.length}件`);
   const jobs = cfg.jobs, off = jobs.filter(j => !j.enabled).length, ok = jobs.length - off - bad.length, d = document.createElement('div'); d.className = 'nt-tabs';
   d.innerHTML = `<button type="button" class="on">すべて <b>${jobs.length}</b></button><button type="button" class="ng">失敗 <b>${ng.length}</b></button><button type="button" class="wa">未実行 <b>${nv.length}</b></button><button type="button">正常 <b>${ok}</b></button><button type="button">無効 <b>${off}</b></button>`;
   $('.jb-idle').prepend(d) } },
  // 失敗だけを知らせ、次にすることまで帯に置く。未実行は知らせにしない
  C: { css: BAR + `.jobs-table tbody tr.is-stale:not(.is-stale-ng)>td:first-child{background-image:none}.nt{min-height:44px}`, run() {
   head('待機中', '前回 12/23 11:56', `失敗 ${ng.length}件`);
   band(`<div class="nt"><span class="ng">${tri(17)}</span><b class="ng">${ng.length}件が失敗しています</b><span>${names(ng)}</span><small>${CAUSE}</small><span class="sp"></span><button type="button">原因を見る</button><button type="button" class="go">${ng.length}件を実行し直す</button></div>`) } },
  // 失敗した対象を、一覧の一番上に集める
  D: { css: `#fresh-board{display:none!important}.nt-sec td{height:38px;padding:0 14px!important;line-height:38px;vertical-align:middle!important;font-size:13px;font-weight:800;border-bottom:1px solid #e3eaee}.nt-sec.ng td{background:#fdf1ef!important;color:#a4362c}.nt-sec.re td{background:#f3f7f9!important;color:#3c5561}
   .nt-sec small{font-weight:600;color:#5b6b73;margin-left:10px;font-size:12px}.nt-sec button{float:right;margin-top:6px;height:26px;line-height:1;min-height:0;padding:0 12px;font-size:12px;background:#b23f33;color:#fff;border-radius:7px}
   .jobs-table tbody tr.is-stale:not(.is-stale-ng)>td:first-child{background-image:none}`, run() {
   head('待機中', '前回 12/23 11:56', `失敗 ${ng.length}件`);
   const tb = $('#jobs-body'), n = tb.closest('table').querySelectorAll('thead th').length, sec = (c, h) => { const r = document.createElement('tr'); r.className = 'nt-sec ' + c; r.innerHTML = `<td colspan="${n}">${h}</td>`; return r };
   const rows = ng.map(x => tb.querySelector(`tr[data-id="${x.id}"]`)).filter(Boolean), re = sec('re', `ほかの対象 ${cfg.jobs.length - ng.length}件<small>未実行 ${nv.length}件</small>`);
   tb.prepend(sec('ng', `失敗 ${ng.length}件<small>${CAUSE}</small><button type="button">${ng.length}件を実行し直す</button>`), ...rows, re) } },
  // 知らせは上の帯の 1 か所だけ
  E: { css: `#fresh-board,#alert-badge{display:none!important}.nt-g{display:inline-flex;gap:6px;flex:none}.nt-p{display:inline-flex;align-items:center;gap:6px;height:38px;box-sizing:border-box;padding:0 14px;border-radius:10px;font-style:normal;font-size:12.5px;font-weight:800;color:#fff;background:#c2503f}.nt-p.wa{background:#ffffff1f;color:#ffe2ad}`, run() {
   head('待機中', '前回 12/23 11:56', '');
   $('.runtime').insertAdjacentHTML('afterend', `<span class="nt-g"><em class="nt-p">${tri(14)}失敗 ${ng.length}</em><em class="nt-p wa">未実行 ${nv.length}</em></span>`) } },
  // 別の解き方 1: 一覧の横に「次にすること」を並べる
  F: { css: `#fresh-board{display:none!important}.nt-wrap{display:grid;grid-template-columns:minmax(0,1fr) 300px;gap:12px;flex:1;min-height:0}.nt-wrap>*{min-height:0}
   .nt-side{border:1px solid #d9e3e8;border-radius:12px;background:#fff;padding:14px;display:flex;flex-direction:column;gap:12px;font-size:13px;color:#22404d;overflow:auto}.nt-side h3{margin:0;font-size:14px}
   .nt-c{border:1px solid #f0c9c3;background:#fdf6f5;border-radius:10px;padding:12px;display:grid;gap:6px}.nt-c.wa{border-color:#e6e0d0;background:#fbfaf6}.nt-c b{font-size:15px;color:#a4362c}.nt-c.wa b{color:#7a520f}.nt-c span{color:#4b626d;font-size:12.5px;line-height:1.6}
   .nt-c button{height:32px;min-height:0;font-size:13px;background:#b23f33;color:#fff;border-radius:8px}.nt-c.wa button,.nt-c button.s{background:#fff;color:#22404d;border:1px solid #cfdbe1}`, run() {
   head('待機中', '前回 12/23 11:56', `失敗 ${ng.length}件`);
   const t = $('.jobs-table').closest('.tablewrap,.table-wrap,.card,.panel') || $('.jobs-table').parentElement, w = document.createElement('div'); w.className = 'nt-wrap'; t.before(w); w.append(t);
   w.insertAdjacentHTML('beforeend', `<aside class="nt-side"><h3>次にすること</h3><div class="nt-c"><b>失敗 ${ng.length}件</b><span>${CAUSE}<br>${ng.map(x => E(x.name)).join('<br>')}</span><button type="button">${ng.length}件を実行し直す</button><button type="button" class="s">原因を見る</button></div><div class="nt-c wa"><b>未実行 ${nv.length}件</b><span>まだ 1 度も実行していない対象です</span><button type="button">まとめて選ぶ</button></div></aside>`) } },
  // 別の解き方 2: 対象ではなく原因でまとめる（同じ原因の失敗は 1 つの仕事）
  G: { css: BAR + `.nt{align-items:center;min-height:52px;background:#fff;border-left:4px solid #b23f33}.nt .c{display:grid;gap:2px}.nt .c span{font-size:12.5px;color:#4b626d}`, run() {
   head('待機中', '前回 12/23 11:56', '失敗の原因 1つ');
   band(`<div class="nt"><span class="ng">${tri(20)}</span><div class="c"><b class="ng">${CAUSE}</b><span>この原因で ${ng.length}件が失敗: ${names(ng)}</span></div><span class="sp"></span><button type="button">入力の場所を直す</button><button type="button" class="go">直したので実行し直す</button></div>`) } },
 };
 // ---- 2 回目: 良い所の組合せ（1 回目の 1 位は D の 76 点）----
 // 共通に足した物: 件数の切り替えが、そのまま全体の内訳（B）・主の操作は「直す」で、実行し直すのは次（G）・見つからないファイルの名前・行は「失敗」を先に・待機中の点は灰
 const CO = V.B.css.replace('#fresh-board,#summary{display:none!important}', '#fresh-board,#summary{display:none!important}') + `
  .nt-tabs i{font-style:normal;font-size:12px;color:#5b6b73;font-weight:600}.jobs-table tbody tr.is-stale:not(.is-stale-ng)>td:first-child{background-image:none}
  .nt-go{background:#0b6570!important;color:#fff!important;border:0!important}.nt-se{background:#fff!important;color:#22404d!important;border:1px solid #c5d3da!important}
  .rp-plan .rp-flag.ng{order:-1;font-size:12.5px;margin:0 2px 0 0}.rp-plan .rp-age.ng{font-size:13px;font-weight:700}.is-offrow .rp-age{color:#8b9aa2}`;
 const file = () => { const j = cfg.jobs.find(x => x.id === ng[0]?.id); return String(j?.text_path || '').split(/[\\/]/).pop() };
 const tabs = () => {
  const jobs = cfg.jobs, off = jobs.filter(j => !j.enabled).length, ok = jobs.length - off - bad.length, d = document.createElement('div'); d.className = 'nt-tabs'; d.setAttribute('role', 'tablist');
  d.innerHTML = `<button type="button" class="on">すべて <b>${jobs.length}</b></button><button type="button" class="ng">失敗 <b>${ng.length}</b></button><button type="button" class="wa">未実行 <b>${nv.length}</b></button><button type="button">正常 <b>${ok}</b></button><button type="button">無効 <b>${off}</b></button>`;
  $('.jb-idle').prepend(d) };
 const calm = () => {
  head('待機中', '前回 12/23 11:56', `失敗 ${ng.length}件`); $('#dot').style.background = '#94a9b5';
  cfg.jobs.filter(j => !j.enabled).forEach(j => { const r = $(`#jobs-body tr[data-id="${j.id}"]`); if (!r) return; r.classList.add('is-offrow'); const a = r.querySelector('.rp-age'); if (a) a.textContent = '無効' }) };
 const sec = (c, h) => { const n = $('.jobs-table').querySelectorAll('thead th').length, r = document.createElement('tr'); r.className = 'nt-sec ' + c; r.innerHTML = `<td colspan="${n}"><div class="nt-sl">${h}</div></td>`; return r };
 const SEC = `.nt-sec td{height:44px;padding:0 14px!important;border-bottom:1px solid #e3eaee}.nt-sl{display:flex;align-items:center;gap:12px;font-size:13px}.nt-sl .sp{flex:1}.nt-sl b{font-size:14px;font-weight:800}.nt-sl span{color:#3c5561}
  .nt-sl button{height:30px;min-height:0;padding:0 13px;font-size:12.5px;font-weight:700;border-radius:7px}.nt-sec.ng td{background:#fdf1ef!important}.nt-sec.ng b{color:#a4362c}.nt-sec.wa td{background:#faf6ec!important}.nt-sec.wa b{color:#7a520f}.nt-sec.re td{height:34px;background:#f1f5f7!important}.nt-sec.re b{color:#3c5561;font-size:13px}`;
 const why = () => `<span>入力のファイル <strong>${E(file())}</strong> が見つかりません</span>`;
 const acts = `<button type="button" class="nt-go">入力の場所を直す</button><button type="button" class="nt-se">${'{n}'}件を実行し直す</button>`;
 const row = x => $(`#jobs-body tr[data-id="${x.id}"]`);
 Object.assign(V, {
  H: { css: CO + SEC, run() { calm(); tabs(); const tb = $('#jobs-body');
   $('#filter-summary').textContent = '失敗が先・登録順';
   tb.prepend(sec('ng', `<span style="color:#a4362c;display:flex">${tri(17)}</span><b>失敗 ${ng.length}件</b>${why()}<span class="sp"></span>${acts.replace('{n}', ng.length)}`), ...ng.map(row).filter(Boolean), sec('re', `<b>ほかの対象 ${cfg.jobs.length - ng.length}件</b><span>登録順</span>`)) } },
  I: { css: CO + BAR + `.nt{min-height:54px;background:#fff;border:1px solid #ecc9c3;border-left:4px solid #b23f33}.nt .c{display:grid;gap:2px}.nt .c b{font-size:14px}.nt .c span{font-size:12.5px;color:#3c5561}.nt button{height:32px}`, run() { calm(); tabs();
   band(`<div class="nt"><span class="ng">${tri(20)}</span><div class="c"><b class="ng">入力のファイル ${E(file())} が見つかりません</b><span>この原因で ${ng.length}件が失敗: ${names(ng)}</span></div><span class="sp"></span>${acts.replace('{n}', ng.length)}</div>`) } },
  J: { css: CO + SEC + `.nt-tabs{display:none!important}#summary{display:inline-flex!important}.nt-sec.wa td{height:40px}`, run() { calm(); const tb = $('#jobs-body'), off = cfg.jobs.filter(j => !j.enabled), okj = cfg.jobs.filter(j => j.enabled && !bad.find(b => b.id === j.id)), auto = nv.filter(x => x.next_run).length;
   $('#filter-summary').textContent = '状態ごと';
   tb.prepend(sec('ng', `<span style="color:#a4362c;display:flex">${tri(17)}</span><b>失敗 ${ng.length}件</b>${why()}<span class="sp"></span>${acts.replace('{n}', ng.length)}`), ...ng.map(row).filter(Boolean),
    sec('wa', `<span style="color:#8a5a0c;display:flex">${clk(16)}</span><b>未実行 ${nv.length}件</b><span>${auto}件は予定の時刻に自動で実行します。手動の ${nv.length - auto}件は、実行を押すと始まります</span><span class="sp"></span><button type="button" class="nt-se">手動の ${nv.length - auto}件を選ぶ</button>`), ...nv.map(row).filter(Boolean),
    sec('re', `<b>正常 ${okj.length}件</b>`), ...okj.map(row).filter(Boolean), sec('re', `<b>無効 ${off.length}件</b>`)) } },
  K: { css: CO + BAR + `.nt{min-height:44px}.nt button{height:30px}`, run() { calm(); tabs();
   band(`<div class="nt"><span class="ng">${tri(17)}</span><b class="ng">失敗 ${ng.length}件</b><span>入力のファイル <b>${E(file())}</b> が見つかりません</span><small>${ng.map(x => E(x.name)).join('・')}</small><span class="sp"></span>${acts.replace('{n}', ng.length)}</div>`) } },
 });
 window.NT = { keys: ['0', ...Object.keys(V)], use(k) {
  const it = Object.values(freshInfo); bad = it.filter(x => x.state !== 'ok' && cfg.jobs.find(j => j.id === x.id)?.enabled); ng = bad.filter(x => x.state === 'failed'); nv = bad.filter(x => x.state === 'never');
  if (k === '0') return; const s = document.createElement('style'); s.textContent = COMMON + V[k].css; document.head.append(s); word(); V[k].run() } };
})();
