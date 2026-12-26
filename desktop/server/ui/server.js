/* サーバー版だけの画面: 右上の「いま使っている人」、共通設定の「利用者」と「操作の記録」。
   デスクトップ版の画面（static/app.js）のあとに読み、そこの部品（$・E・postJson・bindSettingsNav）を使う。
   できることの判断はサーバー（roles.rs）がする。ここで隠すのは、使えない操作を見せないため（server.css）。 */
const SV={};   // サーバー版の部品どうしで使い回す物（files.js・take.js・network.js・places.js・handover.js・update.js）
(() => {
'use strict';
const API='/api/server/';
const role=document.body.dataset.svRole,manage=role==='manage';
const far='svFar' in document.body.dataset;   // ほかの PC から開いている
const mark=n=>[...String(n||'？').trim()][0];
const avatar=n=>`<span class="sv-av" aria-hidden="true">${E(mark(n))}</span>`;
async function ask(method,path,body){
 let r=await fetch(API+path,{method,cache:'no-store',headers:body?{'Content-Type':'application/json'}:{},body:body?JSON.stringify(body):undefined});
 let d=await r.json().catch(()=>({}));
 if(!r.ok)throw new Error(d.error||`うまくいきませんでした（${r.status}）`);
 return d;
}

SV.ask=ask;

/* ---- ログインが切れたら知らせる。編集の途中かもしれないので、勝手には読み直さない */
const plainFetch=window.fetch;
window.fetch=async(...a)=>{let r=await plainFetch(...a);if(r.status===401&&r.headers.get('X-DR-By')==='server')lost();seen(Number(r.headers.get('X-DR-Config')));if(r.headers.has('X-DR-Waiting'))someoneWaits(Number(r.headers.get('X-DR-Waiting')));return r};
/* 状態の答えに付いてくる設定の版が、読み込んだときと違えば、ほかの人の変更を取り込む。
   自分の変更と重なっていて取り込めなかったときは、10 秒おいて試し直す（毎秒は読みに行かない） */
let tried={rev:0,at:0};
function seen(rev){if(!rev||!cfgBase||rev===cfgBase.settings_revision||rev===tried.rev&&Date.now()-tried.at<10000)return;tried={rev,at:Date.now()};catchUp(rev).catch(()=>{})}
function lost(){
 if($('.sv-lost'))return;
 let d=document.createElement('div');d.className='sv-lost';d.setAttribute('role','alert');
 d.innerHTML='<b>ログインが切れました</b><span>続けるには、ログインし直してください</span><button type="button">ログインする</button>';
 d.querySelector('button').onclick=()=>location.reload();
 // 開いている小窓（dialog）より手前に出す
 (document.querySelector('dialog[open]')||document.body).append(d);
}

/* ---- 利用の申し込み: 許可を待っている人が居れば、どの画面に居ても上の帯と左の一覧で知らせる（管理する人だけ。数は状態の答えに付いてくる） */
let waits=0;
function someoneWaits(n,drawn){
 if(n===waits)return;waits=n;flag('people',n>0,`許可待ち ${n} 人`,'is-warn');
 let b=$('.sv-wait');if(!n)b?.remove();
 else{if(!b){b=document.createElement('button');b.type='button';b.className='ctl sv-wait';b.title='利用の申し込みが届いています。押すと、許可する画面を開きます';b.onclick=()=>{side={at:'add'};openSettingsPane('people')};$('#page-name').after(b)}b.innerHTML=SV.ic('who',15)+`<span>許可待ち ${n} 人</span>`}
 // 直している途中の欄を、読み直しで消さない
 if(!drawn&&pane?.isConnected&&pane.offsetParent&&!pane.querySelector('.sv-side')?.contains(document.activeElement))loadPeople(pane);
}

/* ---- 右上: いま使っている人 */
function meMenu(me){
 if(me.local&&me.window)return exitButton();   // 窓の前の人は、いつもサーバー本体。名前は出さず、窓のしまい方を出す
 let box=document.createElement('div');box.className='sv-me';
 box.innerHTML=`<button type="button" class="ctl" aria-haspopup="menu" aria-expanded="false">${avatar(me.name)}<span>${E(me.name)}</span>▾</button>
  <div class="sv-menu" role="menu" hidden><p>${E(me.name)}<small>${E([me.local?'サーバー本体':me.role_label,me.pc].filter(Boolean).join(' ・ '))}</small></p>${me.local?'':'<button type="button" role="menuitem" data-do="password">パスワードを変える</button>'}<button type="button" role="menuitem" data-do="logout">ログアウト</button></div>`;
 let [btn,menu]=box.children,open=dropDown(box,btn,menu);
 menu.onclick=async e=>{
  let to=e.target.closest('[data-do]')?.dataset.do;if(!to)return;open(false);
  if(to==='password')return passwordDialog();
  await plainFetch('/logout',{method:'POST'});location.href='/';
 };
 $('.appbar-tools').append(box);
}
/* ---- 右上（サーバーの PC の窓だけ）: 窓をしまう・終える。▾ で選んだ方が、次からボタンの動きになる。
   はじめは「タスクトレイへ」。終えると、ほかの PC の人も使えなくなるため */
const EXIT={
 tray:['タスクトレイへ','タスクトレイに入れる','窓を画面右下の通知領域にしまいます。サーバーは動き続け、自動実行も、ほかの PC からの利用もそのままです','M12 4v9M8 9.5l4 4 4-4M4 16v3.5h16V16',()=>ask('POST','hide').catch(x=>toast(x.message))],
 quit:['終了','終了する','サーバーを終えます。ほかの PC からも使えなくなり、自動実行も止まります（このあと確かめます）','M12 3.5v8M6.8 6.3a7.5 7.5 0 1 0 10.4 0',()=>plainFetch('/api/shutdown-app',{method:'POST'})]};   // 確かめるのは窓（window.rs の quit）
function exitButton(){
 let box=document.createElement('div'),mode=localStorage.svExit==='quit'?'quit':'tray';box.className='sv-exit';
 let svg=(d,s)=>`<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${d}"/></svg>`;
 box.innerHTML=`<button type="button" class="ctl"></button><button type="button" class="ctl" aria-haspopup="menu" aria-expanded="false" title="しまう・終えるを選びます" aria-label="しまう・終えるを選ぶ">${svg('M6 9.5l6 6 6-6',12)}</button>
  <div class="sv-menu" role="menu" hidden>${Object.entries(EXIT).map(([k,[,name,note]])=>`<button type="button" role="menuitemradio" data-do="${k}"><b>${name}</b><small>${note}</small></button>`).join('')}</div>`;
 let [go,more,menu]=box.children;
 let paint=()=>{go.innerHTML=svg(EXIT[mode][3],15)+`<span>${EXIT[mode][0]}</span>`;go.title=EXIT[mode][2];menu.querySelectorAll('button').forEach(b=>b.setAttribute('aria-checked',String(b.dataset.do===mode)))};
 dropDown(box,more,menu);paint();go.onclick=()=>EXIT[mode][4]();
 menu.onclick=e=>{let b=e.target.closest('[data-do]');if(!b)return;mode=localStorage.svExit=b.dataset.do;paint();menu.hidden=true;more.setAttribute('aria-expanded','false');EXIT[mode][4]()};
 $('.appbar-tools').append(box);
}
/* 押すと開き、外を押すか Esc で閉じる */
function dropDown(box,btn,menu){
 let open=on=>{menu.hidden=!on;btn.setAttribute('aria-expanded',String(on));if(on)menu.querySelector('button').focus()};
 btn.onclick=()=>open(menu.hidden);
 document.addEventListener('click',e=>{if(!box.contains(e.target))open(false)});
 box.onkeydown=e=>{if(e.key==='Escape'&&!menu.hidden){open(false);btn.focus()}};
 return open;
}
function passwordDialog(){
 let d=document.createElement('dialog');d.className='sv-dialog';
 d.innerHTML=`<form class="modal sv"><div class="modalhead"><div><h2>パスワードを変える</h2></div><button type="button" class="iconbtn" aria-label="閉じる">×</button></div>
  <div class="modalbody"><label class="sv-field">いまのパスワード<input name="current" type="password" autocomplete="current-password" required></label>
  <label class="sv-field">新しいパスワード（8 文字以上）<input name="new" type="password" autocomplete="new-password" minlength="8" required></label>${far?'<p class="sv-note">通信はまだ暗号化していません。Windows など、ほかで使っているパスワードは使わないでください。</p>':''}<p class="sv-bad" role="alert"></p></div>
  <div class="modalfoot"><button type="button" class="secondary">キャンセル</button><button>変える</button></div></form>`;
 let f=d.querySelector('form'),bad=d.querySelector('.sv-bad');
 d.querySelectorAll('button[type=button]').forEach(b=>b.onclick=()=>d.close());
 d.onclose=()=>d.remove();
 f.onsubmit=async e=>{e.preventDefault();try{await ask('POST','password',{current:f.elements.current.value,new:f.elements.new.value});d.close();saveState('パスワードを変えました')}catch(x){bad.textContent=x.message}};
 document.body.append(d);d.showModal();
}

/* ---- 共通設定の欄を足す */
const ICON={handover:'M3 4h10v8H3zM6 15h4M11 13v7h10v-8h-5M15 8h4v2',network:'M2.5 6h11v8h-11zM6 18h4M8 14v4M16 9h5.5v9H16zM17.5 21h2.5',places:'M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5zM9 13.5l2 2 4-4',people:'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM2.5 20c.6-3.6 3-5.5 6.5-5.5s5.9 1.9 6.5 5.5M16 4.5a3.5 3.5 0 0 1 0 6.5M18 15c2 .7 3.2 2.3 3.5 5',actions:'M12 7v5l3.5 2M4 5v4h4M4.6 9A8.5 8.5 0 1 1 3.5 13'};
/* next … すぐ下に来る欄 */
function addPane(cat,title,note,load,next='bundle'){
 let b=document.createElement('button');b.type='button';b.className='settings-navbtn';b.dataset.cat=cat;
 b.innerHTML=`<i class="settings-badge" aria-hidden="true"><svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="${ICON[cat]}"/></svg></i><span class="settings-navtext"><b>${title}</b><small>${note}</small></span><span class="sn-st"></span>`;
 $(`#settings-nav .settings-navbtn[data-cat="${next}"]`).before(b);
 let p=document.createElement('article');p.className='settings-pane sv';p.dataset.cat=cat;$(`.settings-pane[data-cat="${next}"]`).before(p);
 bindSettingsNav();b.addEventListener('click',()=>load(p));
}

/* 左の一覧の札（直す所があるときだけ出す。言葉と色は、ほかの欄と同じ） */
function flag(cat,on,text='要対応',kind='is-ng'){let b=$(`#settings-nav [data-cat="${cat}"]`),x=b.querySelector('.sn-st')||b.appendChild(document.createElement('span'));x.className='sn-st'+(on?' '+kind:'');x.textContent=on?text:''}

/* ---- 欄どうしで使い回す部品 */
const LINE={srv:'M4 4h16v7H4zM4 13h16v7H4zM7.5 7.5h.01M7.5 16.5h.01M11 7.5h5M11 16.5h5',go:'M4 12h15M13 6l6 6-6 6',play:'M8 5v14l11-7z',pause:'M8 5v14M16 5v14',clock:'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2',box:'M4 8h16v12H4zM3 4h18v4H3zM10 12h4',up:'M12 19V5M6 11l6-6 6 6',back:'M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3',down:'M12 4v11M7 11l5 5 5-5M5 20h14',ok:'M5 12.5l4.5 4.5L19 7.5',power:'M12 3v9M6.5 6.8a8 8 0 1 0 11 0',dir:'M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z',warn:'M12 4l9 16H3zM12 10v4M12 17v.5',lock:'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3',who:'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4.5 20.5c.7-4 3.6-6 7.5-6s6.8 2 7.5 6',open:'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 6.8-1.2',pc:'M3 5h18v11H3zM8 20h8M12 16v4',many:'M2.5 6h11v8h-11zM6 18h4M8 14v4M16 9h5.5v9H16zM17.5 21h2.5',wall:'M4 5h16v14H4zM4 9.7h16M4 14.3h16M9 5v4.7M15 9.7v4.6M9 14.3V19'};
SV.ic=(n,s=19)=>`<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${LINE[n]}"/></svg>`;
/* 取り返しの付かないことではないが、起きることが思っているのと逆・大きいときだけ、その場で確かめる */
SV.confirm=(after,head,text,go,then)=>{
 after.closest('.sv').querySelector('.sv-ask')?.remove();
 let z=document.createElement('div');z.className='sv-ask is-stop';
 z.innerHTML='<b></b><p></p><div class="sv-row"><span class="sp"></span><button type="button" class="secondary">キャンセル</button><button type="button" class="sv-go-stop"></button></div>';
 z.querySelector('b').textContent=head;z.querySelector('p').textContent=text;
 let [no,yes]=z.querySelectorAll('button');yes.textContent=go;no.onclick=()=>z.remove();yes.onclick=then;
 after.after(z);no.focus();
};

SV.addPane=addPane;SV.flag=flag;SV.manage=manage;SV.far=far;

/* ---- 利用者: 左の表と、右の 1 か所（足す・直す・パスワードを渡す） */
let data={accounts:[],roles:[],me:null},side={at:'add'},pane=null;
const level=r=>data.roles.findIndex(x=>x.id===r),roleOf=r=>data.roles[level(r)]||{label:'',note:''};
const person=id=>data.accounts.find(a=>a.id===id);
const when=t=>t.replace(/-/g,'/'),lastLogin=a=>a.last_login?when(a.last_login.slice(0,16)):'まだ';
// 申し込んだときの名前は、一覧の名前と違うときだけ添える
const login=a=>a.login&&a.login.toLowerCase()!==a.name.toLowerCase()?a.login:'';
async function loadPeople(p){pane=p;try{data=await ask('GET','accounts');toWaiting();drawPeople()}catch(x){p.innerHTML=`<p class="sv-bad" role="alert">${E(x.message)}</p>`}}
/* 許可を待っている人が居れば、足す欄の代わりに、その人から */
function toWaiting(){let a=data.accounts.find(a=>a.waiting);if(a&&side.at==='add'&&!side.asked)side={at:'edit',id:a.id}}
function drawPeople(){
 data.accounts.sort((a,b)=>b.waiting-a.waiting);
 let live=data.accounts.filter(a=>a.active).length,wait=data.accounts.filter(a=>a.waiting).length,off=data.accounts.length-live-wait;someoneWaits(wait,true);
 pane.innerHTML=`<div class="sv-top"><h2>利用者</h2><p>利用中 ${live} 人${off?`・停止中 ${off} 人`:''}${wait?`・<b class="sv-waits">許可待ち ${wait} 人</b>`:''}${data.accounts.length?'。行を押すと、変更・停止・パスワードの付け直しができます':''}</p><button type="button" class="secondary" data-do="add" aria-pressed="${side.at==='add'}">＋ 利用者を追加</button></div>
 <div class="sv-two">${data.accounts.length?`<table class="sv-table sv-people"><thead><tr><th>名前</th><th>できること</th><th>いつ・どの PC から</th><th></th></tr></thead><tbody>${data.accounts.map(row).join('')}</tbody></table>`:'<p class="empty">まだ利用者がいません。ほかの PC のブラウザーで開くと、利用を申し込む画面が出ます。ここで許可すると使えるようになります。右の欄から追加することもできます。</p>'}<div class="sv-side" aria-live="polite"></div></div>`;
 pane.querySelector('[data-do=add]').onclick=()=>go({at:'add',asked:true});
 pane.querySelectorAll('tr[data-id]').forEach(t=>{t.onclick=()=>go({at:'edit',id:t.dataset.id});t.onkeydown=e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();t.onclick()}}});
 drawSide();
}
const meter=l=>`<span class="sv-meter" aria-hidden="true">${data.roles.map((_,i)=>`<i class="${i<=l?'y':''}"></i>`).join('')}</span>`;
function row(a){
 let l=level(a.role),off=a.active||a.waiting?'':'is-off',sub=login(a),on=side.id===a.id?'on':'';
 return `<tr data-id="${E(a.id)}" class="${on}" tabindex="0" aria-label="${E(a.name)} を直す"><td class="${off}"><div class="sv-name">${avatar(a.name)}<span>${E(a.name)}${sub?`<small>${E(sub)}</small>`:''}</span>${a.id===data.me?'<b class="sv-tag">自分</b>':''}${off?'<b class="sv-tag is-stop">停止中</b>':''}</div></td>
 <td class="${off}">${a.waiting?'<b class="sv-tag is-wait">許可待ち</b>':`<span class="sv-role">${meter(l)}${E(roleOf(a.role).label)}</span>`}</td><td><small>${E(a.waiting?when(a.created_at.slice(0,16))+' に申し込み':a.last_login?lastLogin(a)+' に開いた':'まだ開いていません')}${a.pc?`<br>${E(a.pc)}`:''}</small></td><td>›</td></tr>`;
}
function go(to){side=to;drawPeople();pane.querySelector('.sv-side [autofocus]')?.focus()}
// kept … いまの役割（直すときだけ。どれから変えるのかが分かるように印を付ける）
const roleCards=(now,lock,kept)=>`<fieldset class="sv-roles" ${lock?'disabled':''}><legend>できること</legend>${data.roles.map((r,i)=>`<label><input type="radio" name="role" value="${r.id}" ${r.id===now?'checked':''}><span><b>${E(r.label)}${r.id===kept?' <em class="sv-tag">いま</em>':''}</b>${E(r.note)}</span>${meter(i)}</label>`).join('')}</fieldset>`;
const drawSide=()=>({add:sideAdd,edit:sideEdit,given:sideGiven})[side.at](pane.querySelector('.sv-side'));
/* 送って、読み直して、次の欄へ。だめなら、その欄に理由を出す */
async function send(box,method,path,body,next){
 box.querySelectorAll('button').forEach(b=>b.disabled=true);
 try{let d=await ask(method,path,body);data=await ask('GET','accounts');go(next(d))}
 catch(x){box.querySelectorAll('button').forEach(b=>b.disabled=false);let bad=box.querySelector('.sv-bad');if(bad)bad.textContent=x.message}
}
function sideAdd(box){
 box.innerHTML=`<form><h3>利用者を追加</h3><label class="sv-field">名前<input name="name" maxlength="40" autocomplete="off" required autofocus></label>${roleCards('view')}
 <div class="sv-row"><p>最初のパスワードは、自動で作ります</p><span class="sp"></span><button type="button" class="sv-text" data-own>自分で決める</button></div>
 <label class="sv-field" data-pw hidden style="margin-top:12px">最初のパスワード（8 文字以上）<input name="password" type="text" autocomplete="off" minlength="8" spellcheck="false"></label>
 <p class="sv-bad" role="alert"></p><div class="sv-row"><button class="sv-wide">追加する</button></div></form>`;
 let f=box.firstElementChild,own=box.querySelector('[data-own]'),pw=box.querySelector('[data-pw]');
 own.onclick=()=>{pw.hidden=!pw.hidden;f.password.required=!pw.hidden;f.password.value='';own.textContent=pw.hidden?'自分で決める':'自動で作る';own.previousElementSibling.previousElementSibling.textContent=pw.hidden?'最初のパスワードは、自動で作ります':'最初のパスワードを、下に入れてください';if(!pw.hidden)f.password.focus()};
 f.onsubmit=e=>{e.preventDefault();send(box,'POST','accounts',{name:f.elements.name.value,role:f.elements.role.value,...(pw.hidden?{}:{password:f.password.value})},d=>({at:'given',id:d.account.id,password:d.password||f.password.value,more:true,what:`${roleOf(d.account.role).label}として追加しました`}))};
}
function sideGiven(box){
 let a=person(side.id);if(!a)return sideAdd(box);
 box.innerHTML=`<div class="sv-hd">${avatar(a.name)}<div><b>${E(a.name)}</b><small>${E(side.what)}</small></div></div><p><b>この名前とパスワードを、本人に渡してください</b></p>
 <dl class="sv-pw"><dt>名前</dt><dd>${E(a.name)}</dd><dt>パスワード</dt><dd><code>${E(side.password)}</code></dd></dl><button type="button" class="sv-wide" data-copy autofocus>名前とパスワードをコピー</button><p class="sv-once"><b>閉じると、もう表示できません。</b>忘れたときは「パスワードを付け直す」で作り直せます。</p>
 <div class="sv-row"><button type="button" class="secondary" data-close>閉じる</button>${side.more?'<span class="sp"></span><button type="button" class="secondary" data-more>続けて追加する</button>':''}</div>`;
 let copy=box.querySelector('[data-copy]');
 copy.onclick=async()=>{let text=`名前: ${a.name}\nパスワード: ${side.password}`;
  copy.textContent=await toClipboard(text)?'コピーしました':'コピーできませんでした。上の字を選んで写してください'};
 box.querySelector('[data-close]').onclick=()=>go({at:'edit',id:a.id});
 if(side.more)box.querySelector('[data-more]').onclick=()=>go({at:'add'});
}
/* 申し込みを許可する・断る */
function sideAllow(box,a){
 let path='accounts/'+a.id;
 box.innerHTML=`<div class="sv-hd">${avatar(a.name)}<div><b>${E(a.name)}</b><small>${E([login(a),a.pc].filter(Boolean).join(' ・ '))}</small></div></div><p class="sv-hint is-care">${SV.ic('warn',16)}<span>本人の申し込みか、<b>声をかけて確かめてから</b>許可してください</span></p>
 <form><label class="sv-field">一覧に出す名前（例: 田中 圭）<input name="name" maxlength="40" autocomplete="off" required value="${E(a.name)}"></label>${roleCards('view')}
 <div data-ask></div><p class="sv-bad" role="alert"></p><div class="sv-row sv-acts"><button type="button" class="sv-stop" data-no>断る</button><span class="sp"></span><button data-yes></button></div></form>`;
 let f=box.querySelector('form'),yes=box.querySelector('[data-yes]'),z=box.querySelector('[data-ask]'),acts=box.querySelector('.sv-acts');
 let say=()=>{yes.textContent=`「${roleOf(f.elements.role.value).label}」で許可する`};say();f.querySelectorAll('[name=role]').forEach(r=>r.onchange=say);
 f.onsubmit=e=>{e.preventDefault();send(box,'PUT',path,{name:f.elements.name.value,role:f.elements.role.value,active:true},d=>({at:'edit',id:a.id,just:`「${roleOf(d.account.role).label}」で許可しました`}))};
 box.querySelector('[data-no]').onclick=()=>{
  z.className='sv-ask is-stop';z.innerHTML='<b>この申し込みを断る</b><p>一覧から消え、本人には断られたと伝わります。</p><p>本人は、もう一度申し込めます。</p><div class="sv-row"><span class="sp"></span><button type="button" class="secondary">キャンセル</button><button type="button" class="sv-go-stop">断る</button></div>';acts.hidden=true;
  let [no,go]=z.querySelectorAll('button');no.onclick=()=>{z.className='';z.innerHTML='';acts.hidden=false};go.onclick=()=>send(box,'DELETE',path,null,()=>({at:'add'}));no.focus();
 };
}
function sideEdit(box){
 let a=person(side.id);if(!a){side={at:'add'};return sideAdd(box)}
 if(a.waiting)return sideAllow(box,a);
 let me=a.id===data.me,path='accounts/'+a.id,same=()=>({at:'edit',id:a.id});
 box.innerHTML=`<div class="sv-hd">${avatar(a.name)}<div><b>${E(a.name)}</b><small>${E([login(a),a.last_login?`${lastLogin(a)} に開いた`:'まだ開いていません',a.pc].filter(Boolean).join(' ・ '))}</small></div><button type="button" class="sv-text" data-name>名前を直す</button></div>
 <form data-nameform hidden><label class="sv-field">名前<input name="name" maxlength="40" autocomplete="off" required value="${E(a.name)}"></label><div class="sv-row" style="margin:0 0 16px"><span class="sp"></span><button type="button" class="secondary" data-cancel>キャンセル</button><button>この名前にする</button></div></form>
 ${side.just?`<div class="sv-just" role="status">${SV.ic('ok',17)}<b>${E(side.just)}</b>${data.accounts.some(x=>x.waiting)?'<button type="button" class="sv-text" data-next>次の申し込みへ</button>':''}</div>`:''}${roleCards(a.role,me||!a.active,a.role)}${me?'<p style="margin-top:9px">自分の役割は変えられません（自分を締め出さないため）。ほかの管理する人か、サーバー本体で変えてください。</p>':''}
 <div data-ask></div><p class="sv-bad" role="alert"></p>
 <div class="sv-row sv-acts" data-acts>${a.active?`<button type="button" class="secondary" data-reset>パスワードを付け直す</button><span class="sp"></span>${me?'':'<button type="button" class="sv-stop" data-stop>利用を停止する</button>'}`:'<button type="button" data-back>利用を再開する</button><span class="sp"></span><button type="button" class="sv-stop" data-remove>一覧から消す</button>'}</div>`;
 let q=s=>box.querySelector(s),on=(s,f)=>{let b=q(s);if(b)b.onclick=f},acts=q('[data-acts]');
 // 起きることを書いて、1 段確かめる
 let confirm=(head,text,ok,stop,run,cancel)=>{
  let z=q('[data-ask]');z.className='sv-ask'+(stop?' is-stop':'');z.innerHTML=`<b>${E(head)}</b>${text.map(t=>`<p>${E(t)}</p>`).join('')}<div class="sv-row"><span class="sp"></span><button type="button" class="secondary">キャンセル</button><button type="button" class="${stop?'sv-go-stop':''}">${E(ok)}</button></div>`;
  let [no,yes]=z.querySelectorAll('button');acts.hidden=true;
  no.onclick=()=>{z.className='';z.innerHTML='';acts.hidden=false;cancel?.()};yes.onclick=run;no.focus();
 };
 on('[data-next]',()=>go({at:'edit',id:data.accounts.find(x=>x.waiting).id}));
 on('[data-name]',()=>{q('[data-nameform]').hidden=false;q('[data-nameform] input').select()});
 on('[data-cancel]',()=>{q('[data-nameform]').hidden=true});
 q('[data-nameform]').onsubmit=e=>{e.preventDefault();send(box,'PUT',path,{name:e.target.elements.name.value},same)};
 box.querySelectorAll('[name=role]').forEach(r=>r.onchange=()=>{
  let to=roleOf(r.value),back=()=>{box.querySelector(`[name=role][value="${a.role}"]`).checked=true};
  if(r.value===a.role){q('[data-ask]').querySelector('button')?.click();return}
  let up=level(r.value)>level(a.role);
  confirm(`${a.name} さん: ${roleOf(a.role).label} → ${to.label}`,[up?`「${to.note}」まで、できるようになります。`:`できることが「${to.note}」までに減ります。`,'すぐに効きます。'],`${to.label}に変える`,false,()=>send(box,'PUT',path,{role:r.value},same),back);
  r.focus();
 });
 on('[data-reset]',()=>confirm(`${a.name} さんのパスワードを付け直す`,['いまのパスワードは使えなくなり、ログインも切れます。','新しいパスワードは、自動で作ります。'],'付け直す',false,()=>send(box,'PUT',path,{new_password:true},d=>({at:'given',id:a.id,password:d.password,what:'パスワードを付け直しました'}))));
 on('[data-stop]',()=>confirm(`${a.name} さんの利用を停止する`,['すぐにログインが切れ、入れなくなります。','記録は残り、いつでも戻せます。'],'停止する',true,()=>send(box,'PUT',path,{active:false},same)));
 on('[data-back]',()=>send(box,'PUT',path,{active:true},same));
 on('[data-remove]',()=>confirm(`${a.name} さんを一覧から消す`,['一覧から消すと、元に戻せません。','これまでの操作の記録は残ります。'],'一覧から消す',true,()=>send(box,'DELETE',path,null,()=>({at:'add'}))));
}

