// 版管理（新しい版の知らせ・更新・配布）を LotScope の方式にする案（CLAUDE.md §3）。
// 撮り方: 本物の画面に読み込み、window.VU.use('A')。答え（relState・relBrief）は本物の形の見本を使う。
// 共通の部品（LotScope から写した考え方）: 版の札の横の「更新あり」／推奨の版だけ細い帯／更新履歴の上の更新欄／①置く→②選ぶ→③そろう
(() => {
 const $ = s => document.querySelector(s), E = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
 const NOTES = { '2.224.0': '試験の整理（画面と動きは同じ）', '2.223.0': '試験の整理・ZIP の名前に版が入る', '2.221.0': '試験の整理（画面と動きは同じ）', '2.220.0': '実行ボタンの「開始中」が途切れない', '2.218.0': 'ACCESS の変換できない値を失敗として見せる', '2.216.0': '起動が速くなった', '2.207.0': 'ACCESS の出力を直した' };
 const S = document.createElement('style'); document.head.append(S);
 const CSS = `
 .vu-new{height:24px;padding:0 11px;border-radius:999px;border:0;background:#1f9d6b;color:#fff;font:700 12px/1 inherit;display:inline-flex;align-items:center;gap:6px;cursor:pointer;white-space:nowrap}
 .vu-new:hover{background:#188a5d}.vu-new.is-rec{background:#dfe9ff;color:#274b8f}
 .vu-band{display:flex;align-items:center;gap:10px;flex:none;height:40px;margin:8px 0 0;padding:0 6px 0 12px;box-sizing:border-box;border-radius:9px;background:#eef3ff;border:1px solid #cfdcf6;font-size:13px;color:#3f5578}
 .vu-band b{color:#274b8f}.vu-band .sp{flex:1}.vu-band button{height:28px;min-height:0;padding:0 12px;font-size:12px}
 .vu-upd{display:flex;gap:14px;align-items:center;margin:0 0 12px;padding:12px 14px;border-radius:10px;background:#e8f6ef;border:1px solid #b9e0cd;font-size:13px;line-height:1.65;color:#274a3d}
 .vu-upd>div{flex:1;min-width:0}.vu-upd small{display:block;color:#5d7681;font-size:11.5px}.vu-upd button{flex:none}
 .vu{display:grid;gap:14px;color:#22404d;font-size:13px}.vu code{font-family:Consolas,"BIZ UDGothic",monospace;font-size:12.5px;background:#eef3f5;border-radius:4px;padding:1px 6px;word-break:break-all}
 .vu small{color:#6b7f88;font-size:12px}.vu h3{margin:0;font-size:14px;color:#17384e}
 .vu-place{display:flex;align-items:center;gap:10px;padding:8px 12px;border:1px solid #dfe7eb;border-radius:10px;background:#f8fafb}.vu-place .sp,.vu-row .sp{flex:1}
 .vu-tag{display:inline-block;font-style:normal;font-size:11px;font-weight:700;border-radius:999px;padding:2px 9px;margin-right:5px;white-space:nowrap}
 .vu-tag.on{background:#1f9d6b;color:#fff}.vu-tag.me{background:#e3f0fb;color:#1f5c91}.vu-tag.pl{background:#eef2f4;color:#5d7681}.vu-tag.wa{background:#fdf1da;color:#8a5a0c}.vu-tag.ok{background:#e3f5ec;color:#0b6b4a}
 .vu-flow{list-style:none;margin:0;padding:0;display:grid;grid-template-columns:1fr 22px 1fr 22px 1.25fr;align-items:stretch}
 .vu-step{border:1px solid #dfe7eb;border-radius:12px;padding:12px 14px;background:#fff;display:flex;flex-direction:column;gap:4px}
 .vu-step>b{font-size:13px;color:#4f6873}#paths .vu .vu-step .big{display:block;font-size:20px!important;font-weight:800;color:#17384e;line-height:1.3}.vu-step.is-next{background:#fff8ea;border-color:#efd9a8}.vu-step.is-done{background:#f4fbf7;border-color:#cbe6d8}
 .vu-step button{align-self:flex-start;margin-top:auto}
 .vu-ar{display:grid;place-items:center;color:#a9b8c4;font-size:18px}
 .vu-t{width:100%;border-collapse:separate;border-spacing:0;border:1px solid #dfe7eb;border-radius:12px;overflow:hidden}
 .vu-t th{background:#f1f5f7;font-size:11.5px;color:#5d7681;text-align:left;padding:8px 12px}.vu-t td{padding:8px 12px;border-top:1px solid #e9eff2;vertical-align:middle}
 .vu-t tr.is-live td{background:#f1faf5}.vu-t td.act{text-align:right;white-space:nowrap}.vu-t td.act button{height:30px;padding:0 12px;font-size:12px;margin-left:6px}.vu-t .v{font-size:14px;font-weight:800;color:#17384e}
 .vu .del{background:transparent;color:#a4463d;border:1px solid transparent}.vu .del:hover{border-color:#e2b4ae}
 .vu-bar{height:8px;border-radius:99px;background:#e3e9ee;overflow:hidden;display:flex}.vu-bar i{display:block;height:100%}
 .vu-more{border:1px solid #dfe7eb;border-radius:10px;padding:10px 14px;color:#4f6873;font-weight:700}.vu-more small{font-weight:400;margin-left:8px}
 .vu-hero{display:grid;grid-template-columns:1fr auto;gap:6px 20px;align-items:center;padding:18px 20px;border-radius:14px;background:linear-gradient(120deg,#17384e,#1c5a70);color:#dbe8ee}#paths .vu .vu-hero .big{font-size:26px!important;font-weight:800;color:#fff}.vu-hero small{color:#b9ced7}
 .vu-2{display:grid;grid-template-columns:minmax(0,1.6fr) minmax(0,1fr);gap:14px;align-items:start}.vu-card{border:1px solid #dfe7eb;border-radius:12px;padding:14px;background:#fff;display:grid;gap:10px}
 .vu-tl{display:grid;gap:0}.vu-tl>div{display:grid;grid-template-columns:92px 18px 1fr auto;gap:10px;align-items:center;padding:9px 0;position:relative}.vu-tl i.dot{width:12px;height:12px;border-radius:50%;background:#c6d3d9;z-index:1;justify-self:center}.vu-tl>div::before{content:"";position:absolute;left:110px;top:0;bottom:0;width:2px;background:#dfe7eb}.vu-tl .is-live i.dot{background:#1f9d6b;box-shadow:0 0 0 4px #d6f0e3}
 .vu-tabs{display:flex;gap:4px;padding:4px;background:#eef3f5;border-radius:10px;width:max-content}.vu-tabs span{padding:7px 16px;border-radius:7px;font-weight:700;color:#5d7681}.vu-tabs .on{background:#fff;color:#0b6577;box-shadow:0 1px 3px #15384d22}
 .vu-pop{position:fixed;left:16px;top:54px;width:420px;z-index:60;background:#fff;border:1px solid #d3dfe4;border-radius:12px;box-shadow:0 18px 44px rgba(23,51,61,.24);padding:16px;display:grid;gap:8px;font-size:13px;color:#33505d}.vu-pop h3{margin:0;font-size:15px;color:#17384e}.vu-pop ul{margin:0;padding-left:18px;line-height:1.7}.vu-pop .r{display:flex;gap:8px;justify-content:flex-end;margin-top:4px}
 `;
 let st, k = '', cur, me, prev, next, fleet;
 const tag = (c, t) => `<i class="vu-tag ${c}">${t}</i>`;
 const cmp = (a, b) => relCmp(a, b), users = v => fleet.filter(f => f.version === v && !f.stale);
 const step = (n, cls, t, big, sm, btn = '') => `<li class="vu-step ${cls}"><b>${n} ${t}</b><span class="big">${big}</span><small>${sm}</small>${btn}</li>`;
 const live = () => fleet.filter(f => !f.stale), okN = () => live().filter(f => f.version === cur).length;
 const place = () => `<div class="vu-place"><b>配布の置き場</b><code>${E(st.dir)}</code>${tag('ok', '届いています')}<small>17:52 に確かめた最新</small><span class="sp"></span><button class="secondary" type="button">置き場を変える…</button></div>`;
 const flow = (o = {}) => `<ol class="vu-flow">${step('①', '', '版を置く', `${st.versions.length} 版`, 'GitHub の Releases の ZIP を選びます。置くだけでは配りません', '<button type="button">ZIP から版を置く…</button>')}<li class="vu-ar">›</li>`
  + step('②', 'is-done', '配る版を選ぶ', cur, `${E(st.release.setAt)}・${E(st.release.setBy)}・前は ${prev}`, o.pick || '') + '<li class="vu-ar">›</li>'
  + step('③', 'is-next', '各 PC がそろう', o.fleet ? `${okN()} / ${live().length} 台` : `${me} → ${cur}`, o.fleet ? `残り ${live().filter(f => f.version !== cur).map(f => f.pc).join('・')} は、開き直すとそろいます` : 'この PC は開き直すとそろいます。各 PC は裏で取り込み、開き直したときに入れ替わります',
   o.fleet ? `<div class="vu-bar" style="width:100%"><i style="width:${okN() / live().length * 100}%;background:#1f9d6b"></i></div>` : '<button type="button" class="secondary">更新して開き直す</button>') + '</ol>';
 const act = v => v === cur ? '<small>配っている版は消せません</small>' : `<button type="button" class="${cmp(v, cur) < 0 ? 'secondary' : ''}">${cmp(v, cur) < 0 ? 'この版に戻す' : 'この版を配る'}</button><button type="button" class="del">消す</button>`;
 const tags = v => (v === cur ? tag('on', '配っている') : '') + (v === prev ? tag('pl', '前に配った') : '') + (v === me ? tag('me', 'この PC') : '');
 const table = (n = 9, o = {}) => `<table class="vu-t"><thead><tr><th>版</th><th>状態</th>${o.note ? '<th>変わること</th>' : ''}<th>置いた日時・人</th>${o.use ? '<th>使っている PC</th>' : '<th>大きさ</th>'}<th></th></tr></thead><tbody>${st.versions.slice(0, n).map(v => `<tr class="${v.version === cur ? 'is-live' : ''}"><td class="v">${v.version}</td><td>${tags(v.version)}</td>${o.note ? `<td>${NOTES[v.version] || ''}</td>` : ''}<td>${E(v.placedAt)}　${E(v.placedBy)}</td>${o.use ? `<td>${users(v.version).map(f => f.pc).join('・') || '<small>—</small>'}</td>` : `<td>${relBytes(v.bytes)}</td>`}<td class="act">${act(v.version)}</td></tr>`).join('')}</tbody></table>`;
 const entry = () => `<div class="vu-place"><b>新しい PC へ</b><code>${E(st.entry.path)}</code><button type="button" class="secondary">アドレスをコピー</button><small>このアドレスを渡し、ダブルクリックしてもらいます</small></div>`;
 const others = () => ['このPCの起動アイコン<small>デスクトップ・スタートメニュー</small>', 'ユーザーごとのデータ<small>共有のユーザーのフォルダー</small>', '新しいPCへ渡す既定の設定<small>初めて開いた PC が最初に持つ設定</small>'].map(t => `<div class="vu-more">▸ ${t}</div>`).join('');
 const fleetT = () => `<table class="vu-t"><thead><tr><th>PC</th><th>利用者</th><th>版</th><th>最後に確かめた</th></tr></thead><tbody>${fleet.slice().sort((a, b) => (a.version === cur) - (b.version === cur)).map(f => `<tr style="${f.stale ? 'opacity:.55' : ''}"><td><b>${f.pc}</b></td><td>${f.user}</td><td>${f.version} ${f.version === cur ? tag('ok', '配る版') : tag('wa', '開き直すとそろう')}</td><td>${relAge(f.age)}</td></tr>`).join('')}</tbody></table>`;
 const V = {
  A: { name: 'LotScope をそのまま: 置き場 → 3 段の流れ → 新しい PC → 版の表', page: () => place() + flow() + entry() + table() + fleetT() + others() },
  B: { name: '版を時間の線に並べ、右に選んだ版の内容と操作', page: () => place() + flow() + `<div class="vu-2"><div class="vu-card"><h3>置いてある版</h3><div class="vu-tl">${st.versions.map(v => `<div class="${v.version === cur ? 'is-live' : ''}"><b class="v">${v.version}</b><i class="dot"></i><span>${NOTES[v.version] || ''}<br><small>${v.placedAt}</small></span><span>${tags(v.version)}</span></div>`).join('')}</div></div><div class="vu-card"><h3>2.224.0</h3><span>${NOTES['2.224.0']}</span><small>${st.versions[0].placedAt}・${st.versions[0].placedBy}・${relBytes(st.versions[0].bytes)}</small><div><button type="button">この版を配る</button> <button type="button" class="del">消す</button></div><hr style="width:100%;border:0;border-top:1px solid #e3eaee">${'<h3>新しい PC へ</h3><code>' + E(st.entry.path) + '</code><div><button type="button" class="secondary">アドレスをコピー</button></div>'}</div></div>` + others() },
  C: { name: 'A ＋ ③ に「何台そろったか」、表に「変わること」と「使っている PC」', page: () => place() + flow({ fleet: 1, pick: `<button type="button">${next} を配る</button>` }) + table(9, { note: 1, use: 1 }) + entry() + others() },
  D: { name: '「配る」と「この PC・新しい PC」をタブで分ける', page: () => '<div class="vu-tabs"><span class="on">版を配る</span><span>この PC</span><span>新しい PC・既定の設定</span></div>' + place() + flow({ fleet: 1 }) + table() + fleetT() },
  E: { name: '次にすること 1 つを大きく出す（まだ配っていない新しい版があればそれを配る）。古い版は畳む', pop: 1, page: () => `<div class="vu-hero"><div><small>配っている版</small><div class="big">${cur}</div><small>${E(st.release.setAt)} から・${okN()} / ${live().length} 台がそろいました</small></div><div style="text-align:right"><small>置いてある新しい版</small><div class="big" style="font-size:18px">${next}</div><button type="button">${next} を配る</button></div></div>` + table(3, { note: 1, use: 1 }) + `<div class="vu-more">▸ 古い版 ${st.versions.length - 3} 件<small>戻す・消す</small></div>` + `<div><button type="button" class="secondary">ZIP から版を置く…</button></div>` + entry() + others() },
  // 方向が違う 2 案
  F: { name: '（方向が違う）更新履歴と版の表を 1 つに: 版ごとの「変わること」を読みながら配る・戻す', pop: 1, page: () => place() + `<div class="vu-row" style="display:flex;align-items:center"><h3>版の履歴</h3><span class="sp"></span><button type="button">ZIP から版を置く…</button></div>` + st.versions.slice(0, 5).map(v => `<div class="vu-card" style="grid-template-columns:110px 1fr auto;align-items:center${v.version === cur ? ';background:#f4fbf7;border-color:#cbe6d8' : ''}"><b class="v" style="font-size:18px">${v.version}</b><div><b>${NOTES[v.version] || ''}</b> ${tags(v.version)}<br><small>${v.placedAt} に置いた・使っている PC ${users(v.version).map(f => f.pc).join('・') || 'なし'}</small></div><div>${act(v.version)}</div></div>`).join('') + entry() + others() },
  G: { name: '（方向が違う）PC を主役に: どの PC がどの版かの表を先に、版は上の選択欄で選ぶ', page: () => place() + `<div class="vu-card" style="grid-template-columns:auto 260px auto 1fr auto;align-items:center"><b>配る版</b><select><option>${cur}（配っている）</option></select><button type="button">この版を配る</button><small>前の版 ${prev} へ戻すときも、ここで選びます</small><button type="button" class="secondary">ZIP から版を置く…</button></div><div class="vu-bar"><i style="width:${okN() / live().length * 100}%;background:#1f9d6b"></i></div>` + fleetT() + entry() + others() },
 };
 const updBox = v => `<div class="vu-upd"><div><b>新しい版 ${cur} を取り込みました。</b>「更新して開き直す」で入れ替わります。このまま使っても、次に開いたときに ${cur} で開きます。<small>配る版 ${cur}（${E(st.release.setAt)} ${E(st.release.setBy)}）・置き場 ${E(st.dir)}・17:52 に確かめた</small></div><button type="button">更新して開き直す</button></div>`;
 function use(key) {
  k = key; document.querySelectorAll('.vu-new,.vu-band,.vu-upd,.vu,.vu-pop').forEach(e => e.remove());
  const pane = $('.settings-pane[data-cat="release"]'); pane.querySelectorAll('.settings-block').forEach(b => b.style.display = ''); $('#release-banner').style.display = '';
  const v = V[k]; if (!v) { S.textContent = ''; return; }
  S.textContent = CSS; $('#release-banner').style.display = 'none';
  st = window.VU_STATUS; cur = st.release.version; me = st.local; prev = st.release.previous; next = st.versions[0].version; fleet = st.fleet;
  $('#version-badge').insertAdjacentHTML('afterend', `<button type="button" class="vu-new">更新あり ${cur}</button>`);
  pane.querySelectorAll('.settings-block').forEach(b => b.style.display = 'none');
  const lead = pane.querySelector('.panelhead p'); if (lead) lead.textContent = '版を置き、配る版を選ぶと、各 PC が裏で取り込み、開き直したときにそろいます。';
  pane.insertAdjacentHTML('beforeend', `<div class="vu vu-${k}">${v.page()}</div>`);
  const ch = $('#version-changelog'); ch.insertAdjacentHTML('beforebegin', updBox());
 }
 window.VU = { V, use, rec(on) { document.querySelectorAll('.vu-band').forEach(e => e.remove()); const b = $('.vu-new'); if (!b) return; b.classList.toggle('is-rec', on); b.textContent = on ? `↻ 推奨 ${cur}` : `更新あり ${cur}`; if (on) $('main').insertAdjacentHTML('afterbegin', `<div class="vu-band"><b>↻ 推奨アップデート ${cur}</b><span>ACCESS の出力の不具合を直しました。早めに更新してください</span><span class="sp"></span><button type="button" class="secondary">あとで</button><button type="button">更新して開き直す</button></div>`); },
  pop(on) { document.querySelectorAll('.vu-pop').forEach(e => e.remove()); if (on && V[k]?.pop) document.body.insertAdjacentHTML('beforeend', `<div class="vu-pop"><h3>${me} → ${cur}</h3><b>変わること</b><ul><li>${NOTES[cur]}</li><li>${NOTES['2.220.0']}</li></ul><small>取り込み済みです。開き直しは数秒で終わり、自動実行の予定はそのまま続きます。</small><div class="r"><button type="button" class="secondary">更新履歴</button><button type="button">更新して開き直す</button></div></div>`); } };
})();
