/* できたファイルを受け取る: 一覧の「操作」の列に「受け取る」を足す。
   1 つならその場で、2 つ以上（値ごと・同時出力の形式）なら小窓で、1 つずつかまとめて（ZIP）かを選ぶ。
   何を渡すかはサーバーが決める（take.rs）。ここから送るのは、対象・値・形式だけで、ファイルの場所は送らない。 */
(() => {
'use strict';
const FIND=12;   // これより多いと、名前で絞り込む欄を出す
const DL='<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 4v11M7 11l5 5 5-5M5 20h14"/></svg>';
const OK='<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>';
let have=null,box=null;
/* 受け取った物（この画面を開いているあいだ）。作り直されたら時刻が変わるので、印は消える */
const got=new Set(),key=(id,f)=>[id,f.value,f.format,f.at].join('\n');

/* ---- 一覧の行 */
colDef('action').lock=true;   // 受け取る入口なので、列ごと隠せないようにする
const role=document.body.dataset.svRole;
rowMore={width:role==='view'?66:174,reorder:role==='edit'||role==='manage',html:j=>`<span class="tk" data-take="${E(j.id)}">${slot(j.id)}</span>`};
function slot(id){
 let files=have?.[id],n=files?.length;
 if(!have)return '';
 if(!n)return '<small title="実行すると、ここから受け取れます">まだありません</small>';
 let done=files.every(f=>got.has(key(id,f))),old=n>1?oldOnes(files):[];
 let tip=[n>1?`${n} ファイル`:`${files[0].name}（${size(files[0].size)}）`,old.length?`うち ${old.length} つは、${oldDay(old)}の分です`:'',done?'受け取りました。もう一度押すと、受け取り直せます':''].filter(Boolean).join('\n');
 return `<button type="button" class="tk-btn ${done?'is-done':''}" title="${E(tip)}" ${n>1?'aria-haspopup="dialog"':''}>${done?OK+'受け取り済み':DL+'受け取る'}${n>1?`<em>${n} ファイル</em>`:''}</button>${old.length?`<small class="is-old">${old.length} つは${oldDay(old)}の分</small>`:''}`;
}
/* いちばん新しい物と、できた日が違う物（いまの実行では作られず、前の物が残っている） */
function oldOnes(files){let d=files.reduce((a,f)=>f.at>a?f.at:a,'').slice(0,10);return files.filter(f=>f.at.slice(0,10)!==d)}
function oldDay(old){let d=new Set(old.map(f=>day(f.at).split(' ')[0]));return d.size===1?[...d][0]:'前'}
const size=n=>fmtBytes(n)||'0KB';
const paint=()=>$$('#jobs-body .tk').forEach(s=>{let h=slot(s.dataset.take);if(s.dataset.now!==h){s.dataset.now=h;s.innerHTML=h}});
$('#jobs-body').addEventListener('click',e=>{
 let b=e.target.closest('.tk-btn');if(!b)return;
 let id=b.parentElement.dataset.take,files=have?.[id]||[];
 if(files.length>1)open(b,id);else take(b,{job:id});
});

/* ---- 読み直す: 実行が 1 件終わるごと・設定が変わったとき */
let mark='',turn=0;
async function load(){let mine=++turn;try{let d=await SV.ask('GET','outputs');if(mine===turn){have=d.jobs;paint()}}catch{if(mine===turn)mark=''}}
setInterval(()=>{
 let s=latestStatus||{},now=[s.run_id,!!s.running,s.queue_completed_ids?.length,s.queue_failed_ids?.length,cfgBase?.settings_revision].join();
 if(now!==mark&&cfgBase&&!document.hidden){mark=now;load()}
},500);

/* ---- 受け取る。先にサーバーで用意してもらい、だめなら理由を伝える（用意できてから、ブラウザーのダウンロードへ渡す） */
async function take(b,want){
 let slow=setTimeout(()=>b.classList.add('is-busy'),200);b.disabled=true;
 try{
  let d=await SV.ask('POST','take',want),a=document.createElement('a');
  a.href='/api/server/take?'+new URLSearchParams(want);a.download=d.name.split('/').pop();document.body.append(a);a.click();a.remove();
  (have?.[want.job]||[]).filter(f=>want.format===undefined||f.format===want.format&&f.value===want.value).forEach(f=>got.add(key(want.job,f)));
  paint();toast(`「${a.download}」を受け取りました。ふつうは、お使いの PC の「ダウンロード」フォルダーに入ります`);
 }catch(x){toast(x.message);load()}
 finally{clearTimeout(slow);b.disabled=false;b.classList.remove('is-busy')}
}

/* ---- 2 つ以上のとき */
const day=t=>{let d=new Date(),p=n=>String(n).padStart(2,'0'),k=n=>{let x=new Date(d.getFullYear(),d.getMonth(),d.getDate()-n);return `${x.getFullYear()}-${p(x.getMonth()+1)}-${p(x.getDate())}`},[a,h]=(t||'').split(' ');
 return !h?'':a===k(0)?`今日 ${h}`:a===k(1)?`昨日 ${h}`:`${(a.slice(0,4)===k(0).slice(0,4)?a.slice(5):a).replace(/-/g,'/')} ${h}`};
function open(b,id){
 box?.remove();
 let files=have[id],job=cfg.jobs.find(j=>j.id===id),newest=files.reduce((a,f)=>f.at>a?f.at:a,''),old=oldOnes(files),find='';
 box=document.createElement('div');box.className='tk-pop';box.popover='auto';box.setAttribute('role','dialog');box.setAttribute('aria-label',`${job?.name||''} のファイルを受け取る`);
 box.innerHTML=`<div class="tk-top"><b>${E(job?.name||'')}</b><small>${files.length} ファイル・${E(day(newest))} にできました${old.length?`（${old.length} つは${E(oldDay(old))}の分）`:''}</small>${old.length?`<p>まとめて受け取ると、${E(oldDay(old))}の分も入ります。</p>`:''}${files.length>FIND?'<input type="search" placeholder="名前で絞り込む" aria-label="名前で絞り込む">':''}</div><div class="tk-list"></div>
  <div class="tk-foot"><small>合計 ${size(files.reduce((a,f)=>a+f.size,0))}</small><button type="button" class="tk-all">${DL}まとめて受け取る（ZIP）</button></div>`;
 let list=box.querySelector('.tk-list'),rows=()=>{
  let hit=files.map((f,i)=>[f,i]).filter(([f])=>f.name.toLowerCase().includes(find));
  list.innerHTML=hit.map(([f,i])=>`<button type="button" class="tk-row" data-i="${i}" title="${E(f.name)}"><i class="src-tag">${E(FORMATS[f.format]?.name||f.format)}</i><b>${E(f.name)}</b>${old.length?`<small class="${old.includes(f)?'is-old':''}">${E(day(f.at))}</small>`:''}<small>${size(f.size)}</small><span class="${got.has(key(id,f))?'is-done':''}">${got.has(key(id,f))?OK+'受け取り済み':DL+'受け取る'}</span></button>`).join('')||'<p>この名前のファイルはありません。</p>';
 };
 rows();
 let q=box.querySelector('input');if(q)q.oninput=()=>{find=q.value.trim().toLowerCase();rows()};
 box.onclick=e=>{
  let r=e.target.closest('.tk-row'),all=e.target.closest('.tk-all');
  if(r){let f=files[r.dataset.i];take(r,{job:id,value:f.value,format:f.format}).then(()=>{rows();list.querySelector(`[data-i="${r.dataset.i}"]`)?.focus({preventScroll:true})})}
  else if(all)take(all,{job:id}).then(()=>box?.isConnected&&box.hidePopover());
 };
 b.setAttribute('aria-expanded','true');b.classList.add('is-open');
 box.addEventListener('toggle',e=>{if(e.newState==='closed'){b.setAttribute('aria-expanded','false');b.classList.remove('is-open');e.target.remove();if(document.activeElement===document.body)b.focus()}});
 document.body.append(box);box.showPopover();
 // 押したボタンのすぐ下。入らなければ上。どちらにも入らなければ、入る所まで縮める
 let at=b.getBoundingClientRect(),h=box.offsetHeight,below=innerHeight-at.bottom-46,above=at.top-56,up=h>below&&above>below;
 box.style.maxHeight=Math.max(below,above)+'px';box.style.left=Math.max(12,at.right-box.offsetWidth)+'px';
 if(up)box.style.bottom=innerHeight-at.top+6+'px';else box.style.top=at.bottom+6+'px';
 (q||list.querySelector('button')).focus({preventScroll:true});
}
})();
