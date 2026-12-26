/* 共通設定の「バージョン情報」: 新しい版へ替える・前の版へ戻す（update.rs）。
   いちばん上の帯に、いまの様子と次にすることを 1 つだけ出す。ダウンロードのフォルダーに新しい版の ZIP があれば、選ばなくても見つける。
   ZIP は、どの画面へドラッグ&ドロップしても受け取る（この欄へ移り、替えるかを確かめる）。
   替えるのも戻すのも、このサーバーを起こし直す。ほかの PC の人も使えなくなるので、戻すときは、その場で確かめる（替えるときは帯に書いてある）。 */
if(SV.manage)(() => {
'use strict';
const ic=SV.ic,$pane=()=>$('.settings-pane[data-cat="version"]'),DAY=864e5;
let now,picked,box,wait,loading;
const time=t=>t.slice(5,16).replace('-','/'),since=t=>Date.now()-new Date(t.replace(' ','T'));
const STOP='替えるあいだ（1 分ほど）は、ほかの PC からも使えません。終わったら、みなさんログインし直しになります';
const button=(k,t,sub)=>now.here?`<button type="button"${sub?' class="secondary"':''} data-${k}>${t}</button>`:'';
const there=t=>now.here?t:'切り替えは、サーバーの PC の画面で行ってください';
const last=ok=>now.last&&now.last.ok===ok&&since(now.last.at)<(ok?DAY:7*DAY)?now.last:null;
/* 替わらなかった版。もう一度落とした物が同じ版でも、同じ知らせのまま出す */
const failed=()=>{let l=last(false);return l&&l.to!==now.version&&(!next()||next().version===l.to)?l:null};
/* 自分で戻して離れた版は、もう勧めない（ZIP を選べば、また替えられる） */
const left=()=>now.last?.ok&&now.last.to===now.version?now.last.from:'';
const next=()=>picked||(now.found?.version===left()?null:now.found);
const parts=v=>String(v||'').split(/[.\-]/).map(x=>/^\d+$/.test(x)?Number(x):0);
const newer=v=>{let a=parts(v),b=parts(now.version);for(let i=0;i<Math.max(a.length,b.length);i++){let d=(a[i]||0)-(b[i]||0);if(d)return d>0}return false};

function band(){
 let bad=failed(),n=next(),done=last(true);
 if(bad){return ['is-bad','warn',`${newer(bad.to)?'新しい版':'版'} ${E(bad.to)} が動かなかったので、${E(now.version)} に戻しました`,`${time(bad.at)}・いまは、替える前と同じように使えます。もう一度だめなら、このまま次の版を待ってください<br>理由: ${E(bad.why||'分かりません')}`,n?button('change','もう一度、替える',1):button('page','ダウンロードのページを開く',1)]}
 if(n)return ['','up',n.newer<0?`${E(n.version)} は、いまの版より前の版です`:`新しい版 ${E(n.version)} があります`,`${E(n.title)}<br>${there(STOP)}`,button('change',n.newer<0?'この版へ替える':'新しい版へ替える')];
 if(done&&done.to===now.version)return ['is-ok','ok',newer(done.from)?`前の版 ${E(done.to)} に戻しました`:`新しい版 ${E(done.to)} に替わりました`,`${time(done.at)}・${E(done.from)} から。設定はそのまま使えます`,''];
 return ['','down','新しい版は、まだ見つかっていません',there('DataRelay_v….zip を、この画面へドラッグ&ドロップしてください。ダウンロードのフォルダーにあれば、自動で見つけます'),button('page','ダウンロードのページを開く')+button('pick','ZIP を選ぶ',1)];
}
function draw(){
 let [kind,icon,head,text,go]=band(),mixed=now.kept.some(k=>newer(k.version)),rows=now.kept.map((k,i)=>`<li>${ic(newer(k.version)?'up':'back',22)}<div><b>${E(k.version)}<i class="sv-tag">${time(k.until)} まで使用</i></b><small>${E(k.title||'')}</small></div>${now.here?`<button type="button" class="secondary" data-back="${i}">この版へ${newer(k.version)?'替える':'戻す'}</button>`:''}</li>`);
 box.innerHTML=`<div class="sv-mode ${kind}">${ic(icon,22)}<div><b>${head}</b><span>${text}</span></div>${go}</div><p class="sv-bad" role="alert"></p>
 ${rows.length?`<div class="sv-part"><h3>${mixed?'前に使った版':'前の版へ戻す'}</h3><small>${mixed?'':'うまく動かないときに。'}設定は、いまのまま使います</small></div><ul class="sv-places">${rows.join('')}</ul>`:''}<div class="sv-part"><h3>更新履歴</h3></div>`;
 let on=(k,f)=>box.querySelectorAll(`[data-${k}]`).forEach(b=>b.onclick=()=>f(b.dataset[k],b));
 on('change',()=>change({file:next().file},next().version));
 on('back',(i,b)=>{let v=now.kept[i].version,up=newer(v);SV.confirm(b.closest('li'),up?`${v} へ替えますか`:`${v} に戻しますか`,(up?STOP:STOP.replace('替える','戻す'))+'。',b.textContent,()=>change({version:v},v))});
 on('page',()=>SV.ask('POST','update-page').catch(say));
 on('pick',pick);
}
const say=x=>{box.querySelector('.sv-bad').textContent=x.message};
function mark(){let bad=failed(),n=next();SV.flag('version',!!bad||n?.newer>0,bad?'要対応':'新しい版',bad?'is-ng':'is-new')}
/* 選んだ・落とした ZIP の中身を見て、替えられるように出す */
function take(p){if(!p.newer)throw new Error(`いま動いている版と同じです（${p.version}）`);picked=p;now.last=null;draw()}
const open=()=>{nav.click();$('.appbar nav [data-p="paths"]').click()};
dropPlaces.push({
 on:e=>now?.here&&!('svSwitch' in document.body.dataset)&&!$('.settings-pane.on[data-cat="bundle"]')?.offsetParent
  &&(!!$pane().offsetParent||[...e.dataTransfer.items].some(i=>i.type.includes('zip'))),
 title:'ここに落とすと、新しい版を読み込みます',note:'DataRelay_v….zip を、展開せずにそのまま。替えるかどうかは、このあと確かめます',
 async take(f){
  open();await loading;picked=null;box.innerHTML=`<div class="sv-mode" role="status"><i class="sv-spin"></i><div><b>${E(f.name)} を読んでいます</b><span>まだ、版は替わりません</span></div></div><p class="sv-bad" role="alert"></p>`;
  try{
   let r=await fetch('/api/server/update-drop',{method:'POST',headers:{'Content-Type':'application/zip'},body:f}),d=await r.json().catch(()=>({}));
   if(!r.ok)throw new Error(d.error||`読み込めませんでした（${r.status}）`);
   take(d);
  }catch(x){draw();say(x)}
 }});
async function pick(){
 let r=await(await fetch('/api/pick-file',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({what:'新しい版の ZIP',types:[['ZIP','*.zip']]})})).json();
 if(!r.path)return;
 try{take(await SV.ask('POST','update-look',{file:r.path}))}catch(x){say(x)}
}
/* 替える。答えが返るまでに、新しい版を試しに起こしている。返ったら、このサーバーは終わり、替わった版が続きをする */
async function change(what,version){
 clearTimeout(wait);
 let step=(head,text)=>{box.innerHTML=`<div class="sv-mode" role="status"><i class="sv-spin"></i><div><b>${head}</b><span>${text}</span></div></div><p class="sv-bad" role="alert"></p><div class="sv-part"><h3>更新履歴</h3></div>`};
 step(`版 ${E(version)} が動くか、試しています`,'動くと分かるまで、いまの版は止めません。そのままお待ちください');
 try{await SV.ask('POST','update',what)}
 catch(x){picked=null;await load();return say(x)}
 document.body.dataset.svSwitch='';   // 「アプリが応答していません」は出さない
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
 again();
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
 mark();let l=now.last;if(!l||!now.here||since(l.at)>3*6e4||sessionStorage.svTold===l.at)return;
 sessionStorage.svTold=l.at;open();
}
tell().catch(()=>{});
})();
