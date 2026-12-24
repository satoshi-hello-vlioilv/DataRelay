/* 読取マスタ・ファイル結合の設定画面の比べ（2.240.0）。共通設定を開いた画面に読み込んで MST.use('A') で切り替える。
   部品は本物を並べ替えて使う（動きは本物のまま）。採点は 2026-12-masters.json */
window.MST=(()=>{
const q=s=>document.querySelector(s),qa=s=>[...document.querySelectorAll(s)],mk=(c,h='')=>{const e=document.createElement('div');e.className=c;e.innerHTML=h;return e};
const css=t=>{const s=document.createElement('style');s.textContent=t;document.head.append(s)};
const after=(n,f)=>{const o=window[n];window[n]=function(...a){const r=o.apply(this,a);if(r?.then)r.then(()=>f(...a));else f(...a);return r}};
// 編集欄を、手順（1 読み方・2 列・3 できあがり／1 つなぎ方・2 出す列・3 できあがり）ごとの箱に分ける
function boxes(id){
 const e=q(id),out=[],kids=[...e.children];let cur=null;
 for(const k of kids){if(k.classList.contains('sectiontitle')){cur=mk('ms-step ms-'+(out.length+1));out.push(cur);k.before(cur)}
  if(cur&&!k.matches('.lay-remove,.lay-foot'))cur.append(k)}
 return out;
}
// どの案にも入れる直し: 列の欄がつぶれない・2 つの画面で番号／保存の印／削除の置き場をそろえる・つなぎ方の言葉が折れない
const COMMON=`.jn-card{flex:1 1 258px!important;max-width:440px}.jn-link{flex:0 1 300px!important}.lay-cols-actions button{white-space:nowrap}.lay-cols-actions{flex-wrap:wrap}.jn-edit>.ms-step{margin-top:8px}#lay-cols{min-height:148px;max-height:none;overflow:visible}.ms-step{display:grid;gap:8px;min-width:0;align-content:start}
.jn-edit .sect-badge{border-radius:50%;background:var(--act);color:#fff;font-size:12px}.jn-edit .lay-foot{position:static;margin:0;padding:6px 0 0;border-top:1px dashed #e3ebee;background:none;box-shadow:none}
.jn-edit #jn-delete{flex-basis:auto;border:0;padding:4px 8px}.jn-types{grid-template-columns:1fr!important}.jn-types button{min-height:26px!important;font-size:11.5px!important;text-align:left!important;padding:3px 9px!important}
.jn-columns.is-auto{opacity:1}.jn-columns.is-auto button:not(.on){opacity:.5}.jn-colgroup button,.jn-col-mode button,.jn-key-add,.jn-how button{font-size:11.5px!important}.jn-cols span,.jn-card-stat,.jn-match small,.jn-link-head{font-size:11px!important}.jn-key select{font-size:12px!important}
.lay-cols-head,.lay-preview th,.jn-preview th{font-size:11px!important}.lay-preview .lay-th-type{font-size:10.5px!important}.lay-col input,.lay-col select{font-size:12.5px!important}
.ms-head{display:flex;align-items:center;gap:12px;position:sticky;top:-10px;z-index:5;background:#fff;margin:-10px -14px 0;padding:8px 14px 6px;border-bottom:1px solid #e6eef0;min-height:44px}.ms-head h2{margin:0;font-size:17px}.ms-head .lay-autosave{margin-left:auto}.jn-edit>.fieldgrid{position:static!important;margin:0!important;padding:8px 0 4px!important;border:0!important}`;
function common(){
 css(COMMON);
 const j=q('#jn-edit'),h=mk('ms-head','<h2 id="ms-jn-title"></h2>');j.prepend(h);h.append(q('#jn-state'),q('#jn-autosave'));q('#jn-state').className='lay-used';q('#jn-delete').textContent='この結合マスタを削除…';
 qa('#jn-edit .sect-badge').forEach((b,i)=>b.textContent=i+1);after('jnOpen',r=>{q('#ms-jn-title').textContent=r?.name||'新しい結合マスタ'});
 q('#jn-preview').previousElementSibling.lastChild.textContent='できあがり（先頭）';
}
// 開いたとき: 1 件目を選んだ状態にする（本物に入れるときは、最後に開いていた物）
function autoOpen(){
 for(const [p,l] of [['layouts','#lay-list'],['joins','#jn-list']])q(`[data-p="${p}"]`).addEventListener('click',()=>{let n=0;const t=setInterval(()=>{const x=q(l+' [data-id]');if(x||++n>1200){clearInterval(t);if(x&&!q(l+' .on'))x.click()}},50)});
}
// 開いたとき: 作り方の入口と、最近直した物を出す
function guide(recent){
 const f=(id,name,ways,cache,list,use)=>{const e=q(id);e.classList.add('ms-guide');const draw=()=>{e.innerHTML=`<h2>${name}を開くか、作ります</h2><div class="ms-ways">${ways.map(([b,s])=>`<button type="button" class="secondary"><b>${b}</b><small>${s}</small></button>`).join('')}</div>`+(recent?`<h3>最近直した物</h3><div class="ms-rec">${[...cache()].sort((a,b)=>String(b.updated_at).localeCompare(a.updated_at)).slice(0,6).map(x=>`<button type="button" class="secondary" data-o="${x.id}"><b>${E(x.name)}</b><small>${E(x.shape||x.sources.map(s=>jnBase(s.path)).join(' → '))}</small><em>${(x.used_by||[]).length?x.used_by.length+'件の対象が使用中':'使っている対象はありません'}</em></button>`).join('')}</div>`:'')+`<p>${use}</p>`;
  e.querySelectorAll('[data-o]').forEach(b=>b.onclick=()=>q(`${list} [data-id="${b.dataset.o}"]`).click())};after(id==='#lay-empty'?'layRenderList':'jnRenderList',draw)};
 f('#lay-empty','読取マスタ',[['見本のファイルから作る','区切りの記号と列を、見本から見つけます'],['位置で切る決まりを作る','開始位置と長さを 1 列ずつ決めます'],['ファイルから取り込む','ほかの PC で書き出した物を読みます']],()=>layoutCache,'#lay-list','作ったマスタは、対象ファイルの登録で「テキスト」を選ぶと使えます。');
 f('#jn-empty','結合マスタ',[['2 つのファイルをつなぐ','キーの候補は、中身から出します'],['ファイルから取り込む','ほかの PC で書き出した物を読みます']],()=>joinCache,'#jn-list','作った結合マスタは、対象ファイルの登録で「複数ファイルの結合」を選ぶと使えます。');
 css(`.ms-guide{padding:18px 20px!important;display:grid;gap:12px}.ms-guide[hidden]{display:none}.ms-guide h2{margin:0;font-size:18px}.ms-guide h3{margin:8px 0 0;font-size:13.5px}.ms-guide p{margin:0;font-size:12.5px;color:var(--sub)}.ms-ways,.ms-rec{display:grid;gap:10px;grid-template-columns:repeat(auto-fill,minmax(230px,1fr))}.ms-guide button{display:grid;gap:3px;text-align:left;padding:12px 14px;height:auto;border-radius:10px}.ms-guide button b{font-size:13.5px;color:var(--act)}.ms-guide button small{font-size:12px;font-weight:400;color:var(--sub)}.ms-rec button b{color:#17232d}.ms-rec em{font-style:normal;font-size:11.5px;color:#24505f}`);
}
// 読み方・ファイルの選び方を、決まっている間は 1 行の文にたたむ
function fold(){
 css(`.ms-sum{display:flex;align-items:center;gap:10px;flex-wrap:wrap;font-size:13px;color:#24404c;padding:7px 12px;border:1px solid #dbe6ea;border-radius:9px;background:#f8fbfc}.ms-sum b{font-weight:700}.ms-sum span{color:var(--sub)}.ms-sum button{margin-left:auto;height:28px;padding:0 12px;font-size:12px}.ms-fold>:is(.lay-opts,.lay-delim,.lay-sample){display:none!important}
 .lay-head input,.ms-head input{width:230px;height:32px;font-size:15px;font-weight:700}.lay-head h2,.ms-head h2,.ms-name{display:none!important}.lay-head .ms-memo,.ms-head .ms-memo{width:280px;font-size:12.5px;font-weight:400}
 .jn-card.ms-fold>:is(.jn-how,.jn-path,.jn-pick-btn,.jn-card-extra){display:none!important}.jn-card .ms-ed{height:26px;padding:0 10px;font-size:11.5px;justify-self:start}`);
 const h=q('.lay-head'),n=q('#lay-name'),d=q('#lay-desc');h.querySelector('h2').after(n);h.querySelector('.lay-head-sp').before(d);d.classList.add('ms-memo');q('#lay-edit>.fieldgrid').classList.add('ms-name');
 const jh=q('.ms-head'),jn=q('#jn-name'),jd=q('#jn-desc');jh.querySelector('h2').after(jn,jd);jd.classList.add('ms-memo');q('#jn-edit>.fieldgrid').classList.add('ms-name');
 const b=q('#lay-edit .ms-1'),s=mk('ms-sum');b.querySelector('.sectiontitle').after(s);
 after('layOpen',()=>{b.classList.toggle('ms-fold',!!layEditing.id);const t=i=>q(i).selectedOptions[0]?.textContent||'';
  s.innerHTML=`<b>${E(t('#lay-enc'))}</b><span>·</span><b>${E(layIsDelim(layEditing)?layDelimLabel()+'区切り':t('#lay-unit'))}</b><span>·</span><b>${E(t('#lay-trim'))}</b><span>·</span><b>${layEditing.header_row?'1行目は見出し':'見出しなし'}</b><span>·</span><span>見本</span><b>${E(jnBase(layEditing.sample_path)||'なし')}</b><button type="button" class="secondary">読み方を変える</button>`;
  s.querySelector('button').onclick=()=>b.classList.toggle('ms-fold')});
 after('jnRenderFlow',()=>qa('#jn-flow .jn-card').forEach(c=>{const s=jnEditing.sources[+c.dataset.i];if(!s.path)return;c.classList.add('ms-fold');const x=document.createElement('button');x.type='button';x.className='secondary ms-ed';x.textContent='ファイルを変える';x.onclick=()=>c.classList.toggle('ms-fold');c.append(x)}));
}
const SIDE=`.lay-edit:not([hidden]),.jn-edit:not([hidden]){display:grid;gap:10px 18px;align-content:start}
.lay-edit{grid-template-columns:minmax(0,1.5fr) minmax(0,1fr)}.lay-edit>*{grid-column:1/-1}.lay-edit>.ms-1,.lay-edit>.ms-2{grid-column:1}.lay-edit>.ms-3{grid-column:2;grid-row:3/5;border-left:1px solid #e3ebee;padding-left:16px}
.lay-edit .lay-opts{grid-template-columns:repeat(3,minmax(0,1fr))}.lay-edit .lay-type-note{display:none}.lay-edit .ms-3>*{position:sticky;top:44px}.lay-edit .ms-3{align-content:start}.lay-col .lay-memo,.lay-cols-head span:nth-last-child(2){min-width:0}`;
const PINS=`.lay-edit:not([hidden]),.jn-edit:not([hidden]){display:grid;gap:8px;align-content:start}.ms-3{position:sticky;bottom:-14px;z-index:3;background:#f3f9fa;border:1px solid #cfe0e6;border-radius:10px 10px 0 0;margin:0 -14px;padding:4px 14px 8px;max-height:232px;overflow:auto;box-shadow:0 -6px 16px #17384e14}.lay-remove,.lay-foot{order:-1;display:none!important}`;
/* ---- 2 回目の組合せ案の部品 ---- */
// 共通の欠点の直し: つなぎ方を横 1 本の帯に（枠の下が空かない）・保存の知らせを同じ見た目に・名前の欄に見出し・使わない箱を出さない・まとめて変える操作を離す
function tidy(){
 fold();
 css(`.ms-fl{display:grid;gap:1px;min-width:0}.ms-fl>small{font-size:11px;font-weight:700;color:#3f5966}.ms-fl input{height:30px!important}.lay-edit .lay-head,.jn-edit .ms-head{min-height:62px;padding:8px 14px 9px;box-sizing:border-box;align-items:center}.lay-edit .lay-mode{align-self:end}
 .lay-head .lay-autosave,.ms-head .lay-autosave{margin-left:auto;font-size:12.5px!important;font-weight:700;color:#0b6b48}.lay-head-sp{display:none}.lay-autosave small{font-size:11.5px!important}
 #jn-flow{flex-wrap:wrap;gap:8px 10px;padding:2px 0;overflow:visible}.jn-card{flex:1 1 230px!important;max-width:none!important;order:0;box-shadow:none!important;padding:9px 12px!important}.jn-card.ms-fold{grid-template-columns:minmax(0,1fr) auto;align-items:center;gap:5px 10px!important}.jn-card.ms-fold .jn-card-stat{grid-column:1/-1;grid-row:2}.jn-card.ms-fold .jn-cols{grid-column:1/-1;grid-row:3}.jn-card.ms-fold .ms-ed{grid-column:2;grid-row:1}
 .jn-link{order:1;flex:0 0 100%!important;display:flex!important;flex-wrap:wrap;align-items:center;gap:8px 12px!important;padding:9px 12px!important}.jn-link::before,.jn-link::after{display:none}.jn-link-head{font-size:12.5px!important;color:#24404c!important}.jn-types{display:flex!important;gap:0!important}.jn-types button{white-space:nowrap;border-radius:0!important;height:30px;padding:0 12px!important}.jn-types button:first-child{border-radius:7px 0 0 7px!important}.jn-types button:last-child{border-radius:0 7px 7px 0!important}.jn-key{grid-template-columns:130px 16px 130px 22px!important}.jn-key span:empty{display:none}.jn-match{flex:1 1 100%;margin:0!important;display:flex!important;align-items:center;gap:12px;flex-direction:row-reverse;justify-content:flex-end}.jn-match small{font-size:12px!important;white-space:nowrap}.jn-bar{width:220px;height:7px!important}.jn-types button{display:grid;place-items:center;min-height:30px!important}.jn-key{order:3}.jn-key-add{order:4}.jn-hint,.jn-hint-again{order:5}.jn-match{order:6}.jn-flow{padding-bottom:0!important}.jn-flow-actions{margin-top:0!important}.jn-columns{padding-bottom:4px}
 .lay-col .lay-fmt[disabled]{visibility:hidden}.lay-cols-actions .lay-type-bar{margin-left:auto}.lay-cols-actions .lay-type-bar::before{content:"まとめて変える";font-size:11.5px;color:var(--sub);white-space:nowrap}.lay-cols-actions .lay-type-bar~button,.lay-type-bar button,.lay-type-bar select{height:28px!important;font-size:12px!important;padding:0 10px!important}.lay-cols-actions #lay-cols-note{display:none}
 .ms-nosmp{display:none;align-items:center;gap:12px;padding:8px 12px;border:1px dashed #9ec8d2;border-radius:9px;background:#f7fbfc;font-size:13px;color:#24404c}.ms-none .ms-nosmp{display:flex}.ms-nosmp button{height:30px;padding:0 14px}.ms-none #lay-preview-result>.hint{display:none}.lay-preview .hint{font-size:12px}.jn-preview,.lay-preview{margin-top:0!important}.lay-edit .sectiontitle,.jn-edit .sectiontitle{margin-bottom:2px!important}`);
 const wrap=(i,t)=>{const l=document.createElement('label');l.className='ms-fl';l.innerHTML=`<small>${t}</small>`;q(i).before(l);l.append(q(i))};
 wrap('#lay-name','マスタ名');wrap('#lay-desc','用途メモ');wrap('#jn-name','結合マスタ名');wrap('#jn-desc','用途メモ');q('#lay-mode').before(q('#lay-name').parentElement);
 const b=mk('ms-nosmp','<span><b>見本のファイルがありません。</b>入れると、切った結果を見ながら直せます。</span><button type="button">見本を選ぶ…</button>');q('#lay-cols-head').before(b);b.querySelector('button').onclick=()=>q('#lay-sample-pick').click();
 after('layOpen',()=>q('#lay-edit').classList.toggle('ms-none',!layEditing.sample_path));
 const say=window.jnAutoState;window.jnAutoState=(k,t,w)=>say(k,t==='保存済み'?'自動で保存しました':t,w);
}
const VALS=`.lay-edit[data-mode=fixed]:not(.ms-none) :is(.lay-cols-head,.lay-col){grid-template-columns:minmax(120px,1fr) 58px 58px 50px minmax(190px,1.5fr) 104px 124px minmax(80px,.6fr) 30px!important}.ms-none .ms-val,.ms-none .ms-vh{display:none}.ms-val{font:12.5px Consolas,"Yu Gothic UI",monospace;color:#24404c;background:#f3f9fa;border-radius:6px;height:28px;display:flex;align-items:center;padding:0 9px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}`;
const SRC=`.ms-src{display:inline-grid;place-items:center;width:17px;height:17px;border-radius:5px;background:var(--act);color:#fff;font-style:normal;font-size:11px;margin-right:5px}`;
// 列の行に、見本の値（先頭 3 行）を並べる
function vals(){css(VALS);const put=()=>{if(layIsDelim(layEditing))return;const rs=qa('#lay-preview-result tr').slice(1).map(r=>[...r.cells].slice(1).map(c=>c.textContent)),h=q('#lay-cols-head');if(!h.querySelector('.ms-vh'))h.children[3].insertAdjacentHTML('afterend','<span class="ms-vh">見本の値（先頭の 3 行）</span>');
  qa('#lay-cols .lay-col').forEach((r,i)=>{r.querySelector('.ms-val')?.remove();r.querySelector('.lay-end').insertAdjacentHTML('afterend',`<span class="ms-val">${E(rs.slice(0,3).map(x=>x[i]).join('  ／  '))}</span>`)})};after('layRenderCols',put);after('layPreview',put)}
// できあがりの見出しに、どのファイルの列かの印を付ける
function srcMark(){css(SRC);after('jnPreview',()=>{const used=new Set(),own={};jnEditing.sources.forEach((s,i)=>jnColsOf(i).forEach(c=>{if(!used.has(c)){used.add(c);own[c]=s.alias}}));qa('#jn-preview th').forEach(t=>{if(!t.querySelector('.ms-src'))t.innerHTML=`<i class="ms-src">${own[t.textContent]||'A'}</i>`+t.innerHTML})})}
// 開いた直後は、一覧を幅いっぱいの表で出す（用途・使っている対象・日時）。選ぶと左の一覧に縮み、右に編集が出る
function wide(){
 css(`.ms-wide{grid-template-columns:minmax(0,1fr)!important}.ms-wide>.lay-empty{display:none!important}.ms-wide .ml-pane{overflow:auto}.ms-table{width:100%;border-collapse:collapse;font-size:13px}.ms-table th{position:sticky;top:0;background:#eef4f6;text-align:left;font-size:12px;color:#3f5966;padding:9px 12px}.ms-table td{padding:8px 12px;border-top:1px solid #e6eef1}.ms-table tr[data-id]{cursor:pointer}.ms-table tr[data-id]:hover{background:#f1f8fa}.ms-table td:first-child{font-weight:700;color:var(--act)}.ms-table .n{color:var(--sub)}.ms-table .go{text-align:right;color:#0b6577;font-weight:700;white-space:nowrap}`);
 const use=x=>(x.used_by||[]).length?x.used_by.length+'件の対象':'なし',wh=x=>String(x.updated_at||'').slice(5,16).replace('T',' ').replace('-','/'),new1=(a,b)=>String(b.updated_at).localeCompare(a.updated_at);
 const T=[['layRenderList','#lay-list','#lay-edit','layOpen',()=>layoutCache,['名前','切り方','列','用途メモ','使っている対象','直した日時 ↓',''],x=>[E(x.name),`<i class="lay-tag ${layIsDelim(x)?'dl':'fx'}">${layIsDelim(x)?'区切り':'固定長'}</i>`,x.columns.length+'列',E(x.description||''),use(x),wh(x),'開く ›']],
  ['jnRenderList','#jn-list','#jn-edit','jnOpen',()=>joinCache,['名前','つなぐファイル','用途メモ','使っている対象','直した日時 ↓',''],x=>[E(x.name),x.sources.map(s=>E(jnBase(s.path))).join(' ⇔ '),E(x.description||''),use(x),wh(x),'開く ›']]];
 for(const [fn,l,ed,open,cache,head,row] of T){const w=q(ed).parentElement,orig=window[fn];
  window[fn]=()=>{const on=q(ed).hidden;w.classList.toggle('ms-wide',on);if(!on)return orig();orig();q(l).innerHTML=`<table class="ms-table"><thead><tr>${head.map(h=>`<th>${h}</th>`).join('')}</tr></thead><tbody>${[...cache()].sort(new1).map(x=>`<tr data-id="${x.id}">${row(x).map((v,i,a)=>`<td class="${i===a.length-1?'go':v===''||v==='なし'?'n':''}">${v}</td>`).join('')}</tr>`).join('')}</tbody></table>`;q(l).querySelectorAll('tr[data-id]').forEach(r=>r.onclick=()=>window[open](cache().find(x=>x.id===r.dataset.id)))}}
}
// 2 と 3 を 1 つの節にまとめる（直す所と結果が同じ場所）
function merge2(){css(`.lay-edit .ms-3>.sectiontitle,.jn-edit .ms-3>.sectiontitle{display:none}.lay-edit .ms-3 .lay-scroll{display:none}.jn-edit .ms-3{margin-top:0!important}`);q('#lay-edit .ms-2 .sectiontitle').childNodes[1].textContent='切り出す列とできあがり';q('#jn-edit .ms-2 .sectiontitle').childNodes[1].textContent='出す列とできあがり'}
const SIDE2=`.lay-edit:not([hidden]),.jn-edit:not([hidden]){display:grid;gap:8px 16px;align-content:start}.lay-edit{grid-template-columns:minmax(0,1.75fr) minmax(0,1fr)}.jn-edit{grid-template-columns:minmax(0,1fr) minmax(0,2.1fr)}:is(.lay-edit,.jn-edit)>*{grid-column:1/-1}:is(.lay-edit,.jn-edit)>.ms-2{grid-column:1}:is(.lay-edit,.jn-edit)>.ms-3{grid-column:2;border-left:1px solid #e3ebee;padding-left:14px}.lay-edit.ms-none>.ms-2{grid-column:1/-1}.lay-edit.ms-none>.ms-3{display:none}.lay-type-note{display:none}.jn-edit>.ms-step{margin-top:0!important}`;
const P={
0:{},
A:{t:'並びはそのまま: 列の欄がつぶれないようにし、開くと 1 件目を出す',f(){autoOpen()}},
B:{t:'左で決めて、右で見る: できあがりを右に並べ、直すとすぐ見える',f(){css(SIDE+`.jn-edit{grid-template-columns:minmax(0,1fr) minmax(0,2fr)}.jn-edit>*{grid-column:1/-1}.jn-edit>.ms-2{grid-column:1}.jn-edit>.ms-3{grid-column:2;border-left:1px solid #e3ebee;padding-left:16px}`);autoOpen()}},
C:{t:'できあがりを下に留める: 上を直しながら、下でいつも結果を見る',f(){css(PINS.replaceAll('display:grid;gap:8px;align-content:start','display:flex;flex-direction:column;gap:8px').replace('.ms-3{','.ms-3{flex:none;')+'.lay-edit>*,.jn-edit>*{flex:none}');autoOpen()}},
D:{t:'（方向が違う）手順を 1 つずつ: 上の 1・2・3 を押すと、その手順だけが出る',f(){
 css(`.ms-tabs{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px}.ms-tabs button{display:flex;gap:9px;align-items:center;height:42px;background:#fff;color:#24505f;border:1px solid #bfd0d7;border-radius:9px;font-size:13px}.ms-tabs button i{display:grid;place-items:center;width:22px;height:22px;border-radius:50%;background:#e0eaee;font-style:normal;font-size:12px}.ms-tabs button small{margin-left:auto;font-weight:400;font-size:11.5px;color:var(--sub)}.ms-tabs .on{background:#e6f2f5;border-color:var(--act);color:var(--act)}.ms-tabs .on i{background:var(--act);color:#fff}.ms-step .sectiontitle{display:none}.ms-off{display:none!important}`);
 for(const [id,open,n] of [['#lay-edit','layOpen',['読み方','切り出す列','できあがり']],['#jn-edit','jnOpen',['つなぎ方','出す列','できあがり']]]){const bs=qa(id+'>.ms-step'),t=mk('ms-tabs',n.map((x,i)=>`<button type="button"><i>${i+1}</i>${x}<small></small></button>`).join(''));bs[0].before(t);
  const go=k=>{bs.forEach((b,i)=>b.classList.toggle('ms-off',i!==k));[...t.children].forEach((b,i)=>b.classList.toggle('on',i===k))};[...t.children].forEach((b,i)=>b.onclick=()=>go(i));
  after(open,()=>{go(id==='#lay-edit'&&layEditing.id?1:0);const c=t.querySelectorAll('small');if(id==='#lay-edit'){c[0].textContent=q('#lay-enc').selectedOptions[0].textContent;c[1].textContent=layEditing.columns.length+'列';c[2].textContent=layEditing.sample_path?'見本あり':'見本なし'}else{c[0].textContent=jnEditing.sources.length+'ファイル';c[1].textContent=jnColMode==='auto'?'自動':'選ぶ'}})}
 guide(false)}},
E:{t:'決まっている設定は 1 行にたたむ: 列とできあがりに場所を使う',f(){css('.lay-edit:not([hidden]){display:grid;gap:8px}');fold();guide(true)}},
F:{t:'（方向が違う）列の表に見本の値を並べる: できあがりの表を別に出さない',f(){
 css(`.lay-edit[data-mode=fixed] :is(.lay-cols-head,.lay-col){grid-template-columns:minmax(96px,1fr) 58px 58px 50px minmax(150px,1.3fr) 116px 118px minmax(60px,.6fr) 30px!important}.ms-val{font:12px Consolas,"Yu Gothic UI",monospace;color:#24404c;background:#f3f9fa;border:1px solid #dbe8ec;border-radius:6px;height:28px;display:flex;align-items:center;padding:0 8px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}#lay-preview-result .lay-scroll,.lay-edit .ms-3 .sectiontitle,#jn-edit .ms-2{display:none}
 .ms-src{display:inline-grid;place-items:center;width:17px;height:17px;border-radius:5px;background:var(--act);color:#fff;font-style:normal;font-size:11px;margin-right:5px}`);
 const put=()=>{if(layIsDelim(layEditing))return;const rs=qa('#lay-preview-result tr').slice(1).map(r=>[...r.cells].slice(1).map(c=>c.textContent));const h=q('#lay-cols-head');if(!h.querySelector('.ms-vh'))h.children[3].insertAdjacentHTML('afterend','<span class="ms-vh">見本の値（先頭の 3 行）</span>');
  qa('#lay-cols .lay-col').forEach((r,i)=>{r.querySelector('.ms-val')?.remove();r.querySelector('.lay-end').insertAdjacentHTML('afterend',`<span class="ms-val">${E(rs.slice(0,3).map(x=>x[i]).join('  ／  '))||'—'}</span>`)})};
 after('layRenderCols',put);after('layPreview',put);after('jnPreview',()=>{const used=new Set(),own={};jnEditing.sources.forEach((s,i)=>jnColsOf(i).forEach(c=>{if(!used.has(c)){used.add(c);own[c]=s.alias}}));qa('#jn-preview th').forEach(t=>{t.innerHTML=`<i class="ms-src">${own[t.textContent]||'A'}</i>`+t.innerHTML})});
 const t=q('#jn-preview').previousElementSibling;t.querySelector('.sect-badge').textContent='2';t.append(q('#jn-col-mode'));autoOpen()}},
G:{t:'（方向が違う）一覧を幅いっぱいの表にし、開いたら編集だけの画面にする',f(){
 css(`.lay-wrap,.jn-wrap:not(.mq-wrap){grid-template-columns:minmax(0,1fr)!important}.ms-ed-on>.ml-pane{display:none!important}.lay-empty{display:none!important}.ms-back{height:32px;padding:0 12px;white-space:nowrap}
 .ms-table{width:100%;border-collapse:collapse;font-size:13px}.ms-table th{position:sticky;top:0;background:#eef4f6;text-align:left;font-size:12px;color:#3f5966;padding:9px 12px}.ms-table td{padding:8px 12px;border-top:1px solid #e6eef1}.ms-table tr[data-id]{cursor:pointer}.ms-table tr[data-id]:hover{background:#f1f8fa}.ms-table td:first-child{font-weight:700}.ms-table .n{color:var(--sub)}.ml-pane{overflow:auto}`);
 const tab=(l,list,rows,head)=>{l.innerHTML=`<table class="ms-table"><thead><tr>${head.map(h=>`<th>${h}</th>`).join('')}</tr></thead><tbody>${rows}</tbody></table>`};
 const td=(x,c)=>`<tr data-id="${x.id}">${c.map(v=>`<td${v===''||v==='なし'?' class="n"':''}>${v}</td>`).join('')}</tr>`,use=x=>(x.used_by||[]).length?x.used_by.length+'件の対象':'なし',wh=x=>String(x.updated_at||'').slice(5,16).replace('T',' ').replace('-','/');
 for(const [id,open] of [['#lay-edit','layOpen'],['#jn-edit','jnOpen']]){const w=q(id).parentElement,b=document.createElement('button');b.type='button';b.className='secondary ms-back';b.textContent='‹ 一覧へ';b.onclick=()=>{w.classList.remove('ms-ed-on');q(id).hidden=true};q(id).querySelector('.lay-head,.ms-head').prepend(b);after(open,()=>w.classList.add('ms-ed-on'))}
 after('layRenderList',()=>{const l=q('#lay-list');tab(l,0,layoutCache.map(x=>td(x,[E(x.name),`<i class="lay-tag ${layIsDelim(x)?'dl':'fx'}">${layIsDelim(x)?'区切り':'固定長'}</i>`,x.columns.length+'列',E(x.description||''),use(x),wh(x)])).join(''),['名前','読み方','列','用途メモ','使っている対象','直した日時']);l.querySelectorAll('tr[data-id]').forEach(r=>r.onclick=()=>layOpen(layoutCache.find(x=>x.id===r.dataset.id)))});
 after('jnRenderList',()=>{const l=q('#jn-list');tab(l,0,joinCache.map(x=>td(x,[E(x.name),x.sources.map(s=>E(jnBase(s.path))).join(' → '),E(x.description||''),use(x),wh(x)])).join(''),['名前','つなぐファイル','用途メモ','使っている対象','直した日時']);l.querySelectorAll('tr[data-id]').forEach(r=>r.onclick=()=>jnOpen(joinCache.find(x=>x.id===r.dataset.id)))})}},
H:{t:'組合せ: 開くと表 → 選ぶと編集。読み方は 1 行、列の行に見本の値、2 つの手順',f(){tidy();vals();srcMark();merge2();wide()}},
I:{t:'組合せ: 開くと作り方と最近の物。読み方は 1 行、列とできあがりを左右に並べる',f(){tidy();css(SIDE2);srcMark();guide(true)}},
J:{t:'組合せ: 開くと作り方と最近の物。読み方は 1 行、列の行に見本の値、できあがりの表も下に出す',f(){tidy();vals();srcMark();guide(true)}},
K:{t:'組合せ: 開くと表 → 選ぶと編集。読み方は 1 行、列とできあがりを左右に並べる',f(){tidy();css(SIDE2);srcMark();wide()}},
};
return {P,use(k){if(k==='0')return;boxes('#lay-edit');boxes('#jn-edit');common();P[k].f();for(const n of ['layRenderList','jnRenderList'])try{window[n]()}catch{}}};
})();
