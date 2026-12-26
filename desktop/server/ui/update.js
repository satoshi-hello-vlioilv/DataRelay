/* 共通設定の「バージョン情報」: 新しい版へ替える・前の版へ戻す（update.rs）。
   いちばん上の帯に、いまの様子と次にすることを 1 つだけ出す。公開されている版（GitHub の Releases）はサーバーが見に行き、ボタン 1 つで落として替える（releases.rs）。
   ほかの PC のブラウザーからも替えられる。ZIP は、どの画面へドラッグ&ドロップしても受け取る（この欄へ移り、替えるかを確かめる）。
   ダウンロードのフォルダーに新しい版の ZIP があれば、選ばなくても見つける。
   替えるのも戻すのも、このサーバーを起こし直す。ほかの PC の人も使えなくなるので、戻すときは、その場で確かめる（替えるときは帯に書いてある）。 */
if(SV.manage)(() => {
'use strict';
const ic=SV.ic,$pane=()=>$('.settings-pane[data-cat="version"]'),DAY=864e5;
let now,picked,box,wait,loading,open1=false,shelf={list:null,why:''};   // shelf … 公開されている版の一覧。list が null のあいだは、確かめている途中か、確かめられなかった（why）
const time=t=>t.slice(5,16).replace('-','/'),since=t=>Date.now()-new Date(t.replace(' ','T'));
const STOP='替えるあいだ（1 分ほど）は、ほかの PC からも使えません。終わったら、みなさんログインし直しになります';
const button=(k,t,sub)=>`<button type="button"${sub?' class="secondary"':''} data-${k}>${t}</button>`;
const last=ok=>now.last&&now.last.ok===ok&&since(now.last.at)<(ok?DAY:7*DAY)?now.last:null;
/* 替わらなかった版。もう一度落とした物が同じ版でも、同じ知らせのまま出す */
const failed=()=>{let l=last(false);return l&&l.to!==now.version&&(!next()||next().version===l.to)?l:null};
/* 自分で戻して離れた版は、もう勧めない（ZIP を選べば、また替えられる） */
const left=()=>now.last?.ok&&now.last.to===now.version?now.last.from:'';
const parts=v=>String(v||'').split(/[.\-]/).map(x=>/^\d+$/.test(x)?Number(x):0);
const newer=v=>newerThan(v,now.version),newerThan=(v,w)=>{let a=parts(v),b=parts(w);for(let i=0;i<Math.max(a.length,b.length);i++){let d=(a[i]||0)-(b[i]||0);if(d)return d>0}return false};
/* 次に替える版: 選んだ・落とした ZIP → 公開されているいちばん新しい版 → ダウンロードのフォルダーの ZIP（公開されている版を確かめられないとき） */
const latest=()=>shelf.list?.[0]&&newer(shelf.list[0].version)?{...shelf.list[0],newer:1,release:true}:null;
const next=()=>picked||[latest(),now.here&&now.found].find(n=>n&&n.version!==left())||null;
const what=n=>n.release?{release:n.version}:{file:n.file};
/* これより前の版には、ほかの PC から替える仕組みが無い */
const REMOTE='2.262.0',alone=v=>!now.here&&newerThan(REMOTE,v)?'<br>この版には、ほかの PC から版を替える仕組みがありません。次に替えるときは、サーバーの PC の画面で行います':'';

function band(){
 let bad=failed(),n=next(),done=last(true);
 if(bad){return ['is-bad','warn',`${newer(bad.to)?'新しい版':'版'} ${E(bad.to)} が動かなかったので、${E(now.version)} に戻しました`,`${time(bad.at)}・いまは、替える前と同じように使えます。もう一度だめなら、このまま次の版を待ってください<br>理由: ${E(bad.why||'分かりません')}`,n?button('change','もう一度、替える',1):'']}
 if(n)return ['','up',n.newer<0?`${E(n.version)} は、いまの版より前の版です`:`新しい版 ${E(n.version)} があります`,`${E(n.title)}<br>${STOP}${alone(n.version)}`,button('change',n.newer<0?'この版へ替える':'新しい版へ替える')];
 if(done&&done.to===now.version)return ['is-ok','ok',newer(done.from)?`前の版 ${E(done.to)} に戻しました`:`新しい版 ${E(done.to)} に替わりました`,`${time(done.at)}・${E(done.from)} から。設定はそのまま使えます`,''];
 if(shelf.list)return ['is-ok','ok','いちばん新しい版を使っています','公開されている版を確かめました。新しい版が出ると、ここから替えられます',button('again','もう一度確かめる',1)];
 if(!shelf.why)return ['','down','新しい版があるかを、確かめています','GitHub の Releases（公開している場所）を見ています',''];
 return ['is-open','warn','新しい版があるかを、確かめられませんでした',`${E(shelf.why)}<br>DataRelay_v….zip を落としてあれば、この画面へドラッグ&ドロップしても替えられます`,button('again','もう一度確かめる',1)+button('pick','ZIP を選ぶ',1)];
}
function draw(){
 let [kind,icon,head,text,go]=band(),mixed=now.kept.some(k=>newer(k.version)),rows=now.kept.map((k,i)=>`<li>${ic(newer(k.version)?'up':'back',22)}<div><b>${E(k.version)}<i class="sv-tag">${time(k.until)} まで使用</i></b><small>${E(k.title||'')}</small></div><button type="button" class="secondary" data-back="${i}">この版へ${newer(k.version)?'替える':'戻す'}</button></li>`);
 let more=(shelf.list||[]).filter(r=>r.version!==now.version&&r.version!==next()?.version&&!now.kept.some(k=>k.version===r.version));
 box.innerHTML=`<div class="sv-mode ${kind}">${ic(icon,22)}<div><b>${head}</b><span>${text}</span></div>${go}</div><p class="sv-bad" role="alert"></p>
 ${rows.length?`<div class="sv-part"><h3>${mixed?'前に使った版':'前の版へ戻す'}</h3><small>${mixed?'':'うまく動かないときに。'}設定は、いまのまま使います</small></div><ul class="sv-places">${rows.join('')}</ul>`:''}
 <details class="sv-shelf"${open1?' open':''}><summary>版や ZIP を選んで替える</summary>${more.length?`<ul class="sv-places">${more.map(r=>`<li>${ic(newer(r.version)?'up':'back',22)}<div><b>${E(r.version)}<i class="sv-tag">${E(r.at)}</i></b><small>${E(r.title)}</small></div><button type="button" class="secondary" data-get="${E(r.version)}">この版へ替える</button></li>`).join('')}</ul>`:''}<p class="sv-row">${button('pick','ZIP を選ぶ',1)}<a href="https://github.com/satoshi-hello-vlioilv/DataRelay/releases" target="_blank" rel="noopener" data-page>公開しているページを開く</a></p></details><div class="sv-part"><h3>更新履歴</h3></div>`;
 let on=(k,f)=>box.querySelectorAll(`[data-${k}]`).forEach(b=>b.onclick=()=>f(b.dataset[k],b));
 box.querySelector('.sv-shelf').ontoggle=e=>{open1=e.target.open};
 on('change',()=>change(what(next()),next().version));
 on('again',()=>{shelf={list:null,why:''};draw();look(true)});
 on('get',(v,b)=>SV.confirm(b.closest('li'),`${v} へ替えますか`,STOP+'。'+alone(v).replace('<br>','')+(alone(v)?'。':''),`${v} へ替える`,()=>change({release:v},v)));
 on('back',(i,b)=>{let v=now.kept[i].version,up=newer(v);SV.confirm(b.closest('li'),up?`${v} へ替えますか`:`${v} に戻しますか`,(up?STOP:STOP.replace('替える','戻す'))+'。',up?`${v} へ替える`:`${v} に戻す`,()=>change({version:v},v))});
 if(now.here)box.querySelector('[data-page]').onclick=e=>{e.preventDefault();SV.ask('POST','update-page').catch(say)};   // 窓の中では開かず、いつものブラウザーで開く
 on('pick',pick);
}
const say=x=>{box.querySelector('.sv-bad').textContent=x.message};
function mark(){let bad=failed(),n=next();SV.flag('version',!!bad||n?.newer>0,bad?'要対応':'新しい版',bad?'is-ng':'is-new')}
/* 選んだ・落とした ZIP の中身を見て、替えられるように出す */
function take(p){if(!p.newer)throw new Error(`いま動いている版と同じです（${p.version}）`);picked=p;now.last=null;draw()}
const open=()=>{nav.click();$('.appbar nav [data-p="paths"]').click()};
dropPlaces.push({
 on:e=>now&&!('svSwitch' in document.body.dataset)&&!$('.settings-pane.on[data-cat="bundle"]')?.offsetParent
  &&(!!$pane().offsetParent||[...e.dataTransfer.items].some(i=>i.type.includes('zip'))),
 title:'ここに落とすと、新しい版を読み込みます',note:'DataRelay_v….zip を、展開せずにそのまま。替えるかどうかは、このあと確かめます',
 take:bring});
async function bring(f){
  open();await loading;picked=null;box.innerHTML=`<div class="sv-mode" role="status"><i class="sv-spin"></i><div><b>${E(f.name)} を読んでいます</b><span>まだ、版は替わりません</span></div></div><p class="sv-bad" role="alert"></p>`;
  try{
   let r=await fetch('/api/server/update-drop',{method:'POST',headers:{'Content-Type':'application/zip'},body:f}),d=await r.json().catch(()=>({}));
   if(!r.ok)throw new Error(d.error||`読み込めませんでした（${r.status}）`);
   take(d);
  }catch(x){draw();say(x)}
}
/* ほかの PC から選ぶのは、その PC の中のファイル。サーバーへ送り、公開されている ZIP と同じかを確かめてもらう */
function pick(){
 if(now.here)return pickThere();
 let i=document.createElement('input');i.type='file';i.accept='.zip';i.onchange=()=>i.files[0]&&bring(i.files[0]);i.click();
}
async function pickThere(){
 let r=await(await fetch('/api/pick-file',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({what:'新しい版の ZIP',types:[['ZIP','*.zip']]})})).json();
 if(!r.path)return;
 try{take(await SV.ask('POST','update-look',{file:r.path}))}catch(x){say(x)}
}
/* 替える。答えが返るまでに、新しい版を試しに起こしている。返ったら、このサーバーは終わり、替わった版が続きをする */
async function change(what,version){
 clearTimeout(wait);
 let step=(head,text)=>{box.innerHTML=`<div class="sv-mode" role="status"><i class="sv-spin"></i><div><b>${head}</b><span>${text}</span></div></div><p class="sv-bad" role="alert"></p><div class="sv-part"><h3>更新履歴</h3></div>`};
 step(what.release?`版 ${E(version)} を落として、動くかを試しています`:`版 ${E(version)} が動くか、試しています`,'動くと分かるまで、いまの版は止めません。そのままお待ちください');
 try{await SV.ask('POST','update',what)}
 catch(x){picked=null;await load();return say(x)}
 sessionStorage.svMoved=version;document.body.dataset.svSwitch='';   // 「アプリが応答していません」は出さない
 step(`版 ${E(version)} に切り替えています`,'1 分ほどで、開き直します。動かなければ、いまの版に戻ります');
 let end=Date.now()+4*6e4;
 let look=async()=>{
  let r=await fetch('/api/server/me',{cache:'no-store'}).catch(()=>null);
  if(r?.status===401)return location.reload();   // 起こし直すとログインが切れる。つまり、替わった版が答えている
  if(Date.now()<end)return setTimeout(look,1000);
  say(new Error('時間がかかっています。サーバーの PC で、DataRelay を起動し直してください'));
 };
 setTimeout(look,1000);
}
async function load(){
 clearTimeout(wait);
 try{now=await SV.ask('GET','update');let p=$pane().querySelector('.panelhead p');p.textContent=`いまの版は ${now.version} です`;draw();mark()}catch(x){if(now)say(x)}
 if(!shelf.list)look();again();
}
/* 公開されている版を見る。サーバーが 1 時間は覚えているので、画面を開くたびに外へは聞かない */
async function look(again){
 try{shelf={list:(await SV.ask('GET','update-releases'+(again?'?again':''))).releases,why:''}}catch(x){shelf={list:null,why:x.message}}
 if(!now)return;mark();if(box.offsetParent&&!box.querySelector('.sv-ask,.sv-spin'))draw();
}
/* 落とし終わったら、画面を触らなくても出るようにする。確かめの途中（.sv-ask）は描き直さない */
function again(){clearTimeout(wait);if(!('svSwitch' in document.body.dataset))wait=setTimeout(()=>!box.offsetParent||document.hidden||box.querySelector('.sv-ask,.sv-spin')?again():refresh(),4000)}
async function refresh(){
 let was=JSON.stringify(now),got=await SV.ask('GET','update').catch(()=>null);
 if(got&&JSON.stringify(got)!==was&&!box.querySelector('.sv-ask,.sv-spin')){now=got;draw();mark()}
 again();
}
let p=$pane(),nav=$('#settings-nav .settings-navbtn[data-cat="version"]');
p.classList.add('sv','sv-ver');box=document.createElement('div');p.querySelector('.settings-block').before(box);
nav.querySelector('small').textContent='新しい版へ替える・前の版へ戻す';
nav.addEventListener('click',()=>loading=load());
// 開いたときに札を付け、替わった直後なら、どうなったかを知らせる
async function tell(){
 now=await SV.ask('GET','update');
 if(now.moving)return setTimeout(()=>tell().catch(()=>{}),1000);   // 替わった版が続けて動くかを、まだ見届けている
 mark();let l=now.last;if(!l||!(now.here||sessionStorage.svMoved===l.to)||since(l.at)>3*6e4||sessionStorage.svTold===l.at)return;
 sessionStorage.svTold=l.at;open();
}
tell().then(()=>look()).catch(()=>{});
})();
