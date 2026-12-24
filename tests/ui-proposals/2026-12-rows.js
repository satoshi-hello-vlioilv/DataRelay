// 対象ファイルの一覧の「行」の見せ方の案（CLAUDE.md §3・2.238.0）。
// いまの困りごと: 濃い「実行」が全行に並んで目立ち過ぎる／「共通」と出るだけの出力先が広く、入力の場所は 40 行中 30 行で切れる
//   （しかも場所の行に、上の行と同じファイル名をもう一度出している）／つまみ・チェック・有効の札が左端に詰まっている／全行が「有効」で、無効が埋もれる。
// 撮り方: 本物の画面に読み込み、RW.use('A')。列を作る関数（cellHtml）と幅（COLUMNS・COL_GROW）を差し替えて、本物の render() で描く。
(() => {
 const tri = '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" aria-hidden="true"><path d="M8 5.5v13l10.5-6.5z"/></svg>';
 const dir = p => String(p || '').replace(/[\\/][^\\/]*$/, '');                       // 場所だけ（ファイル名は上の行に出ている）
 const tail = (p, t = p) => `<div class="subtext rw-path" data-full="${E(p)}" title="${E(t)}">${E(p)}</div>`;
 // 入らない場所は、頭からフォルダーの区切りごとに省く（違いが出る末尾を残す。語の途中では切らない）
 const fit = () => { const a = [...document.querySelectorAll('.rw .jobs-table [data-full]')], m = a.map(e => [e.clientWidth, (f => `${f.fontWeight} ${f.fontSize} ${f.fontFamily}`)(getComputedStyle(e)), e.dataset.pre || '']);
  a.forEach((e, i) => { const [w, f, pre] = m[i], s = e.dataset.full.split(/(?=\\(?!\\))/); let n = 0, t = pre + e.dataset.full; while (textWidth(t, f) > w && n < s.length - 1) t = pre + '…' + s.slice(++n).join(''); e.textContent = t }) };
 const base = { cell: cellHtml, src: sourceCellBase, w: Object.fromEntries(COLUMNS.map(c => [c.key, c.w])), grow: { ...COL_GROW }, head: Object.fromEntries(COLUMNS.map(c => [c.key, [c.head, c.name]])), vis: colVisible, folder: outputFolderCell };
 // 全案に共通: 場所は画面の書体・ファイル名を重ねない・頭から省く。左端に間を取る
 const COMMON = `
 .rw .rw-path{font-size:11.5px;color:#5f737d}
 .rw .jobs-table td.c-check{padding-left:6px;padding-right:4px}
 .rw .jobs-table tr.reorderable .drag-handle{margin-right:6px;opacity:0;transition:opacity .12s}
 .rw .jobs-table tr.reorderable:hover .drag-handle,.rw .jobs-table tr.selected .drag-handle{opacity:1}
 .rw .rw-out{color:#a76100}.rw .rw-out.is-common{color:#647581;font-weight:600}
 .rw .rw-off{display:inline-block;padding:1px 7px;border-radius:9px;font-size:10.5px;font-weight:800;color:#5c6870;background:#e6ebee;margin-right:6px;vertical-align:1px}
 .rw tr.rw-dis .primarytext,.rw tr.rw-dis .subtext,.rw tr.rw-dis .rp-age{color:#7d8b93}`;
 // 軽い「実行」: ふだんは白地に色の文字と枠。行に触れると濃くなる
 const LIGHT = `
 .rw .rowactions button{height:30px;min-width:44px;padding:0 11px!important;font-size:12px!important;border-radius:8px}
 .rw .run-one{background:#fff;color:#0b7a86;border:1px solid #b9d6db}
 .rw .edit{background:transparent;color:#4b626d;border:1px solid transparent}
 .rw tr[data-id]:hover .run-one,.rw tr.selected .run-one{background:#0b6577;color:#fff;border-color:#0b6577}
 .rw tr[data-id]:hover .edit{background:#edf3f5}`;
 const src = j => { const h = base.src(j); return (j.source || 'rne') === 'rne' ? h.replace(/<div class="subtext pathtext">.*<\/div>$/, tail(dir(j.rne_path), j.rne_path)) : h.replace('subtext pathtext', 'subtext') };
 const outDir = (j, common) => { const v = j.output_folder || cfg.default_output_folder || ''; return v === common && common ? `<a class="output-link is-common" href="#" data-path="${E(v)}" title="${E(v)}">共通</a>` : `<a class="output-link rw-out" href="#" data-path="${E(v)}" data-full="${E(v)}" title="${E(v)}">${E(v)}</a>` };
 const fmt = j => formatName(j.output_format);
 const cells = o => (k, j, ctx) => o[k] ? o[k](j, ctx) : k === 'source' ? src(j) + postCellLine(j) : k === 'folder' ? outDir(j, ctx.commonOut) : base.cell(k, j, ctx);
 const acts = (run, edit = '詳細') => () => `<div class="rowactions"><button class="run-one" title="この対象だけ実行">${run}</button><button class="edit secondary" title="詳細">${edit}</button></div>`;
 const nameOff = j => base.cell('name', j, {}).replace('<div class="primarytext"', '<div class="primarytext"').replace(/(<div class="primarytext"[^>]*>)/, `$1${j.enabled ? '' : '<span class="rw-off">無効</span>'}`);
 const sw = j => `<button type="button" class="state rw-sw ${j.enabled ? 'on' : 'off'}" role="switch" aria-checked="${j.enabled}" title="押すと${j.enabled ? '無効' : '有効'}にします"><i></i></button>`;
 const SW = `
 .rw .rw-sw{width:30px;height:17px;padding:0;border-radius:99px;position:relative;border:0;background:#c3ced4;vertical-align:middle}.rw .rw-sw.on{background:#2a9c8f}
 .rw .rw-sw i{position:absolute;top:2px;left:2px;width:13px;height:13px;border-radius:50%;background:#fff}.rw .rw-sw.on i{left:15px}`;
 const V = {
  A: { name: 'いまの列のまま、「実行」を軽くし、出力先の幅を入力へ回す（いちばん小さな変更）', w: { check: 46, folder: 150 }, grow: { name: 3, source: 5, file: 2, folder: 1 }, css: LIGHT, cell: {} },
  B: { name: '「実行」を丸い ▷ だけにし、有効の札をやめて無効だけ出す', w: { check: 46, folder: 150, action: 128 }, grow: { name: 3, source: 5, file: 2, folder: 1 }, hide: ['state'], cell: { name: nameOff, action: acts(tri) },
   css: LIGHT + `.rw .rowactions .run-one{width:32px;height:32px;min-width:32px;padding:0!important;border-radius:50%;display:grid;place-items:center;background:#eaf5f6;border-color:transparent}` },
  C: { name: '出力先を出力ファイルの列へ入れ、列を 1 つ減らす（形式は札）', w: { check: 46, file: 260 }, grow: { name: 3, source: 4, file: 4 }, hide: ['folder'], cell: { file: (j, c) => `<div class="primarytext"><i class="src-tag">${E(fmt(j))}</i>${E(j.output_file)}</div>` + outDir(j, c.commonOut).replace('>共通<', '>共通の出力先<') },
   css: LIGHT + `.rw .col-file .output-link{font-size:11.5px;font-weight:600}` },
  D: { name: '「実行」「詳細」は、触れた行・選んだ行にだけ出す', w: { check: 46, folder: 150, action: 130 }, grow: { name: 3, source: 5, file: 2, folder: 1 }, hide: ['state'], cell: { name: nameOff },
   css: LIGHT + `.rw .rowactions{opacity:0;justify-content:flex-end}.rw tr[data-id]:hover .rowactions,.rw tr.selected .rowactions,.rw .rowactions:focus-within{opacity:1}` },
  E: { name: '有効・無効をスイッチの形にし、「実行」は軽くする', w: { check: 46, state: 54, folder: 150 }, grow: { name: 3, source: 5, file: 2, folder: 1 }, cell: { state: sw }, css: LIGHT + SW },
  // 方向の違う 2 案
  F: { name: '（方向が違う）入力と出力を 1 つの流れ「入力 → 出力」で読ませる', w: { check: 46, source: 420, action: 160 }, grow: { name: 2, source: 6 }, hide: ['state', 'file', 'folder'], heads: { source: '入力 → 出力' },
   cell: { name: nameOff, action: acts('実行'), source: (j, c) => `<div class="rw-flow"><div>${src(j)}${postCellLine(j)}</div><span class="rw-arw" aria-hidden="true">→</span><div><div class="primarytext"><i class="src-tag">${E(fmt(j))}</i>${E(j.output_file)}</div>${outDir(j, c.commonOut).replace('>共通<', '>共通の出力先<')}</div></div>` },
   css: LIGHT + `.rw .rw-flow{display:grid;grid-template-columns:minmax(0,1fr) 22px minmax(0,1fr);align-items:center;gap:8px}.rw .rw-flow>div{min-width:0}.rw .rw-arw{color:#7fa3ad;font-size:16px;font-weight:700;text-align:center}.rw .rw-flow .output-link{font-size:11.5px;font-weight:600}` },
  G: { name: '（方向が違う）1 行を 1 段に詰め、場所などの細部は選んだ行にだけ出す', w: { check: 46, folder: 120, action: 150 }, grow: { name: 3, source: 4, file: 3, folder: 1 }, hide: ['state'], cell: { name: nameOff, action: acts('実行') },
   css: LIGHT + `.rw tr[data-id] td{padding-top:2px;padding-bottom:2px;height:34px}.rw tr[data-id]:not(.selected) :is(.subtext,.job-comment,.rp-metrics){display:none}.rw .rowactions button{height:26px}.rw .rp-plan+*:not(.rp-why){display:none}` },
 };
 let css;
 window.RW = {
  keys: Object.keys(V), name: k => V[k]?.name,
  use(k) {
   const v = V[k], box = document.querySelector('#jobs'); css?.remove(); box.classList.add('rw');
   css = document.createElement('style'); css.textContent = COMMON + v.css; document.head.append(css);
   COLUMNS.forEach(c => { c.w = v.w?.[c.key] ?? base.w[c.key]; const h = v.heads?.[c.key]; if (h) c.head = h; });
   Object.keys(COL_GROW).forEach(x => delete COL_GROW[x]); Object.assign(COL_GROW, v.grow);
   colVisible = () => base.vis().filter(x => !(v.hide || []).includes(x));
   cellHtml = cells(v.cell);
   const r = render; if (!RW.r) { RW.r = r; render = () => { RW.r(); RW.after() } }
   render();
  },
  after() {
   // 見出しの「共通」は、頭から省いて 1 行で出す（列の幅を取らない）。出力先の列が無い案では、出力ファイル（流れ）の見出しに出す
   colCommonPath = ''; applyColWidths();
   const c = commonOutputFolder(cfg.jobs), th = document.querySelector('#jobs-head th.col-folder') || document.querySelector('#jobs-head th.col-file') || document.querySelector('#jobs-head th.col-source');
   th.querySelector('.th-sub')?.remove();
   if (c) th.insertAdjacentHTML('beforeend', `<span class="th-sub" style="display:block;-webkit-line-clamp:unset;white-space:nowrap;overflow:hidden" data-pre="共通: " data-full="${E(c)}" title="${E(c)}">${E(c)}</span>`);
   document.querySelectorAll('#jobs-body tr[data-id]').forEach(tr => tr.classList.toggle('rw-dis', !cfg.jobs.find(j => j.id === tr.dataset.id).enabled));
   fit();
  },
 };
})();
