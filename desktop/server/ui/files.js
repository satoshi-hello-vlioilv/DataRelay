/* サーバー版の「参照」: サーバーの中のファイル・フォルダーを選ぶ小窓。
   画面（static/app.js）は、窓の版と同じ問い合わせ（/api/pick-file・/api/pick-folder・/api/open-path）を送る。
   窓の版では Windows の選ぶ画面が答えるので、ここでは送る前に受け取り、小窓で選んだ物を同じ形で返す。呼ぶ側は変えなくてよい。
   中身を読むのはサーバー（files.rs）。フォルダーを選ぶときは、いま開いている場所がそのまま選ばれる物になる。
   場所は、上の「アドレス」にいつも出ていて、打ち込む・貼り付けることもできる。いま開けない場所も、確かめたうえでそのまま決められる。 */
(() => {
'use strict';
const I={dir:'M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z',doc:'M7 3h7l4 4v14H7zM14 3v4h4',up:'M12 19V6M6 12l6-6 6 6',find:'M11 5a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM16 16l4 4',pin:'M12 21s6-5.5 6-10.5a6 6 0 0 0-12 0C6 15.5 12 21 12 21zM12 12.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4z'};
const ic=(n,s=17)=>`<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${I[n]}"/></svg>`;
SV.wholeDrive=p=>/^([a-z]:)?[\\/]?$/i.test(p);   // D:\ や / （共有の一番上は、ドライブ全体ではない）
const FOLD=6;   // ファイルを選ぶとき、フォルダーが多いと一覧が下へ押し出されるので、ここまでを出して残りはたたむ（3 列 × 2 段）
const lower=s=>s.toLowerCase(),leaf=p=>p.split(/[\\/]/).filter(Boolean).pop()||p,tail=(p,n=25)=>p.length>n?'…'+p.slice(1-n):p;

/* 今日・昨日・月日。今年でなければ年も */
function when(t){
 if(!t)return '';let [d,h]=t.split(' '),day=n=>{let x=new Date(Date.now()-n*864e5);return `${x.getFullYear()}-${String(x.getMonth()+1).padStart(2,'0')}-${String(x.getDate()).padStart(2,'0')}`};
 return d===day(0)?`今日 ${h}`:d===day(1)?`昨日 ${h}`:d.slice(0,4)===day(0).slice(0,4)?`${d.slice(5).replace('-','/')} ${h}`:d.replace(/-/g,'/');
}
/* 左に出す場所: 共通設定の置き場と、（フォルダーを選ぶときだけ）ほかの対象の出力先。使っている対象の多い順 */
function placesOf(folder){
 let base=Object.entries(paths).filter(([k,a])=>a[1]==='folder'&&cfg?.[k]).map(([k,a])=>({name:a[0],raw:cfg[k],pin:true})),count=new Map();
 if(folder)for(const j of cfg?.jobs||[]){let p=j.output_folder||cfg.default_output_folder;if(p)count.set(p,(count.get(p)||0)+1)}
 return [...base,...[...count].sort((a,b)=>b[1]-a[1]).slice(0,30).map(([raw,n])=>({raw,n}))];
}
/* 管理する人が場所を決めていれば、その場所を先に並べる。使えない場所は、サーバーが道を返さない（files.rs） */
/* 同じ場所は 1 つにまとめる（書き方が違っても、サーバーが解いた道で見分ける） */
function merge(list,full){
 let seen=new Map();
 list.forEach((p,i)=>{let path=full[i],k=lower(path||'').replace(/[\\/]+$/,'');if(!path)return;let had=seen.get(k);if(had)had.n=(had.n||0)+(p.n||0);else seen.set(k,{...p,path,key:k,name:p.name||leaf(path)})});
 let all=[...seen.values()];return {pins:all.filter(p=>p.pin),used:all.filter(p=>!p.pin).sort((a,b)=>b.n-a.n).slice(0,5)};
}

/* asked … 左に並べる場所（無ければ、共通設定の置き場と、使える場所）。have … もう選んである場所（もう一度は選べない） */
function choose({initial='',types=null,what='',asked=null,have=[]}={},folder){
 let kinds=(types||[]).map(([name,pat])=>({name,exts:String(pat).split(';').map(x=>lower(x.trim().replace(/^\*/,''))).filter(x=>x&&x!=='.*')})),kind=kinds[0]||{name:'',exts:[]};
 let title=(what||kind.name&&kind.exts.length&&kind.name||(folder?'フォルダー':'ファイル'))+'を選ぶ',own=!asked;asked??=placesOf(folder);have=have.map(p=>lower(p));
 let now=null,places={pins:[],used:[]},picked='',find='',byName=false,wide=false,turn=0,answer='';
 let d=document.createElement('dialog');d.className='fpk';d.setAttribute('aria-labelledby','fpk-title');
 d.innerHTML=`<div class="modal"><div class="modalhead"><div><h2 id="fpk-title">${E(title)}</h2></div><small>サーバーの中の${folder?'フォルダー':'ファイル'}</small><button type="button" class="iconbtn" aria-label="閉じる">×</button></div>
  <div class="fpk-two"><aside class="fpk-side" aria-label="場所"></aside><section class="fpk-main"><form class="fpk-at"><label for="fpk-at">アドレス</label><input id="fpk-at" autocomplete="off" spellcheck="false" placeholder="例: C:\\Users\\名前\\Box\\控え　\\\\サーバー\\共有" title="${folder?'フォルダー':'フォルダーかファイル'}の場所を、打ち込むか貼り付けます"><button class="secondary">開く</button></form>
   <div class="fpk-bar"><button type="button" class="secondary fpk-up">${ic('up',14)}上へ</button><div class="fpk-trail"></div><label class="fpk-find">${ic('find',16)}<input type="search" placeholder="この中を名前で絞る" aria-label="この中を名前で絞り込む"></label></div><div class="fpk-note" role="status" hidden></div><div class="fpk-list"></div></section></div>
  <div class="modalfoot"><div class="fpk-now"><small></small><b></b></div><button type="button" class="secondary">キャンセル</button><button type="button" class="fpk-ok">${folder?'このフォルダーにする':'このファイルにする'}</button></div></div>`;
 let q=s=>d.querySelector(s),note=q('.fpk-note'),list=q('.fpk-list'),input=q('.fpk-find input'),bar=q('.fpk-at input'),ok=q('.fpk-ok');
 /* keep … 開けなかった場所。選ぶ物がそこで合っていれば、そのまま決められる（まだ無いフォルダー・つながっていない共有や同期フォルダー） */
 let lost='',say=(t,bad,keep='')=>{note.hidden=!t;note.textContent=t+(keep?'。合っていれば、このまま決められます（使うときに、サーバーからこの場所へつながることが要ります）':'');note.classList.toggle('is-bad',!!bad);lost=keep};
 let full=name=>now.at.endsWith(now.sep)?now.at+name:now.at+now.sep+name;

 async function open(at,keep,typed){
  let mine=++turn,slow=setTimeout(()=>{if(mine===turn)list.classList.add('is-slow')},250);
  try{
   let r=await fetch('/api/server/files',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({at,folder,exts:kind.exts,find:keep?find:'',places:now?undefined:asked.map(p=>p.raw)})}),got=await r.json().catch(()=>({}));
   if(mine!==turn)return;
   if(!r.ok)throw new Error(got.error||'開けませんでした');
   let first=!now;now=got;
   if(first){let r=own&&got.roots||[];places=merge([...r.map(p=>({name:leaf(p),raw:p,pin:true})),...asked],[...r,...(got.places||[])]);let k=lower(now.at),at=places.pins.findIndex(p=>p.key===k);if(at>0)places.pins.unshift(...places.pins.splice(at,1))}   // いまの場面の場所を先頭に
   if(first&&!own&&!at&&got.drives.length)return open(got.drives[0]);   // 場所を渡されて開くときは、アプリの置き場からは始めない（そこは選べない）
   if(!keep){find=input.value='';wide=false;picked=got.file||'';let gone=!got.there&&at;say(gone?`「${at}」は見つかりません`:'',false,typed&&gone||'');bar.value=gone&&typed?at:picked?full(picked):now.at}
   draw();if(!keep)list.scrollTop=0;let row=list.querySelector('[aria-pressed=true]');row?.scrollIntoView({block:'nearest'});if(first)(row||(folder?ok:bar)).focus();
  }catch(x){if(mine===turn){if(!now&&at){await open('');return say(x.message,true)}   // 最初の場所が読めなければ、アプリの置き場から探してもらう
   say(x.message.replace(/。$/,''),true,typed?at:'');if(!now){now={at:'',sep:'/',trail:[],drives:[],dirs:[],files:[],other:0,cut:0};draw()}else foot()}}
  finally{clearTimeout(slow);if(mine===turn)list.classList.remove('is-slow')}
 }
 function draw(){
  let key=lower(now.at).replace(/[\\/]+$/,''),here=p=>p.key===key?'aria-current="true"':'',pinned=[...places.pins,...places.used].some(p=>p.key===key);
  q('.fpk-side').innerHTML=`${places.pins.length?`<h3>よく使う場所</h3>${places.pins.map(p=>`<button type="button" data-at="${E(p.path)}" title="${E(p.path)}${p.n?`（${p.n} 件の対象の出力先）`:''}" ${here(p)}>${ic('pin',15)}<span>${E(p.name)}${p.n?`<em>${have.includes(p.key)?'追加済み':`${p.n} 件の対象`}</em>`:''}</span></button>`).join('')}`:''}
   ${places.used.length?`<h3>ほかの対象の出力先</h3>${places.used.map(p=>`<button type="button" data-at="${E(p.path)}" title="${E(p.path)}" ${here(p)}>${ic('dir',15)}<span>${E(p.name)}<em>${have.includes(p.key)?'追加済み':`${p.n} 件の対象`}</em><small>${E(tail(p.path))}</small></span></button>`).join('')}`:''}
   ${now.drives.length?`<h3>サーバーのドライブ</h3><p>${now.drives.map(x=>`<button type="button" data-at="${E(x)}" ${!pinned&&lower(now.at).startsWith(lower(x))?'aria-current="true"':''}>${E(x.replace(/\\$/,''))}</button>`).join('')}</p>`:''}`;
  let t=now.trail;q('.fpk-trail').innerHTML=t.map((x,i)=>i===t.length-1?`<b title="${E(now.at)}">${E(x.name)}</b>`:`<button type="button" data-at="${E(x.path)}">${E(x.name)}</button>`).join('<i aria-hidden="true">›</i>');q('.fpk-trail').scrollLeft=1e6;
  q('.fpk-up').disabled=t.length<2;q('.fpk-up').dataset.at=t.at(-2)?.path||'';
  rows();
 }
 function rows(){
  let hit=x=>!find||lower(x.name).includes(lower(find)),dirs=now.dirs.filter(hit),files=now.files.filter(hit),shown=folder||wide||find||dirs.length<=FOLD?dirs:dirs.slice(0,FOLD-1);
  if(byName)files=[...files].sort((a,b)=>a.name.localeCompare(b.name,'ja',{numeric:true}));
  let word=kind.exts.length?what||kind.name:'ファイル',other=kinds.find(k=>!k.exts.length),only=!folder&&kind.exts.length&&now.other&&other;
  list.innerHTML=`${dirs.length?`<h3>フォルダー<small>${dirs.length} 個・名前の順・押すと中を開きます</small></h3><div class="fpk-tiles">${shown.map(x=>`<button type="button" data-at="${E(full(x.name))}" title="${E(x.name)}">${ic('dir')}<span>${E(x.name)}<small>${E(when(x.at))}</small></span></button>`).join('')}${shown.length<dirs.length?`<button type="button" class="fpk-more">ほか ${dirs.length-shown.length} 個を出す</button>`:''}</div>`:folder?`<div class="fpk-empty">${ic('dir',30)}<p>${find?'この名前のフォルダーは、この中にありません':'この中に、フォルダーはありません'}</p>${find?'':`<small>${held()?'ここは、もう追加してあります':'ここでよければ、右下のボタンで決めてください'}</small>`}</div>`:''}
   ${folder?'':`<h3>${E(word)}<small>${files.length} 件・${byName?'名前の順':'新しい順'}</small>${files.length>1?`<button type="button" class="fpk-text" data-do="sort">${byName?'新しい順に並べる':'名前の順に並べる'}</button>`:''}${only?`<button type="button" class="fpk-text" data-do="all">ほかの種類も出す（${now.other} 件）</button>`:''}</h3>
   ${files.map(x=>`<button type="button" class="fpk-file" data-name="${E(x.name)}" aria-pressed="${x.name===picked}">${ic('doc')}<b>${E(x.name)}</b><span>${E(fmtBytes(x.size)||'0KB')}</span><span>${E(when(x.at))}</span></button>`).join('')||`<p class="fpk-none">${find?'この名前のファイルは、この中にありません。':'この中に、選べるファイルはありません。'}</p>`}`}
   ${now.cut?`<p class="fpk-none">数が多いので、あと ${now.cut.toLocaleString()} 個は出していません。名前で絞り込むと出ます。</p>`:''}`;
  foot();
 }
 // アドレスに打ち込んである、いま開いている所と違う場所。打ちかけの名前のサーバーを探しに行かないように、開くのは貼り付け・Enter・「開く」だけ。
 // ドライブや %名前% から始まらない物は、いま開いている場所の中と見る
 let clean=t=>t.trim().replace(/^"|"$/g,'').trim(),whole=t=>/^([\\/%~<]|[a-z]:)/i.test(t),same=(a,b)=>lower(a).replace(/[\\/]+$/,'')===lower(b).replace(/[\\/]+$/,'');
 let place=()=>{let t=clean(bar.value);if(!t||!now)return '';if(/^[a-z]:$/i.test(t))t+='\\';if(!whole(t))t=now.at?full(t):t;return same(t,now.at)||picked&&same(t,full(picked))?'':t};
 let held=()=>folder&&have.includes(lower(now.at));
 function foot(){
  // 場所を打ち込んであるあいだは、いま開いている場所ではなく、打ち込んだ場所へ進むボタンにする（別の物を決めてしまわない）
  let [k,v]=q('.fpk-now').children,typed=place(),what=typed||(folder?now.at:picked&&full(picked)),had=!typed&&held(),top=!typed&&!own&&!had&&SV.wholeDrive(now.at);
  k.textContent=lost||typed?'打ち込んだ場所':had?'もう追加してあるフォルダーです':top?'いまはドライブ全体です。中のフォルダーを開いて選びます':folder?'選んでいるフォルダー（いま開いている場所）':'選んでいるファイル';
  v.textContent=what||'一覧から選んでください';v.title=what;v.classList.toggle('is-none',!what);
  ok.textContent=lost?'このまま決める':typed?'この場所を開く':folder?'このフォルダーにする':'このファイルにする';ok.classList.toggle('secondary',top);ok.disabled=!what||had;
  list.querySelectorAll('.fpk-file').forEach(b=>b.setAttribute('aria-pressed',String(b.dataset.name===picked)));
 }
 let done=()=>{answer=folder?now.at:full(picked);d.close()};
 d.addEventListener('click',e=>{
  let b=e.target.closest('button');if(!b||b.disabled||b.closest('.fpk-at'))return;
  if(b.dataset.at)return open(b.dataset.at);
  if(b.dataset.name!==undefined){choice(b.dataset.name);return foot()}
  if(b.dataset.do==='sort'){byName=!byName;return rows()}
  if(b.dataset.do==='all'){kind=kinds.find(k=>!k.exts.length);return open(now.at,true)}
  if(b.classList.contains('fpk-more')){wide=true;return rows()}
  if(b===ok)return lost?(answer=lost,d.close()):place()?go():done();
  d.close();
 });
 list.addEventListener('dblclick',e=>{if(e.target.closest('.fpk-file')&&picked)done()});
 // ↑↓ で行を移る。Enter は、選んである行の上なら決める
 list.addEventListener('keydown',e=>{
  let b=e.target.closest('.fpk-file');if(!b)return;
  if(e.key==='Enter'&&b.dataset.name===picked){e.preventDefault();return done()}
  let to=e.key==='ArrowDown'?b.nextElementSibling:e.key==='ArrowUp'?b.previousElementSibling:null;
  if(to?.classList.contains('fpk-file')){e.preventDefault();to.focus();choice(to.dataset.name);foot()}
 });
 let choice=name=>{if(lost)say('');picked=name;bar.value=full(name)};
 let go=()=>{let at=place();if(at)open(at,false,true);else if(!clean(bar.value))bar.value=now.at};
 q('.fpk-at').onsubmit=e=>{e.preventDefault();go()};bar.onfocus=()=>bar.select();bar.oninput=()=>{say('');foot()};bar.addEventListener('paste',()=>setTimeout(()=>{if(whole(clean(bar.value)))go()}));
 // 絞り込みの欄へ場所を貼っても、アドレスとして開く
 input.addEventListener('paste',()=>setTimeout(()=>{let t=clean(input.value);if(/^([\\/]|[a-z]:[\\/])/i.test(t)){bar.value=t;input.value='';go()}}));
 let wait;input.oninput=()=>{say('');find=input.value.trim();clearTimeout(wait);if(now?.cut||now?.found)wait=setTimeout(()=>open(now.at,true),250);else rows()};
 hideWaiting();document.body.append(d);d.showModal();
 return new Promise(r=>{d.onclose=()=>{turn++;d.remove();r(answer)};open(initial)});
}

/* 「フォルダーを開く」は、サーバーの画面に開いても見えない。場所を写して、それを伝える */
async function copyPlace(path){
 await toClipboard(path);
 return `サーバーの中のフォルダーなので、ここからは開けません。場所をコピーしました: ${path}`;
}
const inner=window.fetch,reply=(v,status=200)=>new Response(JSON.stringify(v),{status,headers:{'Content-Type':'application/json'}});
window.fetch=async(url,o={})=>{
 if(o.method==='POST'&&['/api/pick-file','/api/pick-folder','/api/open-path'].includes(url)){
  let sent=JSON.parse(o.body||'{}');
  if(url==='/api/open-path')return sent.path?reply({ok:false,error:await copyPlace(sent.path)}):reply({ok:false,error:'出力先が指定されていません'},400);
  return reply({path:await choose(sent,url==='/api/pick-folder')});
 }
 return inner(url,o);
};
})();
