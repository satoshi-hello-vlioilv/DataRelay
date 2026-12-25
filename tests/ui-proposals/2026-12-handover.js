/* サーバー版へ、同じ PC のデスクトップ版の登録内容・共通設定・自動実行を移す画面の案。共通設定に欄を 1 つ足して撮る。
   use(案, 場面): 場面は 'first'（まだ移していない）・'try'（登録内容は持ってきた。自動実行はデスクトップ版で動いている）・
   'go'（デスクトップ版の自動実行を止めた）・'done'（サーバー版で自動実行を始めた）・'both'（両方で動いている）。件数は見本。
   1 回目 = A〜G（A〜E は並べ方と見せ方の違い。F は「どちらで動かすか」を選ばせる、G は 1 回押すだけで済ませ、例外だけ出す） */
window.HANDOVER=(()=>{
const I={pc:'M3 5h18v11H3zM8 20h8M12 16v4',srv:'M4 4h16v7H4zM4 13h16v7H4zM7.5 7.5h.01M7.5 16.5h.01M11 7.5h5M11 16.5h5',go:'M4 12h15M13 6l6 6-6 6',ok:'M5 12.5l4.5 4.5L19 7.5',warn:'M12 4l9 16H3zM12 10v4M12 17v.5',play:'M8 5v14l11-7z',stop:'M8 5v14M16 5v14',list:'M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01',clock:'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2',gear:'M4 7h10M18 7h2M4 17h2M10 17h10M16 4.5v5M8 14.5v5',box:'M4 8h16v12H4zM3 4h18v4H3zM10 12h4'};
const ic=(n,s=22)=>`<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${I[n]}"/></svg>`;
const css=`
.ho .sv-places li b i{margin-left:9px;font-style:normal}.ho .sv-row{margin-top:0}.ho .gap{height:14px}
.ho-steps{display:grid;gap:10px;margin:0;padding:0;list-style:none}.ho-steps>li{display:flex;gap:16px;padding:15px 13px 15px 17px;border:1px solid #d7e0e5;border-radius:11px;color:#566973;font-size:12.5px;line-height:1.6}.ho-steps i{display:grid;place-items:center;flex:none;width:28px;height:28px;border-radius:50%;background:#eceff1;color:#56646c;font-style:normal;font-weight:800;font-size:13px}.ho-steps>li>div{flex:1;min-width:0}.ho-steps b{display:block;font-size:14px;color:#17232d}.ho-steps .y i{background:#e2f2ea;color:#12694a}.ho-steps .on{border-color:#0b6577;box-shadow:inset 0 0 0 1px #0b6577;background:#eff7f8}.ho-steps .on i{background:#0b6577;color:#fff}.ho-steps .w{border-color:#e6c98a;background:#fffaf0;box-shadow:none}.ho-steps .w i{background:#fdecc8;color:#7a4b00}.ho-steps button{align-self:center}
.ho-two{display:grid;grid-template-columns:1fr 64px 1fr;align-items:stretch}.ho-two .ar{display:grid;place-items:center;color:#0b6577}.ho-card{padding:17px 18px;border:1px solid #d7e0e5;border-radius:12px}.ho-card.is-on{border-color:#0b6577;box-shadow:inset 0 0 0 1px #0b6577}.ho-card.is-bad{border-color:#d98b7e;background:#fffafa}.ho-card h3{display:flex;align-items:center;gap:10px;margin:0 0 12px;font-size:15px}.ho-card h3 svg{color:#5a7783}.ho-card dl{display:grid;grid-template-columns:auto 1fr;gap:7px 18px;margin:0;font-size:13px}.ho-card dt{color:#566973}.ho-card dd{margin:0;font-weight:700}.ho-run{display:inline-flex;align-items:center;gap:6px;padding:3px 10px;border-radius:6px;font-size:12.5px;font-weight:700;background:#eceff1;color:#56646c;font-style:normal}.ho-run.is-go{background:#e2f2ea;color:#12694a}.ho-run.is-bad{background:#fbe3df;color:#a5271a}
.ho-tb{width:100%;border-collapse:collapse;font-size:13px}.ho-tb th{padding:0 14px 9px;text-align:left;font-size:12px;color:#566973;border-bottom:1px solid #d7e0e5}.ho-tb td{height:44px;padding:0 14px;border-bottom:1px solid #e8eef1}.ho-tb td:first-child{font-weight:700}.ho-tb .n{color:#8aa0a9}
.ho-seg{display:grid;grid-template-columns:1fr 1fr;gap:12px}.ho-seg label{display:flex;gap:14px;align-items:flex-start;margin:0;padding:16px 18px;border:1px solid #d7e0e5;border-radius:12px;font-size:12.5px;font-weight:400;line-height:1.6;color:#566973}.ho-seg label.on{border-color:#0b6577;box-shadow:inset 0 0 0 1px #0b6577;background:#eff7f8}.ho-seg b{display:block;font-size:14.5px;color:#17232d}.ho-seg input{width:18px;height:18px;margin:2px 0 0;flex:none;accent-color:#0b6577}
.ho-wiz{position:fixed;inset:0;z-index:70;display:grid;place-items:center;background:#0c25348c}.ho-wiz>div{width:640px;border-radius:16px;background:#fff;box-shadow:0 28px 90px #0b253780;font-size:13px;overflow:hidden}.ho-wiz h2{margin:0;padding:18px 22px 14px;font-size:17px;border-bottom:1px solid #e2eaed}.ho-wiz .b{padding:18px 22px;line-height:1.7}.ho-wiz .f{display:flex;gap:9px;align-items:center;padding:13px 18px;border-top:1px solid #e2eaed;background:#f8fafb}.ho-wiz .f small{flex:1;color:#566973}`;
const btn=(t,k='')=>`<button type="button"${k?` class="${k}"`:''}>${t}</button>`;
const top=(t,p)=>`<div class="sv-top"><h2>${t}</h2><p>${p}</p></div>`,part=(t,s='')=>`<div class="sv-part"><h3>${t}</h3><small>${s}</small></div>`;
const band=(k,i,b,s,go='')=>`<div class="sv-mode ${k}">${ic(i)}<div><b>${b}</b><span>${s}</span></div>${go}</div>`;
const row=(i,b,s,go='',k='')=>`<li class="${k}">${ic(i)}<div><b>${b}</b><small>${s}</small></div>${go}</li>`,rows=x=>`<ul class="sv-places">${x}</ul>`;
const T='デスクトップ版から移す',P='この PC のデスクトップ版の設定を、サーバー版へ持ってきます。デスクトップ版の設定は変わりません';
const NUM='対象 24・予定 9・読取マスタ 3・結合マスタ 2・クエリ 1',HOW='止め方: デスクトップ版の画面の上の「自動実行を1時間止める」→「止める長さ」→「手で再開するまで」',HERE='止めると、ここが自動で変わります';
const OTHER='ほかの PC のデスクトップ版が動いているかは、ここからは分かりません。使っている PC があれば、その PC でも止めてください';
const desk=s=>s==='first'||s==='try'||s==='both',serv=s=>s==='done'||s==='both',moved=s=>s!=='first';
const run=(y,bad)=>`<i class="ho-run ${bad?'is-bad':y?'is-go':''}">${ic(y?'play':'stop',13)}${y?'動いています':'止めています'}</i>`;
const BRING='登録内容を持ってくる',START='サーバー版で自動実行を始める';
const say=(s,a=1)=>({
 first:band('','box','この PC に、デスクトップ版の設定があります',`${NUM}と、共通設定を持ってきます<br>サーバー版に同じ名前の対象があれば、置き換えます。自動実行は、まだ始まりません`,a?btn(BRING):''),
 try:band('is-open','clock','自動実行は、まだデスクトップ版で動いています',`サーバー版で 1 つ実行して確かめてから、デスクトップ版の自動実行を止めてください。${HERE}<br>${HOW}`),
 go:band('','play','サーバー版で、自動実行を始められます','デスクトップ版の自動実行は止まっています。始めると、9 件の予定がサーバー版で動きます',a?btn(START):''),
 done:band('is-ok','ok','自動実行は、サーバー版で動いています','9 件の予定が動きます。デスクトップ版の自動実行は止まっています'),
 both:band('is-bad','warn','同じ予定が、両方で動いています',`9 件が 2 回ずつ実行されます。どちらかを止めてください<br>${HOW}`,a?btn('サーバー版の自動実行を止める','secondary'):''),
}[s]);
const again=s=>s==='first'?'':row('box','登録内容',`12/25 16:20 に持ってきました・${NUM}`,btn('もう一度、持ってくる','secondary'));
const care=`<p class="sv-note">${OTHER}</p>`;
const V={
// 帯で「いまの状態と次にすること」を 1 つだけ出し、下に両方の様子を並べる
A:s=>top(T,P)+say(s)+part('いまの様子')+rows(row('pc','デスクトップ版の自動実行',desk(s)?'9 件の予定':'手で再開するまで止まっています',run(desk(s),s==='both'))+row('srv','サーバー版の自動実行',serv(s)?'9 件の予定':moved(s)?'持ってきた 9 件の予定は、まだ動きません':'まだ予定がありません',run(serv(s),s==='both'))+again(s))+care,
// 3 つの手順。いまの手順だけボタンが出る
B:s=>{let at={first:1,try:2,go:3,done:4,both:2}[s],st=(n,t,p,b='')=>`<li class="${n<at?'y':n===at?(s==='both'?'w':'on'):''}"><i>${n<at?ic('ok',16):n}</i><div><b>${t}</b>${p}</div>${n===at?b:n<at&&n===1?btn('もう一度、持ってくる','secondary'):''}</li>`;
 return top(T,P)+(s==='done'||s==='both'?say(s)+'<div class="gap"></div>':'')+`<ol class="ho-steps">${st(1,'登録内容と共通設定を持ってくる',at>1?`12/25 16:20 に持ってきました・${NUM}`:`${NUM}<br>サーバー版に同じ名前の対象があれば、置き換えます。自動実行は、まだ始まりません`,btn(BRING))}${st(2,'試してから、デスクトップ版の自動実行を止める',at>2?'止まっています':`サーバー版で 1 つ実行して確かめてから、デスクトップ版の自動実行を止めてください。${HERE}<br>${HOW}`)}${st(3,'サーバー版で自動実行を始める',at>3?'9 件の予定が動きます':'9 件の予定が、サーバー版で動くようになります',btn('自動実行を始める'))}</ol>`+care},
// 左にデスクトップ版、右にサーバー版。矢印で移る向きを見せる
C:s=>{let c=(i,t,on,n,bad)=>`<div class="ho-card ${bad?'is-bad':on?'is-on':''}"><h3>${ic(i,24)}${t}</h3><dl><dt>登録内容</dt><dd>${n}</dd><dt>自動実行</dt><dd>${run(on,bad)}</dd></dl></div>`;
 return top(T,P)+say(s)+`<div class="gap"></div><div class="ho-two">${c('pc','デスクトップ版',desk(s),'対象 24・予定 9',s==='both')}<div class="ar">${ic('go',34)}</div>${c('srv','サーバー版',serv(s),moved(s)?'対象 24・予定 9':'まだありません',s==='both')}</div>`+(moved(s)?part('持ってきた物')+rows(again(s)):'')+care},
// 比べる表と、下の 1 つのボタン
D:s=>{let r=(t,a,b)=>`<tr><td>${t}</td><td>${a}</td><td>${b}</td></tr>`,m=v=>moved(s)?v:'<span class="n">まだありません</span>';
 return top(T,P)+`<table class="ho-tb"><thead><tr><th style="width:34%"></th><th>デスクトップ版</th><th>サーバー版</th></tr></thead><tbody>${r('対象の登録','24 件',m('24 件'))}${r('自動実行の予定','9 件',m('9 件'))}${r('読取マスタ・結合マスタ・クエリ','6 件',m('6 件'))}${r('共通設定（出力先・RNE の場所など）','4 件',m('4 件'))}${r('自動実行',run(desk(s),s==='both'),run(serv(s),s==='both'))}</tbody></table><div class="gap"></div>`+say(s)+care},
// 小窓で順に進める
E:s=>{let w=(h,b,f,n)=>`<div class="ho-wiz sv"><div><h2>${h}</h2><div class="b">${b}</div><div class="f"><small>${n}</small>${f}</div></div></div>`;
 return top(T,P)+rows(row('box','この PC のデスクトップ版',NUM,btn(moved(s)?'続きから':'移し始める')))+care+({
 first:w('登録内容を持ってくる',`${NUM}と、共通設定を持ってきます。<br>サーバー版に同じ名前の対象があれば、置き換えます。自動実行は、まだ始まりません。`,btn('キャンセル','secondary')+btn(BRING),'1 / 3'),
 try:w('デスクトップ版の自動実行を止める',`サーバー版で 1 つ実行して、うまくいくか確かめてください。よければ、デスクトップ版の自動実行を止めます。<br>${HOW}`,btn('あとで','secondary')+btn('次へ'),'2 / 3・まだ動いています'),
 go:w('サーバー版で自動実行を始める','デスクトップ版の自動実行は止まっています。<br>始めると、9 件の予定がサーバー版で動きます。',btn('戻る','secondary')+btn('自動実行を始める'),'3 / 3'),
 done:'<div class="gap"></div>'+say('done'),both:'<div class="gap"></div>'+say('both')}[s])},
// どちらで動かすかを選ぶ
F:s=>{let o=(k,on,t,p,x='')=>`<label class="${on?'on':''}"><input type="radio" name="ho" ${on?'checked':''}><div><b>${t}</b>${p}${x}</div></label>`;
 return top('自動実行をどちらで動かすか','同じ予定が 2 回実行されないように、どちらか 1 つで動かします')+(s==='first'?say('first'):s==='both'?say('both'):s==='try'?band('is-open','clock','サーバー版に替えるには、先にデスクトップ版を止めてください',`${HOW}<br>${HERE}`):'')+(s==='go'||s==='done'?'':'<div class="gap"></div>')+`<div class="ho-seg">${o('d',s==='first'||s==='try','デスクトップ版で動かす',desk(s)?'いま 9 件の予定が動いています':'いまは止まっています')}${o('s',s!=='first'&&s!=='try','サーバー版で動かす',serv(s)?'いま 9 件の予定が動いています':moved(s)?'持ってきた 9 件の予定が動きます':'先に、登録内容を持ってきてください',s==='go'?`<div style="margin-top:10px">${btn('これに決める')}</div>`:'')}</div>`+(moved(s)?part('持ってきた物')+rows(again(s)):'')+care},
// 1 回押すだけ。あとは止まったのを見て、自動で切り替わる
G:s=>top(T,P)+({
 first:band('','box','デスクトップ版の仕事を、まるごとサーバー版へ移せます',`${NUM}と、共通設定を持ってきます<br>デスクトップ版の自動実行が止まったら、サーバー版で自動で始めます。それまでは、デスクトップ版で動き続けます`,btn('まるごと移す')),
 try:band('is-open','clock','デスクトップ版の自動実行が止まるのを、待っています',`止まると、サーバー版の自動実行が、自動で始まります<br>${HOW}`,btn('移すのをやめる','secondary')),
 go:band('','play','サーバー版で、自動実行を始めています','デスクトップ版の自動実行が止まったのを確かめました'),
}[s]||say(s))+(moved(s)?'<div class="gap"></div>'+rows(again(s)):'')+care,
};
function use(k,s){
 if(!document.getElementById('ho-css')){let c=document.createElement('style');c.id='ho-css';c.textContent=css;document.head.append(c)}
 setSchedPause({paused:!serv(s),since:'',until:'',jobs:9,rules:moved(s)?9:0});
 document.querySelectorAll('.ho-wiz').forEach(x=>x.remove());
 let p=document.querySelector('.settings-pane[data-cat="handover"]');
 if(!p){
  addPane('handover',T,'登録内容・自動実行');p=document.querySelector('.settings-pane[data-cat="handover"]');
  document.querySelector('.settings-navbtn[data-cat="handover"]').click();
 }
 p.innerHTML='<div class="ho">'+V[k](s)+'</div>';p.scrollTop=0;
 let w=p.querySelector('.ho-wiz');if(w)document.body.append(w);
}
/* 欄はまだ無いので、いまの欄の作りを写して足す */
const addPane=(cat,title,note)=>{
 let old=document.querySelector('.settings-navbtn[data-cat="actions"]'),b=old.cloneNode(true);b.dataset.cat=cat;b.classList.remove('on');b.querySelector('b').textContent=title;b.querySelector('small').textContent=note;b.querySelector('.sn-st').className='sn-st';b.querySelector('path').setAttribute('d','M3 4h10v8H3zM6 15h4M11 13v7h10v-8h-5M15 8h4v2');
 document.querySelector('.settings-navbtn[data-cat="bundle"]').before(b);
 let p=document.createElement('article');p.className='settings-pane sv';p.dataset.cat=cat;document.querySelector('.settings-pane[data-cat="bundle"]').before(p);bindSettingsNav();
};
return {use};
})();
