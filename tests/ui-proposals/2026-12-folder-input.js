// 入力の種類「フォルダー」（中を下の階層まで読んで一覧の表にする）の欄の案（CLAUDE.md §3）。
// 撮り方: 本物の画面に読み込み、対象の編集を開いて window.FI.use('A','s2')。答えは /api/folder-peek と同じ形の見本。
// 場面: s1 種類を選んだだけ／s2 フォルダーを選んだ／s3 名前で絞り、読めない所がある
(() => {
 const $ = s => document.querySelector(s), E = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
 const P = '\\\\server\\share\\業務資料';
 // 種類・名前・階層・大きさ・更新・配下のファイル数・状態
 const ALL = [['d', '業務資料', 0, 4831838208, '2026-12-22 08:12:40', 3482, ''], ['f', '案内.docx', 1, 48210, '2026-11-04 10:22:05', '', ''], ['d', '営業', 1, 1288490188, '2026-12-22 08:12:40', 1204, ''], ['f', '見積一覧.xlsx', 2, 512044, '2026-12-21 17:40:11', '', ''],
  ['d', '2026', 2, 988490188, '2026-12-22 08:12:40', 860, ''], ['f', '売上_202612.csv', 3, 2210044, '2026-12-22 08:12:40', '', ''], ['f', '売上_202611.csv', 3, 2198800, '2026-11-30 18:02:09', '', ''], ['d', '人事', 1, '', '2026-10-01 09:00:00', '', '読む権限がありません'], ['d', '製造', 1, 3221225472, '2026-12-20 13:31:00', 2277, ''], ['f', '設備台帳.xlsx', 2, 904332, '2026-12-20 13:31:00', '', '']];
 const size = n => n === '' ? '' : n > 1e9 ? (n / 1073741824).toFixed(1) + ' GB' : n > 1e6 ? (n / 1048576).toFixed(1) + ' MB' : Math.round(n / 1024) + ' KB';
 const LESS = { 業務資料: 1840, 営業: 612, 2026: 430, 製造: 1228 };
 const rowsOf = (s, files) => s === 's3' ? ALL.filter(r => /\.(xlsx|csv)$/.test(r[1]) || (r[0] === 'd' && !files)).map(r => files ? [r[0], r[1], 0, ...r.slice(3)] : r[0] === 'd' && LESS[r[1]] ? [...r.slice(0, 5), LESS[r[1]], ''] : r) : ALL.filter(r => !r[6]);
 const sum = (s, files) => files ? 'ファイル 1,840・読めない所 1' : s === 's3' ? 'フォルダー 212・ファイル 1,840・読めない所 1' : 'フォルダー 212・ファイル 3,482';
 const S = document.createElement('style'); document.head.append(S);
 S.textContent = `.src-pick .src-btn:last-child:nth-child(odd){grid-column:1/-1}
 .fi{display:grid;gap:12px;font-size:13px;color:#22404d}.fi>*{margin:0}.fi small{color:#6b7f88;font-size:12px}
 .fi-f{display:grid;gap:5px;font-weight:700;font-size:12.5px}.fi-r{display:flex;gap:8px;align-items:center}.fi-r input,.fi-r select{flex:1;min-width:0}.fi-2{display:grid;grid-template-columns:1fr 1fr;gap:10px}
 .fi-chk{display:flex!important;align-items:center;gap:8px;font-weight:700;font-size:12.5px}.fi-chk input{width:16px!important;height:16px!important;min-height:0;flex:none;margin:0}
 .fi-seg{display:grid;grid-auto-flow:column;grid-auto-columns:1fr;background:#eef3f5;border-radius:9px;padding:3px}.fi-seg button{all:unset;text-align:center;padding:7px 4px;border-radius:7px;font-size:12.5px;font-weight:700;color:#4c646e;cursor:pointer}.fi-seg button.on{background:#fff;color:#087a8c;box-shadow:0 1px 3px #12303f26}
 .fi-peek{border:1px solid #dfe7eb;border-radius:11px;overflow:hidden;margin-top:14px;background:#fff}.fi-peek header{display:flex;align-items:center;gap:10px;padding:9px 12px;background:#f5f8fa;border-bottom:1px solid #e3eaee;font-size:13px}.fi-peek header .sp{flex:1}
 .fi-peek table{width:100%;border-collapse:collapse;font-size:12.5px}.fi-peek th{text-align:left;padding:6px 12px;font-size:11.5px;color:#5f737d;border-bottom:1px solid #e3eaee;background:#fbfcfd}.fi-peek td{padding:5px 12px;border-bottom:1px solid #f0f4f6;white-space:nowrap}.fi-peek .n{text-align:right;font-variant-numeric:tabular-nums}
 .fi-peek .d{font-weight:700;color:#17384e}.fi-peek .bad{color:#9a5b00;font-weight:700}.fi-ic{display:inline-block;width:15px;height:11px;border-radius:2px;background:#e4b85a;margin-right:7px;vertical-align:-1px;position:relative}.fi-ic::before{content:"";position:absolute;left:0;top:-3px;width:7px;height:4px;border-radius:2px 2px 0 0;background:#e4b85a}.fi-ic.f{width:10px;height:13px;background:#fff;border:1.5px solid #9fb2bb;margin:0 9px 0 2px}.fi-ic.f::before{display:none}
 .fi-empty{padding:22px;text-align:center;color:#6b7f88;font-size:13px}.fi-ok{color:#0b6b4a;font-weight:700}.fi-warn{color:#9a5b00;font-weight:700}
 .fi details{border:1px solid #dfe7eb;border-radius:10px;padding:9px 12px}.fi summary{cursor:pointer;font-weight:700;font-size:13px}.fi details[open]>summary{margin-bottom:10px}
 .fi-say{font-size:15px;line-height:2.5;font-weight:700}.fi-say select,.fi-say input{display:inline-block;width:auto;height:34px;min-height:0;margin:0 3px;border-color:#9ccfd6;color:#087a8c;font-weight:700}
 .fi-cards{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}.fi-card{all:unset;box-sizing:border-box;border:1px solid #dbe5e9;border-radius:10px;padding:10px;cursor:pointer;display:grid;gap:3px}.fi-card.on{border-color:#1b98a8;background:#e9f6f7}.fi-card b{font-size:13px}
 .fi-chips{display:flex;flex-wrap:wrap;gap:7px}.fi-chip{all:unset;cursor:pointer;border:1px dashed #a9c1ca;border-radius:999px;padding:5px 12px;font-size:12.5px;font-weight:700;color:#35606e}.fi-chip.on{border-style:solid;border-color:#9ccfd6;background:#e9f6f7;color:#087a8c}
 .fi-cbody{display:grid;grid-template-columns:1.45fr 1fr;gap:16px}.fi-wide{margin:4px 0 14px}
 .fi-dlg{position:fixed;inset:9% 16%;background:#fff;border-radius:14px;box-shadow:0 20px 60px #0b2430aa;padding:18px;z-index:99;overflow:hidden;display:grid;grid-template-rows:auto auto 1fr auto;gap:12px;font-size:13px}.fi-dlg h3{margin:0;font-size:17px}`;
 const path = (s, btn = '参照') => `<div class="fi-r"><input value="${s === 's1' ? '' : E(P)}" placeholder="例: \\\\server\\share\\業務資料"><button type="button" class="${s === 's1' ? '' : 'secondary'}">${btn}</button></div>`;
 const seg = (a, on) => `<div class="fi-seg">${a.map((x, i) => `<button type="button" class="${i === on ? 'on' : ''}">${x}</button>`).join('')}</div>`;
 const INC = ['両方', 'ファイルだけ', 'フォルダーだけ'], sel = (a, on = 0) => `<select>${a.map((x, i) => `<option ${i === on ? 'selected' : ''}>${x}</option>`).join('')}</select>`, DEP = ['すべての階層', 'この直下だけ', '2 階層まで', '3 階層まで'];
 const pat = s => s === 's3' ? '*.xlsx; *.csv' : '', ex = s => s === 's3' ? 'tmp; backup' : '';
 const names = s => `<div class="fi-2"><label class="fi-f">この名前のファイルだけ<input value="${pat(s)}" placeholder="空ならすべて（例: *.xlsx; *.csv）"></label><label class="fi-f">除くフォルダー<input value="${ex(s)}" placeholder="例: tmp; backup"></label></div>`;
 const hid = '<label class="fi-chk"><input type="checkbox"><span>隠しファイルも入れる</span></label>';
 const table = (s, n = 10, cols = 4, files) => `<table><thead><tr><th>名前</th><th class="n">大きさ</th>${cols > 2 ? '<th>更新日時</th>' : ''}${cols > 3 ? '<th class="n">配下のファイル</th><th>状態</th>' : ''}</tr></thead><tbody>${rowsOf(s, files).slice(0, n).map(r => `<tr><td class="${r[0]}" style="padding-left:${12 + r[2] * 20}px"><i class="fi-ic ${r[0]}"></i>${E(r[1])}</td><td class="n">${size(r[3])}</td>${cols > 2 ? `<td>${r[4]}</td>` : ''}${cols > 3 ? `<td class="n">${r[5] === '' ? '' : r[5].toLocaleString()}</td><td class="bad">${r[6]}</td>` : ''}</tr>`).join('')}</tbody></table>`;
 const head = (s, files) => `<header><b>出る表</b><span class="${s === 's3' ? 'fi-warn' : 'fi-ok'}">${sum(s, files)}</span><span class="sp"></span><small>先頭の 200 行・全 13 列</small></header>`;
 const peek = (s, n, c, files) => `<div class="fi-peek">${s === 's1' ? '<div class="fi-empty">フォルダーを選ぶと、ここにどんな表になるかが出ます</div>' : head(s, files) + table(s, n, c, files)}</div>`;
 const V = {
  A: s => ({ pane: `<label class="fi-f">フォルダー${path(s)}</label><div class="fi-f">入れる物${seg(INC, 0)}</div><label class="fi-f">深さ${sel(DEP)}</label>${names(s)}${hid}<button type="button" class="secondary">中身を見る</button>`, below: s === 's1' ? '' : peek(s, 8, 4) }),
  B: s => ({ pane: `<label class="fi-f">フォルダー${path(s)}</label><details ${s === 's3' ? 'open' : ''}><summary>絞り込み <small>${s === 's3' ? '*.xlsx; *.csv／tmp と backup を除く' : 'なし（すべての階層・ファイルとフォルダー）'}</small></summary><div class="fi"><div class="fi-f">入れる物${seg(INC, 0)}</div><label class="fi-f">深さ${sel(DEP)}</label>${names(s)}${hid}</div></details>`, below: peek(s, 9, 4) }),
  C: s => ({ pane: '<small>下の欄で決めます</small>', below: `<div class="fi-cbody fi-wide"><div>${`<label class="fi-f">フォルダー${path(s)}</label>`}${peek(s, 9, 3)}</div><div class="fi"><b>一覧に入れる物</b>${seg(INC, 0)}<label class="fi-f">深さ${sel(DEP)}</label><label class="fi-f">この名前のファイルだけ<input value="${pat(s)}" placeholder="空ならすべて"></label><label class="fi-f">除くフォルダー<input value="${ex(s)}" placeholder="例: tmp; backup"></label>${hid}</div></div>` }),
  D: s => ({ pane: `<label class="fi-f">フォルダー${path(s)}</label><div class="fi-say">の中の ${sel(['ファイルとフォルダー', 'ファイル'])} を、${sel(DEP)} 読んで、<input value="${pat(s)}" placeholder="すべての名前" size="14"> の物を一覧にする。<input value="${ex(s)}" placeholder="どれも" size="10"> は除く。</div>`, below: peek(s, 9, 4) }),
  E: s => ({ pane: `<label class="fi-f">フォルダー${path(s)}</label><div class="fi-f">何の一覧がほしいか<div class="fi-cards">${[['まるごと', 'ファイルとフォルダー、全階層'], ['ファイル', 'ファイルだけ。名前で絞れる'], ['フォルダー', '場所ごとの件数と大きさ']].map((x, i) => `<button type="button" class="fi-card ${i === (s === 's3' ? 1 : 0) ? 'on' : ''}"><b>${x[0]}</b><small>${x[1]}</small></button>`).join('')}</div></div>${s === 's3' ? names(s) : ''}`, below: peek(s, 9, 4, s === 's3') }),
  F: s => ({ pane: `<label class="fi-f">フォルダー<div class="fi-r"><input readonly value="${s === 's1' ? '' : E(P)}" placeholder="まだ選んでいません"><button type="button">フォルダーを調べる…</button></div></label><small>${s === 's1' ? '別の窓で、場所と入れる物を決めます' : sum(s)}</small>`, below: '', dlg: s === 's1' ? '' : `<h3>フォルダーを調べる</h3><div class="fi-r">${path(s).replace('class="fi-r"', 'class="fi-r" style="flex:2"')}${sel(INC.map((x, i) => i ? x : 'ファイルとフォルダー'))}${sel(DEP)}<input value="${pat(s)}" placeholder="名前で絞る"></div>${peek(s, 10, 4)}<div class="fi-r" style="justify-content:flex-end"><button type="button" class="secondary">やめる</button><button type="button">この一覧にする</button></div>` }),
  G: s => ({ pane: `<label class="fi-f">フォルダー${path(s)}</label>${s === 's1' ? '<small>選ぶだけで、下の階層まで全部を一覧にします</small>' : `<div class="fi-chips">${s === 's3' ? '<button class="fi-chip on">*.xlsx; *.csv だけ ×</button><button class="fi-chip on">tmp; backup を除く ×</button>' : ''}<button class="fi-chip">＋ 深さを決める</button>${s === 's3' ? '' : '<button class="fi-chip">＋ 名前で絞る</button><button class="fi-chip">＋ フォルダーを除く</button>'}<button class="fi-chip">＋ ファイルだけにする</button></div>`}`, below: peek(s, 9, 4) }),
 };
 window.FI = { list: Object.keys(V), use(k, s) {
  document.querySelectorAll('.fi-below,.fi-dlg').forEach(x => x.remove());
  let pane = $('.src-pane[data-src="folder"]'), pick = $('.src-pick');
  if (!pane) { pick.insertAdjacentHTML('beforeend', '<button type="button" class="src-btn" data-src="folder" role="tab"><b>フォルダー</b><small>中のファイルとフォルダーを、下の階層まで一覧の表にする</small></button>'); pick.insertAdjacentHTML('afterend', '<div class="src-pane" data-src="folder"></div>'); pane = $('.src-pane[data-src="folder"]') }
  document.querySelectorAll('.src-btn').forEach(b => b.classList.toggle('on', b.dataset.src === 'folder')); document.querySelectorAll('.src-pane').forEach(x => x.classList.toggle('on', x.dataset.src === 'folder'));
  const v = V[k](s); pane.innerHTML = `<div class="fi">${v.pane}</div>`; if (v.below) $('.io-columns').insertAdjacentHTML('afterend', `<div class="fi-below">${v.below}</div>`);
  if (v.dlg) $('#editor').insertAdjacentHTML('beforeend', `<div class="fi-dlg">${v.dlg}</div>`);
  $('#m-table').value = 'DATA'; $('#m-name').value = s === 's1' ? '新しい対象' : '業務資料の一覧';
  for (const t of ['inspect', 'period', 'variant']) { const x = $(`.editor-tab[data-etab="${t}"]`); if (x) x.hidden = true }   // RNE だけのタブ（本物も種類で隠す）
  let n = 0; document.querySelectorAll('.editor-tab:not(.etab-tool)').forEach(t => { const b = t.querySelector('.etab-badge'); if (!t.hidden && b) b.textContent = ++n });
  let sc = $('.io-columns'); while (sc && !(sc.scrollHeight > sc.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(sc).overflowY))) sc = sc.parentElement;
  if (sc) sc.scrollTop += $('.io-columns').getBoundingClientRect().top - sc.getBoundingClientRect().top - 4;
 } };
})();
