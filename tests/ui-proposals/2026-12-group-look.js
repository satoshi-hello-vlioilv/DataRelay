// 2.225.0 グループの見出しの見た目の案（CLAUDE.md §3）。「縁の色が変わるデザインが好きになれない。もっとスタイリッシュでモダンに」
// 畳む・まとめて実行・ドラッグ・貼り付きなどの動きは本物の画面のまま。ここで比べるのは見た目だけ。
// 撮り方: 本物の画面に読み込み、window.GL.use('A') のあと render() のたびに window.GL.paint() を呼ぶ。
(() => {
 const $$ = (s, r = document) => [...r.querySelectorAll(s)];
 const svg = (d, w = 15) => `<svg viewBox="0 0 24 24" width="${w}" height="${w}" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
 const FOLDER = '<path d="M3.5 7.5a2 2 0 0 1 2-2h3.6l2 2.2h7.4a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>';
 // どの案でも、グループごとに変わる色（見出しの下の線・四角）は使わない
 const BASE = `
 #jobs.gl .jobs-table{border-collapse:separate;border-spacing:0}
 #jobs.gl .jobs-table tr.grp-head td,#jobs.gl .jobs-table tr.grp-head.is-sub td{box-shadow:inset 0 -1px 0 #e3eaee}
 #jobs.gl .grp-dot{display:none}
 #jobs.gl .gl-st{display:inline-flex;align-items:center;gap:5px;font-size:12px;font-weight:600;color:#6b7f88;white-space:nowrap}
 #jobs.gl .gl-st i{width:7px;height:7px;border-radius:50%;background:#b9c6cc}
 #jobs.gl .gl-st.warn{color:#8a5a0c}#jobs.gl .gl-st.warn i{background:#e0a43a}
 #jobs.gl .gl-st.ng{color:#a4463d}#jobs.gl .gl-st.ng i{background:#c9574d}
 #jobs.gl .grp-chips{gap:12px}`;
 const GHOST = k => `
 #jobs.gl-${k} .grp-run{background:transparent;color:#0b7a86;border:1px solid transparent;font-weight:700}
 #jobs.gl-${k} tr.grp-head:hover .grp-run,#jobs.gl-${k} .grp-run:focus-visible{background:#fff;border-color:#b9d6db}
 #jobs.gl-${k} .grp-run:hover{background:#0f9b97!important;color:#fff;border-color:#0f9b97!important}`;
 const V = {
  A: { name: '色の線と四角を消し、見出しを淡い灰の帯にする（いちばん小さな変更）', st: 0, css: `
   #jobs.gl-A tr.grp-head td,#jobs.gl-A tr.grp-head.is-closed td{background:#f1f5f7}
   #jobs.gl-A tr.grp-head.is-sub td{background:#f8fafb}` },
  B: { name: 'グループごとに 1 枚の白いカード（角丸・淡い影・間の空き）', st: 1, css: `
   #jobs.gl-B .tablebox{background:transparent;border-color:transparent}
   #jobs.gl-B tr[data-id]:not(.selected) td{background:#fff}#jobs.gl-B tr[data-id]:not(.selected):hover td{background:#f7fbfc}
   #jobs.gl-B tr.grp-gap td{height:14px;background:transparent}
   #jobs.gl-B tr.grp-head:not(.is-sub) td{border-radius:12px 12px 0 0;box-shadow:inset 0 0 0 1px #dfe7eb;clip-path:inset(0 0 1px 0)}
   #jobs.gl-B tr.grp-head.is-closed:not(.is-sub) td{border-radius:12px;clip-path:none}
   #jobs.gl-B tr[data-id] td:first-child{border-left:1px solid #dfe7eb}#jobs.gl-B tr[data-id] td:last-child{border-right:1px solid #dfe7eb}
   #jobs.gl-B tr.gl-last td{border-bottom:1px solid #dfe7eb}
   #jobs.gl-B tr.gl-last td:first-child{border-radius:0 0 0 12px}#jobs.gl-B tr.gl-last td:last-child{border-radius:0 0 12px 0}
   #jobs.gl-B .grp-name{font-size:15px}` + GHOST('B') },
  C: { name: '見出しを角丸の淡い帯（内側に浮かせる）にし、操作は触れたときに濃くなる', st: 1, css: `
   #jobs.gl-C tr.grp-head td,#jobs.gl-C tr.grp-head.is-sub td{box-shadow:none;background:#fff;padding:4px 8px;height:44px}
   #jobs.gl-C tr.grp-gap td{background:#fff;height:8px}
   #jobs.gl-C .grp-bar,#jobs.gl-C tr.is-sub .grp-bar{height:36px;border-radius:9px;background:#eef3f6}
   #jobs.gl-C tr.is-sub .grp-bar{background:#f6f9fa}
   #jobs.gl-C .grp-bar.has-dh{padding-left:16px}
   #jobs.gl-C tr.grp-head:hover .grp-bar{background:#e5eef2}` + GHOST('C') },
  D: { name: 'フォルダーの印（1 色の角丸タイル）と太い名前。1 色だけで通す', st: 1, icon: 1, css: `
   #jobs.gl-D tr.grp-head td,#jobs.gl-D tr.grp-head.is-closed td{background:#fff}
   #jobs.gl-D .gl-ic{width:26px;height:26px;border-radius:8px;display:grid;place-items:center;background:#e3f3f4;color:#0b7a86;flex:none}
   #jobs.gl-D tr.is-sub .gl-ic{width:22px;height:22px;border-radius:7px;background:#f0f5f7;color:#5d7681}
   #jobs.gl-D .grp-name{font-size:15px}` + GHOST('D') },
  E: { name: '見出しは地色の上に大きな字だけ、行を白い 1 枚の札に入れる（設定アプリの形）', st: 1, css: `
   #jobs.gl-E .tablebox{background:transparent;border-color:transparent}
   #jobs.gl-E tr[data-id]:not(.selected) td{background:#fff}#jobs.gl-E tr[data-id]:not(.selected):hover td{background:#f7fbfc}
   #jobs.gl-E tr.grp-gap td{height:10px;background:transparent}
   #jobs.gl-E tr.grp-head:not(.is-sub) td{background:#f3f6f8;box-shadow:none}
   #jobs.gl-E tr.grp-head:not(.is-sub) .grp-name{font-size:16px;letter-spacing:.01em}
   #jobs.gl-E tr.grp-head.is-sub td{background:#fff;box-shadow:inset 1px 0 0 #dfe7eb,inset -1px 0 0 #dfe7eb,inset 0 -1px 0 #e9eff2}
   #jobs.gl-E tr[data-id] td:first-child{border-left:1px solid #dfe7eb}#jobs.gl-E tr[data-id] td:last-child{border-right:1px solid #dfe7eb}
   #jobs.gl-E tr.gl-first td{border-top:1px solid #dfe7eb}#jobs.gl-E tr.gl-last td{border-bottom:1px solid #dfe7eb}
   #jobs.gl-E tr.gl-first td:first-child{border-top-left-radius:12px}#jobs.gl-E tr.gl-first td:last-child{border-top-right-radius:12px}
   #jobs.gl-E tr.gl-last td:first-child{border-bottom-left-radius:12px}#jobs.gl-E tr.gl-last td:last-child{border-bottom-right-radius:12px}` + GHOST('E') },
  // 方向が違う 2 案
  F: { name: '（方向が違う）色は状態だけに使う: 見出しに「正常・遅れ・失敗・無効」の内訳の細い帯', st: 1, meter: 1, css: `
   #jobs.gl-F tr.grp-head td,#jobs.gl-F tr.grp-head.is-closed td{background:#f7f9fb}
   #jobs.gl-F .gl-meter{display:flex;gap:2px;width:120px;height:5px;flex:none}
   #jobs.gl-F .gl-meter i{border-radius:99px;min-width:5px}
   #jobs.gl-F .gl-meter .ok{background:#58b59f}#jobs.gl-F .gl-meter .warn{background:#e0a43a}#jobs.gl-F .gl-meter .ng{background:#c9574d}#jobs.gl-F .gl-meter .off{background:#cfd9de}
   #jobs.gl-F tr[data-id]>td:first-child{box-shadow:none!important}` + GHOST('F') },
  G: { name: '（方向が違う）左の木の線で親子とまとまりを示し、見出しは行と同じ軽さにする', st: 1, tree: 1, css: `
   #jobs.gl-G tr.grp-gap td{background:#fff;height:6px}
   #jobs.gl-G tr.grp-head td,#jobs.gl-G tr.grp-head.is-closed td{background:#fff;box-shadow:none}
   #jobs.gl-G tr[data-id] td.col-name{background-image:repeating-linear-gradient(90deg,transparent 0 13px,#cfdbe0 13px 14px,transparent 14px 22px);background-size:calc((var(--rd,0) + 1)*22px) 100%;background-repeat:no-repeat;padding-left:calc(26px + var(--rd,0)*22px)}
   #jobs.gl-G .grp-name{font-size:14.5px}` + GHOST('G') },
 };

 // ── 第 2 回: 1 回目で見つかった作りの不具合（実行中の行の地色が消える・枠の途切れ・チェックの 1px のずれ・角で曲がる警告の線）を直した
 //    上位 3 案（E2・C2・B2）と、良い所を合わせた 4 案（H〜K）
 const LINE = '#dfe7eb';
 const CARD = (k, headIn) => `
  #jobs.gl-${k} .tablebox{background:transparent;border-color:transparent}
  #jobs.gl-${k} tr.grp-gap td{height:12px;background:transparent}
  #jobs.gl-${k} tr[data-id] td{background-color:#fff}
  #jobs.gl-${k} tr[data-id]:hover td{background-color:#f7fbfc}
  #jobs.gl-${k} tr[data-id].selected td{background-color:#e6f4f7}
  #jobs.gl-${k} tr[data-id]:has(.rowprogress.is-running) td{background-color:#eff9fb}
  #jobs.gl-${k} tr[data-id]:has(.rowprogress.is-error) td{background-color:#fff8f7}
  #jobs.gl-${k} tr[data-id] td:first-child,#jobs.gl-${k} tr.is-sub td{box-shadow:inset 1px 0 0 ${LINE}}
  #jobs.gl-${k} tr[data-id] td:last-child{box-shadow:inset -1px 0 0 ${LINE}}
  #jobs.gl-${k} tr.is-sub td{box-shadow:inset 1px 0 0 ${LINE},inset -1px 0 0 ${LINE},inset 0 -1px 0 #e9eff2!important}
  #jobs.gl-${k} tr.gl-last td{border-bottom:1px solid ${LINE}}
  #jobs.gl-${k} tr.gl-last td:first-child{border-bottom-left-radius:12px}#jobs.gl-${k} tr.gl-last td:last-child{border-bottom-right-radius:12px}`
  + (headIn ? '' : `
  #jobs.gl-${k} tr.gl-first td{border-top:1px solid ${LINE}}
  #jobs.gl-${k} tr.gl-first td:first-child{border-top-left-radius:12px}#jobs.gl-${k} tr.gl-first td:last-child{border-top-right-radius:12px}`);
 // 確認待ちの印: 左端いっぱいの線をやめ、行の中の短い角丸の印にする（「一覧の左に線の付いた行」のまま）
 const MARK = k => `
  #jobs.gl-${k} tr.is-stale>td:first-child,#jobs.gl-${k} tr.is-stale-ng>td:first-child{background-image:linear-gradient(#e0a43a,#e0a43a);background-repeat:no-repeat;background-size:3px 22px;background-position:4px center;box-shadow:inset 1px 0 0 ${LINE}!important}
  #jobs.gl-${k} tr.is-stale-ng>td:first-child{background-image:linear-gradient(#c9574d,#c9574d)}`;
 const SOFT = k => `
  #jobs.gl-${k} .grp-run{background:#e2f3f3;color:#0a6e76;font-weight:700}
  #jobs.gl-${k} .grp-run:hover{background:#0f9b97!important;color:#fff}
  #jobs.gl-${k} tr.is-sub .grp-run{height:26px;background:transparent;box-shadow:inset 0 0 0 1px #cfe3e6}
  #jobs.gl-${k} tr.is-sub .grp-name{font-size:13px}`;
 const EHEAD = k => `
  #jobs.gl-${k} tr.grp-head:not(.is-sub) td{background:#f3f6f8;box-shadow:none}
  #jobs.gl-${k} tr.grp-head:not(.is-sub) .grp-name{font-size:16px}
  #jobs.gl-${k} tr.grp-head.is-closed:not(.is-sub) td{background:#fff;border-radius:12px;box-shadow:inset 0 0 0 1px ${LINE}}`;
 const SUBTINT = k => `#jobs.gl-${k} tr.grp-head.is-sub td{background:#f5f8fa}`;
 const BHEAD = k => `
  #jobs.gl-${k} tr.grp-head:not(.is-sub) td{background:#fff;border-radius:12px 12px 0 0;box-shadow:inset 1px 0 0 ${LINE},inset -1px 0 0 ${LINE},inset 0 1px 0 ${LINE}}
  #jobs.gl-${k} tr.grp-head.is-closed:not(.is-sub) td{border-radius:12px;box-shadow:inset 0 0 0 1px ${LINE}}
  #jobs.gl-${k} tr.grp-head:not(.is-sub) .grp-name{font-size:15.5px}`;
 const CBAR = k => `
  #jobs.gl-${k} tr.grp-head td,#jobs.gl-${k} tr.grp-head.is-sub td{box-shadow:none;background:#fff;padding:3px 0;height:42px}
  #jobs.gl-${k} tr.grp-head.is-sub td{height:38px}
  #jobs.gl-${k} tr.grp-gap td{background:#fff;height:8px}
  #jobs.gl-${k} .grp-bar{height:36px;border-radius:9px;background:#e9f0f3;margin:0 4px;padding-right:6px}
  #jobs.gl-${k} .grp-bar.has-dh{padding-left:20px}
  #jobs.gl-${k} tr.is-sub .grp-bar{height:32px;background:#f5f8fa}
  #jobs.gl-${k} .grp-name{font-size:14.5px}
  #jobs.gl-${k} tr[data-id]:has(+ tr.grp-head) td,#jobs.gl-${k} tr[data-id]:has(+ tr.grp-gap) td{border-bottom-color:transparent}`;
 Object.assign(V, {
  B2: { name: 'B ＋ 不具合の直し', st: 1, css: CARD('B2', 1) + BHEAD('B2') + MARK('B2') + GHOST('B2') },
  C2: { name: 'C ＋ 直し（帯の下の罫線なし・右端のボタンを行の列に合わせる・子の見出しを低く）', st: 1, css: CBAR('C2') + MARK('C2') + GHOST('C2') },
  E2: { name: 'E ＋ 不具合の直し', st: 1, css: CARD('E2') + EHEAD('E2') + MARK('E2') + GHOST('E2') },
  H: { name: 'E ＋ 畳んだグループもカード ＋ 子の見出しは淡い帯 ＋ 「グループを実行」に淡い地', st: 1, css: CARD('H') + EHEAD('H') + SUBTINT('H') + MARK('H') + SOFT('H') },
  I: { name: 'B のカード ＋ 子の見出しは淡い帯 ＋ 淡い地のボタン（見出しもカードの中）', st: 1, css: CARD('I', 1) + BHEAD('I') + SUBTINT('I') + MARK('I') + SOFT('I') },
  J: { name: 'I ＋ カードの見出しに淡い地（見出しと中身の境をはっきり）', st: 1, css: CARD('J', 1) + BHEAD('J') + SUBTINT('J') + MARK('J') + SOFT('J') + `
   #jobs.gl-J tr.grp-head:not(.is-sub):not(.is-closed) td{background:#eaf1f4}#jobs.gl-J .grp-run{background:#fff}` },
  K: { name: 'C の帯 ＋ 淡い地のボタン ＋ 行の名前を見出しより 1 段下げる', st: 1, css: CBAR('K') + MARK('K') + SOFT('K') + `
   #jobs.gl-K tr[data-id] td.col-name{padding-left:calc(24px + var(--rd,0)*22px)}` },
 });
 // 行の「しばらく実行なし」と見出しの「遅れています」は同じ状態。見出しも行と同じ言葉にする（2 回目から全案）
 const WORD = { stale: 'しばらく実行なし', failed: '前回失敗' }, word = s => WORD[s] || FRESH_STATE[s][0];
 let cur = '';
 const orig = window.groupChipsHtml;
 const freshOf = jobs => { const fr = {}; jobs.forEach(j => { const f = freshInfo[j.id]; if (f && f.state !== 'ok' && FRESH_STATE[f.state] && rowLive[j.id]?.cls !== 'is-done') fr[f.state] = (fr[f.state] || 0) + 1; }); return fr; };
 const chips = jobs => { const off = jobs.filter(j => !j.enabled).length;
  return (off ? `<span class="gl-st"><i></i>無効 ${off}</span>` : '') + Object.entries(freshOf(jobs)).map(([s, k]) => `<span class="gl-st ${FRESH_STATE[s][1] === 'fb-ng' ? 'ng' : 'warn'}"><i></i>${word(s)} ${k}</span>`).join(''); };
 window.groupChipsHtml = jobs => (V[cur] && V[cur].st ? chips : orig)(jobs);   // 描き直し（1 秒ごとの進み具合）でも案の見せ方のまま
 const st = document.createElement('style'); document.head.append(st);
 function paint() {
  const v = V[cur]; if (!v) return;
  const rows = $$('#jobs-body tr');
  rows.forEach((tr, i) => {
   const p = rows[i - 1], n = rows[i + 1], top = x => x && x.classList.contains('grp-head') && !x.classList.contains('is-sub');
   const edge = !n || n.classList.contains('grp-gap');
   if (tr.classList.contains('grp-gap')) return;
   tr.classList.toggle('gl-last', edge && !top(tr)); tr.classList.toggle('gl-first', !!top(p));
  });
  $$('#jobs-body tr.grp-head').forEach(h => {
   const jobs = groupJobs(h.dataset.group), off = jobs.filter(j => !j.enabled).length, c = h.querySelector('.grp-chips'), fr = freshOf(jobs);
   // 件数と同じことを言う「有効 6」は出さず、いつもと違うもの（無効・確認待ち）だけを出す
   if (v.st) c.innerHTML = chips(jobs);
   if (v.meter && !h.querySelector('.gl-meter')) {
    const ng = Object.entries(fr).filter(([s]) => FRESH_STATE[s][1] === 'fb-ng').reduce((a, [, k]) => a + k, 0), wa = Object.values(fr).reduce((a, b) => a + b, 0) - ng;
    c.insertAdjacentHTML('beforebegin', '<span class="gl-meter">' + [['ok', jobs.length - off - ng - wa], ['warn', wa], ['ng', ng], ['off', off]].filter(x => x[1] > 0).map(([k, x]) => `<i class="${k}" style="flex:${x}"></i>`).join('') + '</span>');
   }
   if (v.icon && !h.querySelector('.gl-ic')) h.querySelector('.grp-tw').insertAdjacentHTML('afterend', `<span class="gl-ic">${svg(FOLDER)}</span>`);
  });
 }
 window.GL = { V, paint, use(k) { cur = k; const j = document.querySelector('#jobs'); j.className = j.className.replace(/\bgl(-\w+)?\b/g, '').trim() + (V[k] ? ` gl gl-${k}` : ''); st.textContent = V[k] ? BASE + V[k].css : ''; render(); paint(); } };
})();
