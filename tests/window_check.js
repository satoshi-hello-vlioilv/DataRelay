// 本物の WebView の窓の中で、画面の動きを確かめる台本。窓の自己診断（desktop/server/src/window.rs の play）が流し、
// 答え（window.dataRelayCheck）を tests/test_server.py の WindowTest が見る。中身の答えは、ほかの試験が HTTP で確かめるので、ここでは画面だけを見る。
// input は、試験が置く見本（受注明細.csv）の場所に差し替わる。
(async () => {
  const input = '@INPUT@';
  const folder = input.replace(/[\\/][^\\/]*$/, '');
  const checks = [];
  const ok = (name, pass, detail) => checks.push({ name, ok: !!pass, detail: detail === undefined ? '' : String(detail) });
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const json = (b) => ({ method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(b) });
  let r;
  try {
    let painted = '';
    for (let i = 0; i < 40 && painted !== '正常'; i++) { await sleep(250); painted = ($('#mon-state') || {}).textContent || ''; }
    ok('画面の監視欄が「正常」と出す', painted === '正常', painted);

    // 起動画面は、読み込みのあと走り切ってから外れる（監視欄より、少しあと）
    for (let i = 0; i < 40 && document.getElementById('boot'); i++) await sleep(250);
    ok('起動画面が下がって、画面から外れている', !document.getElementById('boot'));

    // Navigator の接続情報（1.99.0）: 新しい置き場では未登録なので、初めて開いたときに登録を聞く。
    // 画面から保存すると「登録済み」と描き、パスワードはどの答えにも出ない。確かめたら消して元に戻す
    let asked = false;
    for (let i = 0; i < 40 && !asked; i++) { await sleep(250); asked = !!(document.getElementById('login-dialog') || {}).open; }
    ok('初めて開いたとき、接続情報の登録を聞く', asked, asked ? 'ダイアログが開いた' : '開かなかった');
    document.getElementById('login-server').value = 'SELFTEST-SV';
    document.getElementById('login-user').value = '自己診断';
    document.getElementById('login-password').value = 'pw-selftest-秘密';
    document.getElementById('login-save').click();
    let card = '';
    for (let i = 0; i < 40 && card !== 'このサーバーに登録済み'; i++) { await sleep(250); card = (document.getElementById('login-state') || {}).textContent || ''; }
    r = await fetch('/api/login');
    const loginRaw = await r.text();
    const login = JSON.parse(loginRaw);
    ok('画面から保存すると、このサーバーに登録済みと描く', card === 'このサーバーに登録済み' && login.saved && login.user === '自己診断' && !document.getElementById('login-dialog').open, `${card} ${login.server} ${login.where}`);
    ok('パスワードは画面への答えに出ない', !loginRaw.includes('pw-selftest') && login.has_password === true, `${loginRaw.length}B`);
    await fetch('/api/login/delete', { method: 'POST' });
    // ほかの画面が先に保存していても、直した所だけを合わせて、両方の変更を残す（2.244.0〜。config-merge.js）
    {
      const read = async () => (await fetch('/api/config')).json();
      const send = (c) => fetch('/api/config', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(c) });
      const before = await read();
      const mk = (id) => ({ id, name: id, enabled: true, source: 'text', text_path: 'x.csv', output_folder: folder, output_format: 'csv', output_file: `${id}.csv`, schedules: [] });
      await send({ ...before, jobs: [...before.jobs, mk('selftest-a'), mk('selftest-b')] });
      await init();
      const other = await read();
      other.jobs.find((j) => j.id === 'selftest-a').comment = '相手';
      await send(other);
      cfg.jobs.find((j) => j.id === 'selftest-b').comment = '自分';
      const saved = await putConfig();
      const after = await read();
      const c = (id) => after.jobs.find((j) => j.id === id)?.comment;
      ok('同時に直しても、両方の変更が残る', saved.ok && c('selftest-a') === '相手' && c('selftest-b') === '自分' && !$('#clash-dialog').open, `${JSON.stringify(saved)} ${c('selftest-a')} ${c('selftest-b')}`);
      await send({ ...before, settings_revision: after.settings_revision });
      await init();
    }
    // 場所を選ぶ小窓: アドレスを打ち込んで決められる（2.262.0。並んでいる場所からしか選べず、Box の置き場などを指定できなかった）
    {
      const got = fetch('/api/pick-folder', json({ initial: '', what: '控えの置き場' })).then((x) => x.json());
      for (let i = 0; i < 40 && !($('.fpk #fpk-at') || {}).value; i++) await sleep(100);
      const press = async () => { $('.fpk .fpk-ok').click(); await sleep(50); };
      $('#fpk-at').value = folder; $('#fpk-at').dispatchEvent(new Event('input', { bubbles: true }));
      const label = $('.fpk .fpk-ok').textContent;
      await press();
      for (let i = 0; i < 40 && $('.fpk-ok') && $('.fpk-ok').textContent !== 'このフォルダーにする'; i++) await sleep(100);
      await press();
      const path = (await got).path;
      ok('アドレスを打ち込んで、場所を決められる', label === 'この場所を開く' && path === folder, `${label} ${path}`);
    }
    // ほかの PC から開くアドレスの案内: 窓の最初の画面に出て、畳める（2.262.0）
    {
      const band = $('.sv-guide'), text = band ? band.textContent : '';
      ($('.sv-guide-x') || { click() {} }).click();
      const chip = $('#sv-guide-chip');
      ok('ほかの PC から開くアドレスの案内が出て、畳める', /http:\/\/[^ ]+:\d+\//.test(text) && band.hidden && chip && !chip.hidden, text.slice(0, 90));
    }
    // データマップ（2.266.0）: 作った物の集計を読み、1 件ずつの四角か、まだ何も無いことの案内を出す
    document.querySelector('nav button[data-p="datamap"]').click();
    let map = '';
    for (let i = 0; i < 40 && !map; i++) { await sleep(150); map = document.querySelector('.dm-none') ? '案内' : document.querySelectorAll('.dm-it').length ? '地図' : ''; }
    ok('データマップが、作った物の地図か、まだ無いことの案内を出す', !!map && $('#page-name').textContent.trim() === 'データマップ', map || $('.dm').textContent.slice(0, 90));
    // 集計表: D&D を使わず、カラムの札を押すだけで表ができる（2.1.3。Windows の窓では D&D が届かず組めなかった）
    document.querySelector('nav button[data-p="viewer"]').click();
    setViewerTable({ name: '自己診断', headers: ['工程', '作業者', '数量'], rows: [['研削', '佐藤', '3'], ['研削', '鈴木', '5'], ['検査', '佐藤', '2']] }, '');
    applyViewerSearch(); refreshDesigner(); setViewerView('pivot');
    const quick = document.querySelectorAll('#pivot-empty:not([hidden]) .pv-quick button').length;
    document.querySelector('#pivot-field-list .pv-f[data-col="0"] .pv-r[data-role="rows"]').click();
    document.querySelector('#pivot-field-list .pv-f[data-col="1"] .pv-r[data-role="columns"]').click();
    document.querySelector('#pivot-field-list .pv-f[data-col="2"] .pv-r[data-role="values"]').click();
    const grand = [...document.querySelectorAll('#pivot-body tr.row-grand td')].map((td) => td.textContent).join(',');
    ok('集計表は札を押すだけで組める（行=工程・列=作業者・数量の合計）', quick > 0 && $('#pivot-measure').value === 'sum:2' && grand === '5,5,10' && !$('#analysis-pivot-result').hidden, `おすすめ ${quick} / 値 ${$('#pivot-measure').value} / 総計 ${grand}`);
    // 表示列・条件・日付のまとめ（2.2.0）: 帯の条件で絞った行から数え、日付の列を［年・月・日］で年月にまとめ、札の中で年へ切り替える
    setViewerTable({ name: '自己診断', headers: ['工程', '着手日時', '数量'], rows: [['研削', '2026-09-30 08:00', '3'], ['研削', '2026-10-01 09:00', '5'], ['検査', '2026-10-02 10:00', '2'], ['研削', '2027-01-05 07:00', '1']] }, '');
    applyViewerSearch(); refreshDesigner(); setViewerView('pivot');
    viewerSpec = { filters: [{ column: '工程', op: 'eq', value: '研削' }] }; viewerChanged('filters');
    const chips = document.querySelectorAll('#viewer-conds .vb-cond').length, hit = $('#viewer-filter-summary').textContent;
    document.querySelector('#pivot-field-list .pv-f[data-col="1"] .pv-d').click();
    document.querySelector('#pivot-date-pop [data-part="ym"]').click();
    const ymRows = [...document.querySelectorAll('#pivot-body tr th')].map((th) => th.textContent).join(',');
    const part = $('#pivot-rows .pv-part'); part.value = 'year'; part.dispatchEvent(new Event('change'));
    const yRows = [...document.querySelectorAll('#pivot-body tr th')].map((th) => th.textContent).join(',');
    setViewerView('list');
    const listHeads = [...document.querySelectorAll('#viewer-head th')].map((th) => th.textContent).join(',');
    ok('条件で絞った行から、日付の列を年月・年にまとめて数えられる（一覧にもまとめた列が出る）',
      chips === 1 && hit.startsWith('3') && ymRows === '2026-09,2026-10,2027-01,総計' && yRows === '2026,2027,総計' && listHeads.includes('着手日時（年月）') && listHeads.includes('着手日時（年）'),
      `条件 ${chips} / ${hit} / 年月 ${ymRows} / 年 ${yRows} / 一覧 ${listHeads}`);
    setViewerView('pivot');
    // ログ・診断（2.1.3）: 実行の記録と選んだ実行を描き、報告用の文を組める
    document.querySelector('nav button[data-p="logs"]').click();
    await loadLog();
    const runsShown = document.querySelectorAll('#log-runs .lg-run').length, sel = logRunSel();
    const report = sel ? logReportText(sel, { summary: true, env: true, issues: true }, logEnv()) : '';
    ok('ログ・診断は実行の記録を並べ、選んだ実行の報告用の文を組める', runsShown > 0 && !!sel && report.includes('■ 環境') && $('#log-run-title').textContent !== 'ログを読んでいます', `${runsShown}件 / ${$('#log-run-title').textContent} / ${report.length}字`);
    // 後処理（2.6.0）: 対象の編集のタブ「後処理」は入口（見本の無い新しい対象では、そのまま出すことと見本が無いことを言う）。
    // 編集は Power Query エディター: 見出しを押して列を選び、「変換」の札でピボット解除を足すと、Excel と同じ名前のステップが最後に足される
    openEditor(null);
    document.querySelector('.editor-tab[data-etab="post"]').click();
    let postNote = '';
    for (let i = 0; i < 40 && !postNote; i++) { await sleep(150); postNote = (postView && postView.no_sample) || ''; }
    const postOff = !!document.querySelector('#post-pane .post-state.off') && !!document.querySelector('#post-pane #post-open') && collectJob().post.enabled === false;
    $('#editor').close();
    mqOpen({ id: '', name: '自己診断の変換', description: '', code: 'let\n    ソース = #table({"品番", "4月", "5月"}, {{"A", 1, 2}, {"B", 3, null}})\nin\n    ソース', output: '' });
    for (let i = 0; i < 40 && !(mqView && mqView.ok); i++) await sleep(150);
    mqPickCol(0, {});
    const ribbonOn = !document.querySelector('#mqx-ribbon [data-op="unpivot"]').disabled;
    await mqOp('unpivot-other');
    const mqCols = ((mqView || {}).columns || []).map((c) => c.name).join(','), mqStep = (mqView || {}).step;
    ok('後処理の入口と、Power Query エディターの「変換」の札（列を選んでピボット解除を足す）',
      postOff && postNote.includes('一度実行すると') && ribbonOn && mqStep === 'ピボット解除された列' && mqCols === '品番,属性,値' && mqView.row_count === 3 && mqEditing.code.includes('Table.UnpivotOtherColumns(ソース, {"品番"}'),
      `入口 ${postOff} / ${postNote} / 札 ${ribbonOn} / ${mqStep} / ${mqCols} / ${mqView && mqView.row_count}行`);
    await mqClose(false);
    // 繰り返し列の展開（2.7.0）: 列名から「品名・数量 × 2回」を見つけ、見本を出し、「行に展開」でステップを足す（空の回は行にしない）
    mqOpen({ id: '', name: '自己診断の繰り返し', description: '', code: 'let\n    ソース = #table({"伝票", "品名1", "数量1", "品名2", "数量2", "合計"}, {{"A", "りんご", "1", "みかん", "2", "3"}, {"B", "なし", "5", null, null, "5"}})\nin\n    ソース', output: '' });
    for (let i = 0; i < 40 && !(mqView && mqView.ok); i++) await sleep(150);
    await mqOp('repeat');
    for (let i = 0; i < 60 && !(mqRep && !mqRep.busy && mqRep.after); i++) await sleep(150);
    const repFound = mqRep && mqRep.step ? `${mqRep.step.names.join('・')} × ${mqRep.step.groups.length}` : '';
    const repShown = !!document.querySelector('#mq-rep-body .mrp-strip') && !!document.querySelector('#mq-rep-body .mrp-tbl') && !$('#mq-rep-ok').disabled;
    $('#mq-rep-ok').click();
    for (let i = 0; i < 60 && !(mqView && mqView.step === '展開された繰り返し列'); i++) await sleep(150);
    const repCols = ((mqView || {}).columns || []).map((c) => c.name).join(',');
    ok('繰り返し列の展開（列名から見つけて、見本を見て、行に展開する）',
      repFound === '品名・数量 × 2' && repShown && !$('#mq-rep-dialog').open && repCols === '伝票,番号,品名,数量,合計' && mqView.row_count === 3,
      `${repFound} / 見本 ${repShown} / ${mqView && mqView.step} / ${repCols} / ${mqView && mqView.row_count}行`);
    await mqClose(false);
    // フォルダーの一覧（2.227.0）: 種類を選んで場所を入れると、形式と名前が先に入り、中の一覧が出る（見本のフォルダーを読む。相対の名前だと、同じ名前のアプリ自身の置き場に当たることがある）
    openEditor(null);
    document.querySelector('.src-btn[data-src="folder"]').click();
    const fdFirst = document.querySelector('.src-pane[data-src="folder"]').classList.contains('is-first');
    $('#m-folder-path').value = input.replace(/[\\/][^\\/]*$/, '');
    $('#m-folder-path').dispatchEvent(new Event('change'));
    const fdSeen = () => [...document.querySelectorAll('#m-folder-peek tbody tr')].map((x) => x.cells[0].textContent);
    for (let i = 0; i < 60 && !fdSeen().length; i++) await sleep(150);
    const fdAll = fdSeen();
    document.querySelector('#m-folder-conds [data-k="pattern"]').click();
    const fdIn = document.querySelector('#m-folder-edit input');
    fdIn.value = '受注*.csv';
    fdIn.dispatchEvent(new Event('input'));
    document.querySelector('#m-folder-include [data-v="file"]').click();
    for (let i = 0; i < 60 && !(folderPeek && folderPeek.ok && fdSeen().length && fdSeen().every((x) => x.startsWith('受注'))); i++) await sleep(150);
    const fdJob = collectJob(), fdFiles = fdSeen();
    $('#editor').close();
    ok('フォルダーの一覧（場所を入れると中が出る・名前で絞れる・新しい対象は SQLite3 で名前も入る）',
      fdFirst && fdAll[0] === '見本' && fdAll.includes('受注明細.csv') && fdFiles.join() === '受注明細.csv' && fdJob.source === 'folder' && fdJob.folder.include === 'file' && fdJob.folder.pattern.join() === '受注*.csv'
        && fdJob.output_format === 'sqlite3' && fdJob.output_file === '見本の一覧.sqlite3' && fdJob.name === '見本の一覧' && fdJob.table === 'DATA',
      `${fdFirst} / ${fdAll.slice(0, 4).join(',')}（${fdAll.length}行） / ${fdFiles.join(',')} / ${fdJob.output_file}・${fdJob.name}・${fdJob.table} ${folderPeek && folderPeek.error || ''}`);
    document.querySelector('nav button[data-p="jobs"]').click();

    // 画面の器（2.263.0）: 左の列で画面を選ぶと、上の帯の名前も替わる。待っているあいだは、次に自動で動く物を帯に出す
    const pageName = () => $('#page-name').textContent.trim();
    document.querySelector('nav button[data-p="calendar"]').click();
    const nameCal = pageName();
    document.querySelector('nav button[data-p="jobs"]').click();
    const railBox = document.querySelector('.appbar nav').getBoundingClientRect(), mainBox = document.querySelector('main').getBoundingClientRect();
    const keepCfg = cfg, keepFresh = freshInfo, at = new Date(Date.now() + 3600e3).toISOString();
    cfg = { ...keepCfg, jobs: [{ id: 'later', name: '後の対象' }, { id: 'soon', name: '次の対象' }, { id: 'off', name: '止めた対象', enabled: false }] };
    freshInfo = { later: { next_run: new Date(Date.now() + 7200e3).toISOString() }, soon: { next_run: at }, off: { next_run: new Date().toISOString() } };
    const upText = nextUpHtml();
    cfg = keepCfg; freshInfo = keepFresh;
    ok('画面の器（左の列で画面を選ぶと上の帯の名前が替わる・次に動く物が分かる・左の列と中身が重ならない）',
      nameCal === 'カレンダー' && pageName() === '対象ファイル' && railBox.right <= mainBox.left + 1 && upText.includes('次の対象') && !upText.includes('止めた対象'),
      `${nameCal} → ${pageName()} / 列の右 ${Math.round(railBox.right)}・中身の左 ${Math.round(mainBox.left)} / ${upText}`);
    // 仕様書（2.263.0）: 字下げで始まる箇条書きがあっても、本文を組み立てられる
    const md = mdRender('# 見出し\n\n  - 字下げの項目\n    - 中の項目\n- 外の項目').html;
    ok('仕様書は、字下げで始まる箇条書きでも読める', ['字下げの項目', '中の項目', '外の項目'].every((x) => md.includes(x)) && (md.match(/<li/g) || []).length === 3, md.slice(0, 200));

    // 上部（2.9.0）: タブは帯の中。絞り込みは小窓にまとめ、いまの条件をボタンに要約する。選ぶと道具の段が選んだ物の操作に替わる
    const navInBar = !!document.querySelector('.appbar nav button[data-p="jobs"].on');
    $('#filter-open').click();
    await sleep(50);
    const popOpen = !$('#filter-pop').hidden && document.activeElement === $('#search');
    $('#filter-schedule').value = 'manual';
    $('#filter-schedule').dispatchEvent(new Event('change'));
    const sumSet = $('#filter-summary').textContent, marked = $('#filter-open').classList.contains('is-set');
    $('#filter-reset').click();
    const sumReset = $('#filter-summary').textContent;
    document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
    const popClosed = $('#filter-pop').hidden;
    const jobRows = document.querySelectorAll('#jobs-body tr[data-id]').length;
    setAllSelected(true);
    const selShown = !document.querySelector('.jb-sel').hidden && document.querySelector('.jb-idle').hidden && $('#sel-count').textContent === String(jobRows);
    setAllSelected(false);
    const selBack = document.querySelector('.jb-sel').hidden && !document.querySelector('.jb-idle').hidden;
    ok('上部: タブは帯の中・絞り込みは小窓で要約をボタンに出し、選ぶと道具の段が選んだ物の操作に替わる',
      navInBar && popOpen && sumSet.startsWith('手動のみ') && marked && sumReset === '実行の状態ごと' && popClosed && (jobRows === 0 || selShown) && selBack,
      `帯 ${navInBar} / 小窓 ${popOpen} / ${sumSet} → ${sumReset} / 閉じる ${popClosed} / 選択 ${jobRows}件 ${selShown} → ${selBack}`);

    // 状態の区切り（2.236.0）: 件数の切り替え・一覧の区切り・帯の知らせは同じ判定から作る。見本を画面だけに置き、終わったら戻す（保存はしない）
    const keep = [cfg.jobs, freshInfo, scheduleInfo, freshReady];
    const mk = (id, state, extra) => ({ id, name: id, enabled: state !== 'off', source: 'text', text_path: 'C:\\in\\無い.csv', output_format: 'csv', output_file: id + '.csv', schedules: [], ...extra });
    const marks = { d1: 'never', d2: 'failed', d3: 'ok', d4: 'failed', d5: 'off', d6: 'held' };
    cfg.jobs = Object.entries(marks).map(([id, st]) => mk(id, st));
    freshInfo = Object.fromEntries(Object.entries(marks).filter(([, st]) => st !== 'off').map(([id, state]) => [id, { id, state }]));
    scheduleInfo = { d2: { last_run: '2026-01-01T00:00:00', last_status: 'failed', last_detail: 'テキストファイルが見つかりません: C:\\in\\無い.csv' } };
    scheduleInfo.d4 = scheduleInfo.d2;
    freshReady = true;
    render();
    const secText = [...document.querySelectorAll('#jobs-body tr.sec-head .sec-bar > b')].map((x) => x.textContent).join('/');
    const order = [...document.querySelectorAll('#jobs-body tr[data-id]')].map((x) => x.dataset.id).join('');
    const tabText = $('#job-tabs').textContent.replace(/\s+/g, '');
    const fix = !!document.querySelector('#jobs-body [data-sec-act="input"]'), file = document.querySelector('.sec-file')?.textContent;
    document.querySelector('#job-tabs [data-view="failed"]').click();
    const only = document.querySelectorAll('#jobs-body tr[data-id]').length;
    document.querySelector('#job-tabs [data-view=""]').click();
    [cfg.jobs, freshInfo, scheduleInfo, freshReady] = keep;
    render();
    ok('対象ファイル: 状態で区切り、失敗は原因でまとめて直す操作を出し、件数を押すとその状態だけになる',
      secText === '失敗 2件/未反映 1件/未実行 1件/成功 1件/無効 1件' && order === 'd2d4d6d1d3d5' && tabText === 'すべて6失敗2未反映1未実行1成功1無効1' && fix && file === '無い.csv' && only === 2,
      `${secText} / ${order} / ${tabText} / 直す ${fix} ${file} / 失敗だけ ${only}件`);

    // 読取マスタの区切り（2.8.0）: 新規 → 区切り → 見本から列を作る → 名前を入れると自動で保存。一覧は1件1行で、種類で絞れる
    document.querySelector('nav button[data-group="masters"]').click();
    document.querySelector('button[data-p="layouts"]:not([data-group])').click();
    for (let i = 0; i < 40 && !layoutMeta.delimiters.length; i++) await sleep(150);
    $('#lay-add').click();
    await sleep(100);
    document.querySelector('#lay-mode button[data-mode="delimited"]').click();
    $('#lay-header-row').checked = true;
    $('#lay-sample').value = input;
    await laySniff();
    const layCols = [...document.querySelectorAll('#lay-cols .lay-name')].map((x) => x.value).join(',');
    const laySmp = document.querySelector('#lay-cols .lay-col:nth-child(3) .lay-smp')?.textContent;
    $('#lay-name').value = '自己診断の区切り';
    $('#lay-name').dispatchEvent(new Event('input'));
    for (let i = 0; i < 60 && !/保存しました/.test($('#lay-autosave').textContent); i++) await sleep(150);
    const laySaved = (await (await fetch('/api/text-layouts')).json()).items.find((x) => x.name === '自己診断の区切り');
    // 種類の札は、道具の段の［絞り込み］の小窓の中（2.10.0）。絞ると要約と件数が道具の段に出る
    document.querySelector('#layouts [data-filter-btn]').click();
    await sleep(50);
    const kindPop = !$('#lay-pop').hidden && document.activeElement === $('#lay-search');
    document.querySelector('#lay-pop .ml-chips button[data-k="delimited"]').click();
    const kindSum = document.querySelector('#layouts [data-filter-summary]').textContent, kindCount = document.querySelector('#layouts .ml-count').textContent;
    const layRows = [...document.querySelectorAll('#lay-list .ml-row')].map((x) => x.querySelector('.ml-name').textContent);
    ok('読取マスタの区切り（見本から列を作り、自動で保存し、一覧で区切りに絞れる）',
      layCols === '受注番号,受注日,得意先名,品名,数量,備考' && laySmp === '東和工業, 第二工場' && laySaved && laySaved.mode === 'delimited' &&
      laySaved.shape === '6列 / カンマ区切り' && layRows.includes('自己診断の区切り') && document.querySelectorAll('#lay-list .ml-row.ml-fx').length === 0 &&
      kindPop && kindSum === '区切り' && kindCount.startsWith(`${layRows.length} / `),
      `${layCols} / ${laySmp} / ${$('#lay-autosave').textContent} / ${laySaved && laySaved.shape} / 区切り ${layRows.length}件 / 小窓 ${kindPop} ${kindSum} ${kindCount}`);
    if (laySaved) await fetch('/api/text-layouts/' + encodeURIComponent(laySaved.id), { method: 'DELETE' });
    document.querySelector('#lay-pop .ml-chips button[data-k=""]').click();
    closeJobPops();
    document.querySelector('nav button[data-p="jobs"]').click();
    // 手元の対象を 1 件、一覧の「実行」から流す
    const lay = await (await fetch('/api/text-layouts', json({ name: '実行の試験', mode: 'delimited', delimiter: 'comma', header_row: true, encoding: 'utf-8', columns: [{ name: '番号', field: 1 }] }))).json();
    const conf = await (await fetch('/api/config')).json();
    conf.jobs.push({ id: 'selftest-run', name: '実行の試験', enabled: true, source: 'text', text_path: input, layout_id: lay.layout.id, output_folder: folder, output_format: 'csv', output_file: '出力.csv', naming_mode: 'fixed', schedules: [] });
    r = await fetch('/api/config', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(conf) });
    await init();
    document.querySelector('#jobs-body tr[data-id="selftest-run"] .run-one').click();
    const row = () => (document.querySelector('#jobs-body tr[data-id="selftest-run"]') || {}).textContent || '';
    let last = {};
    for (let i = 0; i < 300 && !(last.step === 'complete' || last.step === 'error'); i++) { await sleep(100); last = await (await fetch('/api/status')).json(); }
    for (let i = 0; i < 60 && !row().includes('✓'); i++) await sleep(150);
    ok('一覧の「実行」で流れ、終わると行に ✓ が出る', r.status === 200 && last.step === 'complete' && row().includes('✓'), `${r.status} ${last.step} ${last.last_result} / ${row().replace(/\s+/g, ' ').slice(0, 120)}`);
  } catch (e) {
    ok('例外', false, `${e} ${(e && e.stack) || ''}`);
  }
  window.dataRelayCheck = checks;
})();
