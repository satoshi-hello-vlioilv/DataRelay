// 本物の WebView の中から、窓・中身・画面のつながりを確かめる（DATARELAY_SELFTEST のときだけ流す。CI の自己診断）。
// 結果は /__desktop/selftest へ送り、窓がファイルに書いて終わる。
(async () => {
  const checks = [];
  const t0 = performance.now();
  const ok = (name, pass, detail) => checks.push({ name, ok: !!pass, detail: detail === undefined ? '' : String(detail) });
  const by = (r) => r.headers.get('X-DR-By');
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const json = (b) => ({ method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(b) });
  let r0;
  try {
    const info = await (await fetch('/__desktop/info')).json();
    const program = info.info.program;
    if (info.mode === 'release-restart' && !info.relaunched) {
      // 開き直しの型: 画面の「開き直して新しい版にする」と同じ道（窓が後始末を頼み、新しい自分を --after-pid 付きで起こして終わる）。
      // 開き直した窓（relaunched）は、下の release の型の確かめを流す
      const r1 = await fetch('/api/restart-app', { method: 'POST' });
      const a = await r1.json();
      await fetch('/__desktop/note', json({ restart: r1.status, answer: a }));
      return;
    }
    if (info.mode === 'release' || info.mode === 'release-restart') {
      // 配布の型（1.98.0）: 外の試験が置き場を作り、入口（置き場の DataRelay.exe）から写した／写しを配る版へそろえたあとに流れる。
      // 写しの中身・データの基準・各PCの名乗りが、配布の決まりどおりかを確かめる（外の試験は版とファイルを確かめる）
      const mon = await (await fetch('/api/desktop-status')).json();
      ok('配布の置き場から写したアプリとして動く（アプリ監視）', mon.place === 'installed', `place=${mon.place} exe=${mon.exe} 入れ替え=${mon.release_note || 'なし'}`);
      const wantMon = '正常';
      let painted = '';
      for (let i = 0; i < 40 && painted !== wantMon; i++) { await sleep(250); painted = (document.getElementById('mon-state') || {}).textContent || ''; }
      ok(`画面の監視欄が「${wantMon}」と出す`, painted === wantMon, painted);
      const st = await (await fetch('/api/release/status')).json();
      ok('配る版と同じ版で動く', st.release && st.local === st.release.version && st.pending === false, `手元 ${st.local} ／ 配る版 ${st.release && st.release.version}`);
      ok('置き場は入れた元（config\\install.json）から知る', st.installed && st.dirSource === 'install' && st.reachable, `${st.dirSource} ${st.dir} ${st.why || ''}`);
      // 2.3.0: 写したPCは共有のユーザーのフォルダー（<置き場>\\users\\<ログオン名>）にデータを持ち、中身は置き場の既定の設定から入る。
      // ログオン名が分からないときだけ、これまでどおり手元（写しの data）
      const sep = st.appRoot.includes('\\') ? '\\' : '/';
      const ud = await (await fetch('/api/users-root')).json();
      const wantUser = !!ud.name;
      ok('データの基準は共有のユーザーのフォルダー（ログオン名が分からなければ写しの data）',
         wantUser ? (st.dataRootSource === 'user' && st.dataRoot === ud.mine) : (st.dataRootSource === 'pc' && st.dataRoot === st.appRoot + sep + 'data'),
         `${st.dataRootSource} ${st.dataRoot} ／ ログオン名 ${ud.name || '(なし)'}`);
      // 置き場の既定の取り込み（起動の 15 秒後の巡回）が済むのを、状態で待つ: 対象が入り、かつ巡回が動いていない（offer の busy が無い）。
      // 取り込みの前に確かめると、RNE がまだ手元に無く相対パスが置き場へ解決され、「答えた」印も無く 3 択が出てしまう
      let got = null, offer = null;
      for (let i = 0; i < 240; i++) {
        got = await (await fetch('/api/config')).json();
        offer = await (await fetch('/api/defaults/offer')).json();
        if ((got.jobs || []).length && !offer.busy) break;
        await sleep(500);
      }
      r0 = await fetch('/api/path-convert', json({ value: '.\\rne\\SIKAODRNOW.RNE', mode: 'absolute' }));
      const conv = await r0.json();
      offer = await (await fetch('/api/defaults/offer')).json();
      ok('相対パスで置き場に無い物はデータの基準から', typeof conv.resolved === 'string' && conv.resolved.toLowerCase().startsWith(st.dataRoot.toLowerCase()), `${conv.resolved}`);
      ok('置き場の既定の設定から、対象が手元に入った（聞かずに）', (got.jobs || []).length === 6, `${(got.jobs || []).map((j) => j.name).join('・')}`);
      ok('入れた既定は、もう聞かない', offer.show === false, JSON.stringify({ show: offer.show, kind: offer.kind }));
      await fetch('/api/release/check', { method: 'POST' });
      const st2 = await (await fetch('/api/release/status')).json();
      const me = (st2.fleet || []).find((f) => f.version === st.local);
      ok('このPCが置き場へ版を名乗る（各PCの版）', !!me && me.place === 'installed' && me.outdated === false, me ? `${me.pc} ${me.version} ${me.place}` : JSON.stringify(st2.fleet));
      const brief = await (await fetch('/api/release/brief')).json();
      ok('上の帯の答え（新しい版なし・開き直してよい）', brief.place === 'installed' && brief.pending === false && brief.restartBlock === '', JSON.stringify({ pending: brief.pending, block: brief.restartBlock }));
      await fetch('/__desktop/note', json({ version: st.local, release_note: mon.release_note || '', dataRoot: st.dataRoot }));
      await fetch('/__desktop/selftest', json({ ok: checks.every((c) => c.ok), checks }));
      return;
    }
    if (info.mode === 'close') {
      // 閉じるだけの型: 常駐の理由が無いまま × を押す → 窓も中身も終わるはず（外の試験が終わり方を確かめる）
      const reason = (await (await fetch('/api/residency')).json()).reason;
      await fetch('/__desktop/note', json({ reason }));
      await fetch('/__desktop/close', { method: 'POST' });
      return;
    }

    let r = await fetch('/');
    const html = await r.text();
    ok('画面のひな形（/）は Rust が返す', r.status === 200 && by(r) === 'shell' && html.includes('DataRelay'), `${r.status} ${by(r)} ${html.length}B`);
    // アプリ監視: 窓が自分の様子を答え、画面の監視欄がそれを出す
    r = await fetch('/api/desktop-status');
    const mon = await r.json();
    ok('窓が自分の様子を答える（アプリ監視）', by(r) === 'shell' && mon.version === info.info.version && mon.pid > 0 && !!mon.started, `${by(r)} 版${mon.version} pid=${mon.pid} 起動=${mon.started}`);
    ok('exe の置き場が分かる（アプリ監視）', ['local', 'beside', 'env', 'installed'].includes(mon.place) && typeof mon.exe === 'string' && mon.exe.length > 0, `place=${mon.place} updated_from=${mon.updated_from || ''} exe=${mon.exe}`);
    let painted = '';
    for (let i = 0; i < 40 && painted !== '正常'; i++) { await sleep(250); painted = (document.getElementById('mon-state') || {}).textContent || ''; }
    const monPid = (document.getElementById('mon-pid') || {}).textContent, monVer = (document.getElementById('mon-version') || {}).textContent;
    ok('画面の監視欄が「正常」と出す', painted === '正常' && monPid === String(mon.pid) && monVer === mon.version, `${painted} pid=${monPid} 版${monVer}`);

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
    for (let i = 0; i < 40 && card !== 'このPCに登録済み'; i++) { await sleep(250); card = (document.getElementById('login-state') || {}).textContent || ''; }
    r = await fetch('/api/login');
    const loginRaw = await r.text();
    const login = JSON.parse(loginRaw);
    ok('画面から保存すると、このPCに登録済みと描く', card === 'このPCに登録済み' && login.saved && login.user === '自己診断' && !document.getElementById('login-dialog').open, `${card} ${login.server} ${login.where}`);
    ok('パスワードは画面への答えに出ない', !loginRaw.includes('pw-selftest') && login.has_password === true, `${loginRaw.length}B`);
    await fetch('/api/login/delete', { method: 'POST' });
    // 更新の休止の印（1.99.0）: 作る途中の木では出さない
    ok('作る途中の木では「更新 休止中」の印を出さない', (document.getElementById('update-badge') || {}).hidden === true, String((document.getElementById('update-badge') || {}).hidden));

    // 起動アイコン（1.99.2）: 窓が exe の場所を渡す。作る途中の木では作らず、理由を答える（本物のデスクトップを汚さない）
    r = await fetch('/api/shortcut');
    const sc = await r.json();
    ok('起動アイコンの状態を答える（作る途中の木では作らない）', r.status === 200 && sc.available === false && /作る途中/.test(sc.why || ''), `${sc.place} ${sc.why}`);
    r = await fetch('/api/shortcut/make', json({ where: ['desktop'] }));
    ok('作る途中の木では、頼まれても作らない', r.status === 400, r.status);

    // 配布と更新（1.98.0）: 作る途中の木では置き場＝アプリのフォルダー。配る版は無く、名乗らない
    r = await fetch('/api/release/status');
    const rel = await r.json();
    ok('配布と更新の状態を答える', r.status === 200 && rel.ok && rel.place === 'dev' && rel.dirSource === 'app' && rel.pending === false, `${r.status} place=${rel.place} dir=${rel.dirSource} reachable=${rel.reachable}`);
    ok('相対パスの基準（データの基準）は、作る途中ではアプリのフォルダー', rel.dataRoot === rel.appRoot && rel.dataRootSource !== 'install', `${rel.dataRootSource} ${rel.dataRoot}`);

    r = await fetch('/static/app.js');
    ok('静的ファイルは Rust が返す', r.status === 200 && by(r) === 'shell', `${r.status} ${by(r)}`);

    // 設定の読み出し
    r = await fetch('/api/config');
    const conf = await r.json();
    const plans = (conf.jobs || []).every((j) => Array.isArray(j.output_plan) && typeof j.output_is_variable === 'boolean');
    ok('画面の API（設定の読み出し）は中身が答える', r.status === 200 && by(r) === 'core' && Array.isArray(conf.jobs) && plans && conf.settings && conf.setting_defaults && typeof conf.settings_revision === 'number' && Array.isArray(conf.text_layouts), `${r.status} ${by(r)} 対象${(conf.jobs || []).length}件 版${conf.settings_revision}`);
    // 設定の保存（2.22.0〜 Rust の中身）。読んだ設定をそのまま送り返すと保存でき、版が1つ進む。古い版のままなら断る
    r = await fetch('/api/config', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(conf) });
    const sv = await r.json();
    const r2 = await fetch('/api/config', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(conf) });
    ok('画面の API（設定の保存）は中身が答える（古い版は断る）', r.status === 200 && by(r) === 'core' && sv.ok && sv.settings_revision === conf.settings_revision + 1 && r2.status === 409 && by(r2) === 'core', `${r.status} ${by(r)} 版${conf.settings_revision}→${sv.settings_revision} / 古い版 ${r2.status}`);
    // ほかの画面が先に保存していても、直した所だけを合わせて、両方の変更を残す（2.244.0〜。config-merge.js）
    {
      const read = async () => (await fetch('/api/config')).json();
      const send = (c) => fetch('/api/config', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(c) });
      const before = await read();
      const mk = (id) => ({ id, name: id, enabled: true, source: 'text', text_path: 'x.csv', output_folder: '<PC>/selftest', output_format: 'csv', output_file: `${id}.csv`, schedules: [] });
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
    // 画面からの書き込み（2.23.0〜 Rust の中身）。どれも元へ戻す（列の並びは今のまま保存し直す・止めたら戻す・作ったマスタは消す）
    const post = (path, body) => fetch(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
    r = await post('/api/settings/columns', { layout: (conf.settings && conf.settings.column_layout) || {} });
    const col = await r.json();
    ok('画面の API（一覧の列の並びの保存）は中身が答える', r.status === 200 && by(r) === 'core' && col.ok && Array.isArray(col.column_layout.order), `${r.status} ${by(r)}`);
    r = await post('/api/schedule-pause', { paused: true });
    const ps = await r.json();
    let w2 = await post('/api/schedule-pause', { paused: false });
    const pr = await w2.json();
    ok('画面の API（自動実行の一時停止と再開）は中身が答える', r.status === 200 && by(r) === 'core' && ps.pause.paused === true && w2.status === 200 && by(w2) === 'core' && pr.pause.paused === false, `${r.status} ${by(r)} 止める=${ps.pause && ps.pause.paused} / 戻す=${pr.pause && pr.pause.paused}`);
    r = await post('/api/text-layouts', { name: '自己診断の仮', columns: [{ name: 'a', start: 1, length: 3 }] });
    const nl = await r.json();
    w2 = await fetch('/api/text-layouts/' + encodeURIComponent((nl.layout && nl.layout.id) || 'x'), { method: 'DELETE' });
    const dl0 = await w2.json();
    ok('画面の API（読取マスタの保存と削除）は中身が答える', r.status === 200 && by(r) === 'core' && nl.ok && nl.layout.shape === '1列 / 3バイト' && w2.status === 200 && by(w2) === 'core' && dl0.ok, `${r.status} ${by(r)} ${nl.layout && nl.layout.shape} / 削除 ${w2.status} ${by(w2)}`);
    r = await post('/api/join-recipes', { name: '自己診断の仮', sources: [{ path: 'a.csv' }, { path: 'b.csv' }], joins: [{ keys: [{ left: 'k', right: 'k' }] }] });
    const nr = await r.json();
    w2 = await fetch('/api/join-recipes/' + encodeURIComponent((nr.recipe && nr.recipe.id) || 'x'), { method: 'DELETE' });
    const dr = await w2.json();
    const r3 = await fetch('/api/m-queries/' + encodeURIComponent('自己診断の無いクエリ'), { method: 'DELETE' });
    const dq = await r3.json();
    ok('画面の API（結合マスタの保存と削除・クエリの削除）は中身が答える', r.status === 200 && by(r) === 'core' && nr.ok && w2.status === 200 && by(w2) === 'core' && dr.ok && r3.status === 200 && by(r3) === 'core' && dq.ok === false, `${r.status} ${by(r)} / 削除 ${w2.status} ${by(w2)} / クエリ ${r3.status} ${by(r3)}`);
    // ファイル名の試し表示・実施記録の削除（2.24.0〜 Rust の中身）。記録の無い日を消すので、何も消えない
    r = await post('/api/preview-filename', { pattern: '日次_{now:YYYYMMDD}', format: 'csv' });
    const pf = await r.json();
    w2 = await post('/api/run-history/delete', { date: '1999-01-01' });
    const rh = await w2.json();
    ok('画面の API（ファイル名の試し表示・実施記録の削除）は中身が答える', r.status === 200 && by(r) === 'core' && /^日次_\d{8}\.csv$/.test(pf.filename) && pf.is_variable && pf.segments.length === 3 && w2.status === 200 && by(w2) === 'core' && rh.ok && rh.removed === 0, `${r.status} ${by(r)} ${pf.filename} / 削除 ${w2.status} ${by(w2)} ${rh.removed}件`);
    // テキストの読み取り（2.26.0〜 Rust の中身）。アプリに入っている説明書き（config\\README.md）を下読みする
    r = await post('/api/text-preview', { path: '.\\config\\README.md', layout: { encoding: 'utf-8', unit: 'char', columns: [{ name: '名前', start: 1, length: 5 }] }, lines: 3 });
    const tp = await r.json();
    w2 = await post('/api/text-sniff', { path: '.\\config\\README.md', layout: { encoding: 'utf-8' } });
    const ts = await w2.json();
    ok('画面の API（テキストの下読み・区切りの見当付け）は中身が答える', r.status === 200 && by(r) === 'core' && tp.ok && tp.rows.length >= 1 && tp.headers[0] === '名前' && w2.status === 200 && by(w2) === 'core' && ts.ok && ts.columns.length >= 1, `${r.status} ${by(r)} ${tp.rows && tp.rows.length}行 / 見当付け ${w2.status} ${by(w2)} ${ts.label}`);
    // 結合マスタの組み立ての助け（2.27.0〜 Rust の中身）。候補・材料の持ち主・写しの片づけ
    r = await fetch('/api/join-candidates');
    const jc = await r.json();
    w2 = await post('/api/join-order', { recipe: { sources: [{ path: 'a.csv' }, { path: 'b.csv' }] } });
    const jo = await w2.json();
    const r4 = await post('/api/join-cache/clear', {});
    const jk = await r4.json();
    ok('画面の API（結合の候補・材料の持ち主・写しの片づけ）は中身が答える', r.status === 200 && by(r) === 'core' && Array.isArray(jc.items) && jc.cache && w2.status === 200 && by(w2) === 'core' && jo.ok && jo.sources.length === 2 && jo.wait && r4.status === 200 && by(r4) === 'core' && jk.ok, `${r.status} ${by(r)} 候補${(jc.items || []).length} / 持ち主 ${w2.status} ${by(w2)} / 片づけ ${r4.status} ${by(r4)}`);
    // 結合の材料1つの見出し（2.30.0〜 Rust の中身）。見本にファイルが無いので、無いファイルと空の場所の断りを見る
    w2 = await post('/api/join-source', { path: '自己診断の無いファイル.csv' });
    const js = await w2.json();
    const r5 = await post('/api/join-source', { path: ' ' });
    ok('画面の API（結合の材料の見出し）は中身が答える', w2.status === 400 && by(w2) === 'core' && js.ok === false && String(js.error).startsWith('ファイルがありません') && r5.status === 400 && by(r5) === 'core', `${w2.status} ${by(w2)} ${js.error} / 空 ${r5.status} ${by(r5)}`);
    // 結合の下読みとキーの見当（2.31.0〜 Rust の中身）。見本にファイルが無いので、ファイルが1つの断りと、つなぎ目の番号の外を見る
    w2 = await post('/api/join-preview', { recipe: { sources: [{ path: '自己診断の無いファイル.csv' }] } });
    const jp = await w2.json();
    const r6 = await post('/api/join-keys', { recipe: { sources: [{ path: '自己診断の無いファイル.csv' }] } });
    const jk2 = await r6.json();
    ok('画面の API（結合の下読み・キーの見当）は中身が答える', w2.status === 400 && by(w2) === 'core' && jp.ok === false && String(jp.error).includes('2つ以上') && r6.status === 400 && by(r6) === 'core' && jk2.error === 'つなぎ目がありません', `${w2.status} ${by(w2)} ${jp.error} / キー ${r6.status} ${by(r6)} ${jk2.error}`);
    // マスタの取り込み（JSON）と集計表の書き出し（2.32.0〜 Rust の中身）。取り込みは印の違う物を断る（何も書かない）
    w2 = await fetch('/api/text-layouts/import', { method: 'POST', headers: { 'Content-Type': 'application/octet-stream' }, body: JSON.stringify({ kind: '自己診断' }) });
    const im = await w2.json();
    const r7 = await post('/api/data-viewer/export-pivot', { format: 'csv', name: '自己診断', matrix: [['用途', '件数'], ['缶材', 3]] });
    const saved3 = decodeURIComponent(r7.headers.get('X-DR-Saved') || '');
    ok('画面の API（マスタの取り込み・集計表の CSV）は Rust の中身が答え、CSV は窓が保存する', w2.status === 400 && by(w2) === 'core' && String(im.error).includes('持ち出しファイルではありません') && r7.status === 204 && by(r7) === 'core' && /\.csv$/.test(saved3), `${w2.status} ${by(w2)} ${im.error} / CSV ${r7.status} ${by(r7)} ${saved3}`);
    // データの新しさと場所の確かめ（2.33.0〜 Rust の中身）
    w2 = await fetch('/api/freshness');
    const fr = await w2.json();
    const r8 = await post('/api/path-check', { item: '自己診断' });
    ok('画面の API（データの新しさ・場所の確かめ）は中身が答える', w2.status === 200 && by(w2) === 'core' && Array.isArray(fr.items) && typeof fr.summary === 'string' && r8.status === 400 && by(r8) === 'core', `${w2.status} ${by(w2)} ${fr.summary} / 確かめ ${r8.status} ${by(r8)}`);
    // このPCでの場所（2.34.0〜 Rust の中身）
    w2 = await fetch('/api/machine-paths');
    const mp = await w2.json();
    ok('画面の API（このPCでの場所）は中身が答える', w2.status === 200 && by(w2) === 'core' && Array.isArray(mp.rows) && mp.rows.length === 7 && mp.fixed.length === 8 && !!mp.host, `${w2.status} ${by(w2)} ${mp.summary} / ${mp.host}`);
    // データビュワー（2.28.0〜 Rust の中身）。見本に対象が無いので、一覧と、無い対象の答えを見る
    r = await fetch('/api/data-viewer/jobs');
    const dv = await r.json();
    w2 = await fetch('/api/data-viewer/' + encodeURIComponent('自己診断の無い対象'));
    const dn = await w2.json();
    ok('画面の API（データビュワーの一覧・無い対象）は中身が答える', r.status === 200 && by(r) === 'core' && Array.isArray(dv.items) && w2.status === 404 && by(w2) === 'core' && dn.ok === false, `${r.status} ${by(r)} ${(dv.items || []).length}件 / 無い対象 ${w2.status} ${by(w2)}`);
    // 版を進めたので、画面にも読み直してもらう（古い版のままだと、画面の次の自動保存が断られて変更を落とす）
    if (typeof window.init === 'function') await window.init();
    r = await fetch('/api/text-layouts');
    const tl = await r.json();
    ok('画面の API（読取マスタの一覧）は中身が答える', r.status === 200 && by(r) === 'core' && tl.ok && Array.isArray(tl.items) && tl.encodings.length === 7 && tl.types.length === 6, `${r.status} ${by(r)} ${(tl.items || []).length}件`);
    r = await fetch('/api/join-recipes');
    const jr = await r.json();
    ok('画面の API（結合マスタの一覧）は中身が答える', r.status === 200 && by(r) === 'core' && jr.ok && Array.isArray(jr.items) && jr.max_sources === 8 && Array.isArray(jr.layouts), `${r.status} ${by(r)} ${(jr.items || []).length}件`);
    r = await fetch('/api/schedule-preview');
    const sp = await r.json();
    ok('画面の API（予定の一覧）は中身が答える', r.status === 200 && by(r) === 'core' && Array.isArray(sp.items) && sp.pause && typeof sp.pause.paused === 'boolean', `${r.status} ${by(r)} ${(sp.items || []).length}件`);
    r = await fetch('/api/calendar');
    const cal = await r.json();
    ok('画面の API（カレンダー）は中身が答える', r.status === 200 && by(r) === 'core' && cal.days_in_month >= 28 && Array.isArray(cal.scheduled) && Array.isArray(cal.executed), `${r.status} ${by(r)} ${cal.year}/${cal.month} 予定${(cal.scheduled || []).length}`);

    r = await fetch('/api/version');
    const ver = await r.json();
    ok('画面の API（版と更新履歴）は中身が答える', r.status === 200 && by(r) === 'core' && ver.version === info.info.shell_version && Array.isArray(ver.changelog) && ver.changelog.length > 100, `${r.status} ${by(r)} ${ver.version} ${ver.changelog && ver.changelog.length}版`);
    r = await fetch('/api/period-preview', json({ target: 'cond', range: 'from', unit: 'day', from_offset: -90, sample: '2026/1/1' }));
    const pv = await r.json();
    ok('画面の API（期間の試算）は中身が答える', r.status === 200 && by(r) === 'core' && pv.ok && pv.kind === 'cond' && /^\d{4}\/\d{1,2}\/\d{1,2}$/.test(pv.lvalue), `${r.status} ${by(r)} ${pv.summary}`);
    r = await fetch('/api/docs');
    const dl = await r.json();
    ok('画面の API（仕様書の一覧）は中身が答える', r.status === 200 && by(r) === 'core' && dl.ok && dl.docs.length >= 1 && dl.docs[0].available, `${r.status} ${by(r)} ${dl.docs && dl.docs.map((d) => d.path).join(',')}`);
    r = await fetch('/api/path-convert', json({ value: '.\\static', mode: 'absolute' }));
    const pc = await r.json();
    ok('画面の API（パスの変換）は中身が答える', r.status === 200 && by(r) === 'core' && /^(?:\/|[A-Za-z]:[\\/]|\\\\)/.test(pc.resolved || '') && /static$/.test(pc.resolved) && pc.where && pc.where.exists, `${r.status} ${by(r)} ${pc.resolved}`);
    r = await fetch('/api/login');
    const lg = await r.json();
    ok('画面の API（Navigator の接続情報）は中身が答える', r.status === 200 && by(r) === 'core' && lg.ok && typeof lg.saved === 'boolean' && typeof lg.where === 'string' && !('password' in lg), `${r.status} ${by(r)} ${lg.vault} saved=${lg.saved}`);
    r = await fetch('/api/log?limit=50&filter=all');
    const lgr = await r.json();
    ok('画面の API（記録の読み出し）は中身が答える', r.status === 200 && by(r) === 'core' && typeof lgr.text === 'string' && lgr.total > 0 && Array.isArray(lgr.filters) && lgr.filters.length === 3, `${r.status} ${by(r)} ${lgr.total}行 ${lgr.size_mb}MB`);

    r = await fetch('/api/rne-shape', json({ rne_path: `${program}/samples/rne/集計表形式サンプル.RNE` }));
    const shape = await r.json();
    ok('日本語のパスを渡す（集計表のRNEの形）', shape.ok && shape.crosstab && (shape.head || [])[0] === 'BOX番号', shape.summary);

    const big = 'あ'.repeat(350000); // UTF-8 で約1MB
    r = await fetch('/api/validate', json({ jobs: [{ name: '検査', comment: big }] }));
    ok('約1MBの日本語の本文を送る', r.status === 200, `${r.status}`);

    let t = performance.now();
    const many = await Promise.all(Array.from({ length: 40 }, () => fetch('/api/status').then((x) => x.json())));
    ok('同時に40本', many.every((x) => typeof x === 'object' && x !== null), `${Math.round(performance.now() - t)}ms`);

    t = performance.now();
    for (let i = 0; i < 20; i++) await (await fetch('/api/status')).json();
    const apiMs = (performance.now() - t) / 20;
    t = performance.now();
    for (let i = 0; i < 20; i++) await (await fetch('/static/app.css')).text();
    const staticMs = (performance.now() - t) / 20;
    ok('速さ（1回あたり）', apiMs < 200, `中身の API ${apiMs.toFixed(1)}ms / 窓の部品 ${staticMs.toFixed(1)}ms`);

    // ダウンロード: 中身が「保存してください」と答えたら、窓が保存ダイアログで受けて書く（画面は移動しない）
    r = await fetch('/api/bundle/export?parts=jobs,schedules,layouts,recipes');
    const saved = decodeURIComponent(r.headers.get('X-DR-Saved') || '');
    ok('ダウンロードを窓が保存する（ZIP・日本語の名前）', r.status === 204 && /\.zip$/.test(saved), `${r.status} ${saved}`);
    r = await fetch('/api/data-viewer/export-pivot', json({ format: 'xlsx', name: '集計', matrix: [['用途', '件数'], ['缶材', 3]] }));
    const saved2 = decodeURIComponent(r.headers.get('X-DR-Saved') || '');
    ok('集計結果の EXCEL も窓が保存する', r.status === 204 && /\.xlsx$/.test(saved2), `${r.status} ${saved2}`);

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
    // フォルダーの一覧（2.227.0）: 種類を選んで場所を入れると、形式と名前が先に入り、中の一覧が出る（アプリに入っている config を読む）
    openEditor(null);
    document.querySelector('.src-btn[data-src="folder"]').click();
    const fdFirst = document.querySelector('.src-pane[data-src="folder"]').classList.contains('is-first');
    $('#m-folder-path').value = '.\\config';
    $('#m-folder-path').dispatchEvent(new Event('change'));
    const fdSeen = () => [...document.querySelectorAll('#m-folder-peek tbody tr')].map((x) => x.cells[0].textContent);
    for (let i = 0; i < 60 && !fdSeen().length; i++) await sleep(150);
    const fdAll = fdSeen();
    document.querySelector('#m-folder-conds [data-k="pattern"]').click();
    const fdIn = document.querySelector('#m-folder-edit input');
    fdIn.value = 'README*.md';
    fdIn.dispatchEvent(new Event('input'));
    document.querySelector('#m-folder-include [data-v="file"]').click();
    for (let i = 0; i < 60 && !(folderPeek && folderPeek.ok && fdSeen().length && fdSeen().every((x) => x.startsWith('README'))); i++) await sleep(150);
    const fdJob = collectJob(), fdFiles = fdSeen();
    $('#editor').close();
    ok('フォルダーの一覧（場所を入れると中が出る・名前で絞れる・新しい対象は SQLite3 で名前も入る）',
      fdFirst && fdAll[0] === 'config' && fdAll.includes('README.md') && fdFiles.includes('README.md') && fdJob.source === 'folder' && fdJob.folder.include === 'file' && fdJob.folder.pattern.join() === 'README*.md'
        && fdJob.output_format === 'sqlite3' && fdJob.output_file === 'configの一覧.sqlite3' && fdJob.name === 'configの一覧' && fdJob.table === 'DATA',
      `${fdFirst} / ${fdAll.slice(0, 4).join(',')}（${fdAll.length}行） / ${fdFiles.join(',')} / ${fdJob.output_file}・${fdJob.name}・${fdJob.table} ${folderPeek && folderPeek.error || ''}`);
    document.querySelector('nav button[data-p="jobs"]').click();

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
      secText === '失敗 2件/未反映 1件/未実行 1件/正常 1件/無効 1件' && order === 'd2d4d6d1d3d5' && tabText === 'すべて6失敗2未反映1未実行1正常1無効1' && fix && file === '無い.csv' && only === 2,
      `${secText} / ${order} / ${tabText} / 直す ${fix} ${file} / 失敗だけ ${only}件`);

    // tkinter・os.startfile の置き換え（答えの形はいまと同じ {"path": ...}）
    // 設定のパスは相対（アプリフォルダー基準）・<PC>（この PC の作業場所）のことがある。窓は中身と同じ決まりで実際の場所へ直す
    const absolute = (p) => typeof p === 'string' && /^(?:\/|[A-Za-z]:[\\/]|\\\\)/.test(p);
    r = await fetch('/api/pick-file', json({ initial: 'samples/rne', types: [['RNEファイル', '*.RNE'], ['すべて', '*.*']] }));
    const picked = await r.json();
    ok('ファイル選択は窓が受け持つ（初期フォルダーの相対パスを直す）', by(r) === 'shell' && typeof picked.path === 'string' && absolute(picked.initial) && /rne$/.test(picked.initial), `${by(r)} ${picked.initial}`);
    r = await fetch('/api/pick-folder', json({ initial: '<PC>' }));
    const pickedDir = await r.json();
    ok('フォルダー選択は窓が受け持つ（<PC> を直す）', by(r) === 'shell' && absolute(pickedDir.initial) && !pickedDir.initial.includes('<PC>'), `${by(r)} ${pickedDir.initial}`);

    // 読取マスタの区切り（2.8.0）: 新規 → 区切り → 見本から列を作る → 名前を入れると自動で保存。一覧は1件1行で、種類で絞れる
    document.querySelector('nav button[data-group="masters"]').click();
    document.querySelector('button[data-p="layouts"]:not([data-group])').click();
    for (let i = 0; i < 40 && !layoutMeta.delimiters.length; i++) await sleep(150);
    $('#lay-add').click();
    await sleep(100);
    document.querySelector('#lay-mode button[data-mode="delimited"]').click();
    $('#lay-header-row').checked = true;
    $('#lay-sample').value = picked.initial.replace(/rne$/, 'text') + (picked.initial.includes('\\') ? '\\' : '/') + '受注明細.csv';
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
    r = await fetch('/api/open-path', json({ path: 'static' }));
    const opened = await r.json();
    ok('エクスプローラーで開くは窓が受け持つ（相対パスを直す）', by(r) === 'shell' && opened.ok && absolute(opened.path) && /static$/.test(opened.path), `${by(r)} ${r.status} ${opened.path || opened.error}`);

    const info2 = await (await fetch('/__desktop/info')).json();
    ok('通知領域のアイコンがある', info2.tray === true, info2.tray);
    // 保存した物: 登録内容の ZIP・集計表の EXCEL・集計表の CSV
    ok('保存したファイルを窓が覚えている', info2.saved.length === 3 && ['.zip', '.xlsx', '.csv'].every((x) => info2.saved.some((p) => p.endsWith(x))), `${info2.saved.length}件: ${info2.saved.map((p) => p.split(/[\\/]/).pop()).join(' | ')}`);

    // 常駐: 自動実行の予定を入れてから × を押す → 窓は隠れ、通知領域に残る（終わらない）
    const cur = await (await fetch('/api/config')).json();
    // 2.0.0 から雛形は空（対象は置き場の既定の設定から入る）。試す対象を1件足してから予定を入れる
    if (!cur.jobs.length) cur.jobs.push({ id: 'selftest-job', name: '自己診断', enabled: true, source: 'rne', rne: 'SIKAODRNOW.RNE', rne_path: `${program}/samples/defaults/rne/SIKAODRNOW.RNE`, output_folder: '<PC>\\selftest', output_file: 'selftest.csv', output_format: 'csv', schedules: [] });
    cur.jobs[0].schedules = [{ id: 'selftest', enabled: true, name: '毎朝', type: 'daily', time: '06:00' }];
    r = await fetch('/api/config', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(cur) });
    const reason = (await (await fetch('/api/residency')).json()).reason;
    ok('自動実行の予定を入れると、常駐の理由がある', r.status === 200 && reason === '自動実行の予定あり', reason);
    await fetch('/__desktop/close', { method: 'POST' });
    let after = null;
    for (let i = 0; i < 30; i++) {
      await sleep(200);
      after = await (await fetch('/__desktop/info')).json();
      if (after.visible === false) break;
    }
    ok('× を押すと、窓は隠れて常駐する（終わらない）', after.visible === false && after.resident_reason === reason, `visible=${after.visible} reason=${after.resident_reason}`);
    r = await fetch('/api/status');
    ok('常駐中も中身は答える', r.status === 200, r.status);
    await fetch('/__desktop/show', { method: 'POST' });
    await sleep(300);
    const shown = await (await fetch('/__desktop/info')).json();
    ok('通知領域から開くと窓が戻る', shown.visible === true && shown.resident_reason === '', `visible=${shown.visible}`);

    // 画面の「タスクバーへ」: 窓が隠れて常駐する（アイコンは窓が持つので、いつでも引き受けられる）
    r = await fetch('/api/stay-resident', { method: 'POST' });
    const st = await r.json();
    ok('「タスクバーへ」は窓が受け持つ', by(r) === 'shell' && st.ok && st.tray_available, `${by(r)} ${st.reason}`);
    let hid = null;
    for (let i = 0; i < 30; i++) {
      await sleep(200);
      hid = await (await fetch('/__desktop/info')).json();
      if (hid.visible === false) break;
    }
    ok('「タスクバーへ」で窓が隠れる', hid.visible === false, `visible=${hid.visible}`);
    await fetch('/__desktop/show', { method: 'POST' });

    // 手元の対象を1件、本物のワーカーで流す
    if (info.input) {
      r = await fetch('/api/status');
      ok('実行の状態を中身が答える', by(r) === 'core' && (await r.json()).step !== undefined, by(r));
      const cfg2 = await (await fetch('/api/config')).json();
      const lay = await (await fetch('/api/text-layouts', json({ name: '実行の試験', mode: 'delimited', delimiter: 'comma', header_row: true, encoding: 'cp932',
        columns: [{ name: '番号', field: 1 }, { name: '品名', field: 2 }] }))).json();
      cfg2.jobs = [{ id: 'selftest-run', name: '実行の試験', enabled: true, source: 'text', text_path: info.input, layout_id: lay.layout.id, rne: '', rne_path: '',
        output_folder: info.input.replace(/[\\/][^\\/]*$/, '') + '/out', output_format: 'csv', output_file: '受注.csv', naming_mode: 'fixed', schedules: [] }];
      r = await fetch('/api/config', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(cfg2) });
      ok('実行の試験の対象を登録できた', r.status === 200, r.status);
      r = await fetch('/api/run', json({ job_ids: ['selftest-run'], parallel_lines: 2 }));
      const q = await r.json();
      ok('実行を入れられる', r.status === 200 && by(r) === 'core' && q.ok === true && q.job_names[0] === '実行の試験', `${r.status} ${by(r)} ${JSON.stringify(q)}`);
      let sawRunning = false, sawResident = false, last = null;
      for (let i = 0; i < 400; i++) {
        last = await (await fetch('/api/status')).json();
        if (last.running) {
          sawRunning = true;
          if (!sawResident) sawResident = (await (await fetch('/api/residency')).json()).running === true;
        } else if (last.step === 'complete' || last.step === 'error') break;
        await sleep(100);
      }
      ok('走っているあいだ、状態に実行中と出る', sawRunning, `step=${last && last.step}`);
      ok('走っているあいだ、常駐の理由も実行中と答える（開き直し・終了の見張りが効く）', sawResident, `見え方=${sawResident}`);
      ok('実行が正常に終わる', last && last.step === 'complete' && String(last.last_result).startsWith('正常終了') && last.failed_jobs === 0 && last.completed_jobs === 1,
        `${last && last.step} ${last && last.last_result}`);
      // 待機キューと知らせは、状態が「完了」になったあとで片付く（runner.rs の dispatch_one）。片付くまで待ってから確かめる
      let qd, al;
      for (let i = 0; i < 50; i++) {
        qd = await (await fetch('/api/execution-queue')).json(); al = await (await fetch('/api/alerts')).json();
        if (qd.total_count === 0) break;
        await sleep(100);
      }
      ok('終わったあと、待機キューも知らせも空', qd.total_count === 0 && al.count === 0, `キュー${qd.total_count} 知らせ${al.count}`);
      const res = await (await fetch('/api/residency')).json();
      ok('終わったあと、常駐の理由も走っていないと答える', res.running === false, JSON.stringify(res));
    }

    // ブラウザ版の受け口（心拍・閉じる知らせ）は中身から外してある（1.96.0）
    const gone = [];
    for (const [m, u] of [['POST', '/api/heartbeat'], ['GET', '/api/heartbeat-status'], ['POST', '/api/browser-closing']]) {
      const g = await fetch(u, m === 'POST' ? json({}) : {});
      gone.push(`${u}=${g.status}`);
    }
    ok('ブラウザ版の受け口（心拍・閉じる知らせ）が無い', gone.every((x) => x.endsWith('=404')), gone.join(' '));
  } catch (e) {
    ok('例外', false, e && e.stack ? e.stack : e);
  }
  const result = { ok: checks.every((c) => c.ok), elapsed_ms: Math.round(performance.now() - t0), ua: navigator.userAgent, checks };
  await fetch('/__desktop/selftest', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(result) });
})();