/* ---- サーバーの PC でだけ直せる所（断るのはサーバー）。中身は読めるように残し、押せなくして、訳を上に書く */
function hereOnly(box,head,why){
 if(!box)return;
 box.inert=true;box.classList.add('sv-shut');
 box.insertAdjacentHTML('beforebegin',`<div class="sv-mode sv-here">${SV.ic('pc',22)}<div><b>${head}</b><span>${why}</span></div></div>`);
}

/* ---- 操作の記録 */
// 対象は番号で残っているので、名前に直して見せる。今は無い対象は番号のまま。内部の道（/api/…）は出さない
function whom(t){
 let ids=t.startsWith('/')?(t.split(' ').slice(1).join(' ')+' '+t.split(' ')[0].split('/').pop()).split(/[ ,]+/):null;
 if(!ids)return t;
 return ids.map(i=>cfg?.jobs?.find(j=>j.id===i)?.name).filter(Boolean).join('、');
}
async function loadActions(p){
 let d;try{d=await ask('GET','actions')}catch(x){p.innerHTML=`<p class="sv-bad" role="alert">${E(x.message)}</p>`;return}
 p.innerHTML=`<div class="sv-top"><h2>操作の記録</h2><p>だれが・どの PC で・いつ・何をしたか。新しい順に 200 件まで。PC の名前は番号から調べた物で、変わっていることがあります</p></div>${d.actions.length?`<table class="sv-table sv-actions"><thead><tr><th style="width:150px">日時</th><th style="width:180px">だれが</th><th style="width:240px">何を</th><th style="width:90px">結果</th><th>相手</th></tr></thead><tbody>${d.actions.map(a=>`<tr><td><small>${E(when(a.at))}</small></td><td title="${E(a.from||'')}"><b>${E(a.who)}</b>${a.pc?`<small>${E(a.pc)}</small>`:''}</td><td>${E(a.act)}</td><td>${a.status<400?'できた':`<span class="sv-ng">${a.status===403?'断った':'できず'}</span>`}</td><td><small>${E(whom(a.target))}</small></td></tr>`).join('')}</tbody></table>`:'<p class="empty">まだ記録がありません。</p>'}`;
}

// ボタンのほかの入り口（行のダブルクリックなど）からも、使えない操作は始めない。訳を言葉で返す
const reach=['view','run','edit','manage'].indexOf(role),shut=(need,who,names)=>{if(reach<need)names.forEach(n=>{window[n]=()=>toast(`${who}だけです`)})};
shut(1,'実行できるのは、実行する人・編集する人・管理する人',['runJobs']);
shut(2,'対象を直せるのは、編集する人・管理する人',['openEditor','duplicateJob','deleteJob','setJobEnabled','setJobsEnabled']);
if(reach<1)window.pickRow=()=>{};   // 選んでも、できることが無い
// Navigator の接続情報を登録できるのは管理する人だけなので、ほかの人には最初の案内を出さない
if(!manage)loginAsked=true;
// パスワードを、暗号化していない通信に流さない（断るのはサーバー。site.rs の ONLY_HERE）
if(far){loginAsked=true;window.openLoginDialog=()=>toast('Navigator の接続情報は、サーバーの PC の画面で登録してください');hereOnly($('#api-fix .ar-fix-body'),'DLL の場所は、サーバーの PC の画面で変えます','サーバーと同じ権限で動く物なので、ほかの PC からは見るだけです。');$('#api-fix>summary span').textContent='いまの指定を見られます'}
if(manage){addPane('people','利用者','使う人と、できること',loadPeople);addPane('actions','操作の記録','だれが何をしたか',loadActions)}
// 編集する人には「まとめ」などの欄を出さないので、出ている最初の欄を開いておく
else $('#settings-nav .settings-navbtn[data-cat="bundle"]')?.click();
ask('GET','me').then(meMenu).catch(()=>{});
})();
