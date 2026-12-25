/* 共通設定の「デスクトップ版から移す」: サーバーの PC にあるデスクトップ版の登録内容・共通設定・自動実行を、サーバー版へ移す（core の handover.rs）。
   上から、いまの状態と次にすること → デスクトップ版とサーバー版の 2 枚のカード（自動実行が動いている側を濃くする）の順に並べる。
   どこまで進んだか（step）は中身が決める。デスクトップ版を止めたのは、開いているあいだ見に行って、画面を自動で進める。
   デスクトップ版が無い PC では、欄そのものを出さない。 */
if(SV.manage)(() => {
'use strict';
const ic=SV.ic;
let pane,now,brought,wait;
/* いま再開しても断られるあいだは、画面の上の「再開」を控えめにする（server.css） */
const mark=()=>{SV.flag('handover',now.step==='both');document.body.toggleAttribute('data-ho-hold',now.step==='try')};
async function show(get,quiet){
 clearTimeout(wait);
 if(!quiet)pane.querySelectorAll('button').forEach(b=>b.disabled=true);
 try{let was=JSON.stringify(now);now=await get();if(!quiet||was!==JSON.stringify(now))draw();mark()}
 catch(x){
  if(quiet)return again();
  if(!pane.querySelector('.sv-bad'))pane.innerHTML='<p class="sv-bad" role="alert"></p>';
  pane.querySelectorAll('button').forEach(b=>b.disabled=false);pane.querySelector('.sv-bad').textContent=x.message;
 }
 again();
}
const look=()=>SV.ask('GET','handover');
/* 確かめの途中（.sv-ask）の画面は描き直さない */
function again(){clearTimeout(wait);wait=setTimeout(()=>{if(!pane.isConnected||!pane.offsetParent)return;pane.querySelector('.sv-ask')||document.hidden?again():show(look,true)},3000)}
const time=t=>t.slice(5,16).replace('-','/').replace('T',' ');
const bring=()=>show(async()=>{
 brought=await SV.ask('POST','handover',{});
 let places=await SV.placesMark().catch(()=>null);
 brought.outside=places?.folders.length?places.outside.length:0;
 return look();
});
/* 自動実行を始める・止める。上の帯の「再開」と同じ道を通す */
const run=on=>show(async()=>{
 let r=await fetch('/api/schedule-pause',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({paused:!on})}),d=await r.json().catch(()=>({}));
 if(!r.ok)throw new Error(d.error||'自動実行を切り替えられませんでした');
 setSchedPause(d.pause);applyScheduleCells();
 return look();
});

/* デスクトップ版で押す順。サーバー版の画面にも同じ名前のボタンがあるので、どちらの窓で押すかを先に書く。もう一時停止中なら、窓の上には「止める長さ」が出ている */
const stop=d=>`この画面ではなく、<b class="ho-at">${ic('pc',15)}デスクトップ版の窓</b>で、上の${[...(d.until?[]:['自動実行を1時間止める']),'止める長さ','手で再開するまで'].map(x=>`「${x}」`).join('→')}の順に押す`;
const steps=(...l)=>`<ol class="ho-steps">${l.map(x=>`<li>${x}</li>`).join('')}</ol>`;
const count=l=>l.filter(x=>x[1]).map(x=>x.join(' ')).join('・');
const masters=d=>count([['読取マスタ',d.layouts],['結合マスタ',d.recipes],['クエリ',d.queries]]);
function band(){
 let d=now.desktop,n=now.server.rules,idle=d.runs&&!d.open;
 return {
  first:()=>d.jobs?['','box','デスクトップ版の設定を、サーバー版へ持ってこられます',`対象・予定・マスタ・クエリと、共通設定（出力先・RNE の場所など）を持ってきます<br>サーバー版に同じ名前の対象があれば、置き換えます。${d.runs||now.server.paused?'自動実行は、まだ始まりません':'予定は、持ってくるとすぐに動き始めます'}`,'<button type="button" data-bring>設定を持ってくる</button>']
   :['','box','デスクトップ版に、対象の登録がありません','移す物はありません',''],
  try:()=>['is-open','clock','サーバー版で試してから、デスクトップ版の自動実行を止めてください',steps('「対象ファイル」で 1 つ実行して、できたファイルを確かめる（デスクトップ版と同じ出力先に、上書きします）<button type="button" data-jobs>対象ファイルを開く</button>',stop(d))+(d.until?`デスクトップ版は一時停止中ですが、${time(d.until)} に動き出します。止めたままにすると、ここが自動で変わります`:'止めると、ここが自動で変わります'),''],
  go:()=>['','play','サーバー版で、自動実行を始められます',`始めると、${n} 件の予定がサーバー版で動きます${idle?'<br>デスクトップ版は、いま起動していないだけです。次に起動すると予定が動き出すので、もう起動しないか、起動したらすぐに止めてください':''}`,'<button type="button" data-run="1">サーバー版で自動実行を始める</button>'],
  done:()=>!n?['is-ok','ok','移し終えました','自動実行の予定は、ありません','']
   :idle?['is-open','warn','サーバー版で動いています。デスクトップ版は、もう起動しないでください',`起動すると、同じ予定が両方で動きます。起動したときは、${stop({...d,until:''}).replace('この画面ではなく、','')}と止まります`,'']
   :['is-ok','ok','自動実行は、サーバー版で動いています','移し終えました。デスクトップ版の自動実行は、止めたままにしてください',''],
  both:()=>['is-bad','warn','同じ予定が、両方で動いています。デスクトップ版を止めてください',`${stop(d)}<br>止めるまで、同じ予定が 2 回ずつ実行されます。すぐに止められないときは、先に右のボタンで、サーバー版を止めてください`,'<button type="button" class="secondary" data-run="">サーバー版の自動実行を止める</button>'],
 }[now.step]();
}
function cards(){
 let {desktop:d,server:s,step}=now,both=step==='both',moved=step!=='first';
 let run=(y,t)=>`<i class="ho-run ${both?'is-bad':y?'is-go':''}">${ic(y?'play':'pause',13)}${t||(y?'動いています':'止めています')}</i>`;
 let live=d.runs&&d.open&&!d.until,mine=!s.paused&&s.rules>0,none=['予定がありません','&nbsp;'];
 let card=(icon,name,y,list)=>`<div class="ho-card ${both?'is-bad':y?'is-on':''}"><h3>${ic(icon,24)}${name}</h3><dl>${list.map(([k,v,note])=>`<dt>${k}</dt><dd>${v}<small>${note}</small></dd>`).join('')}</dl></div>`;
 let auto=!d.rules?none:d.runs&&!d.open?[run(false,'起動していません'),'起動すると動き出します']:live?[run(true),`${d.rules} 件の予定`]:[run(false),d.until?`${time(d.until)} に動き出します`:'手で再開するまで'];
 let had=now.at?`${time(now.at)} に持ってきました${now.changed?'。そのあと、デスクトップ版で変わっています':''}`:'同じ名前の対象が、そろっています';
 return `<div class="ho-two">${card('pc','デスクトップ版',live,[['登録内容',`対象 ${d.jobs}・予定 ${d.rules}`,masters(d)||'&nbsp;'],['自動実行',...auto]])}
 <div class="ho-go ${both?'is-bad':''}">${ic(both?'warn':'go',both?28:34)}</div>
 ${card('srv','サーバー版',mine,[['登録内容',s.jobs?`対象 ${s.jobs}・予定 ${s.rules}`:'まだありません',moved?`${had}<button type="button" class="sv-text" data-again>${now.at?'もう一度、':'デスクトップ版から'}持ってくる</button>`:'&nbsp;'],
  ['自動実行',...(!s.rules?none:mine?[run(true),`${s.rules} 件の予定`]:[run(false),now.at?'持ってきた予定は、まだ動きません':'手で再開するまで'])]])}</div>`;
}
/* 持ってきた直後だけ、結果と、続けて見てほしい所を出す */
function result(){
 if(!brought)return '';
 let {added:a,replaced:r,notes,outside}=brought,row=(kind,icon,b,s,act='')=>`<li class="${kind}">${ic(icon)}<div><b>${b}</b><small>${s}</small></div>${act}</li>`;
 return `<div class="sv-part"><h3>持ってきた結果</h3></div><ul class="sv-places">${row('is-ok','ok',`対象 ${a.length+r.length} 件を持ってきました`,`追加 ${a.length}・置き換え ${r.length}。共通設定も、デスクトップ版にそろえました。Navigator の接続情報は移らないので、まだなら登録してください`,'<button type="button" class="secondary" data-link>接続を確かめる</button>')}
 ${outside?row('is-out','dir',`読み書きできる場所の外が、${outside} か所あります`,'使えるようにするまで、そこを使う対象は動きません','<button type="button" data-places>場所を確かめる</button>'):''}
 ${notes.length?row('is-out','warn',`確かめてほしい所が ${notes.length} 件あります`,notes.map(E).join('<br>')):''}</ul>`;
}
function draw(){
 let top='<div class="sv-top"><h2>デスクトップ版から移す</h2><p>サーバーの PC のデスクトップ版が対象です。デスクトップ版の設定は変えません</p></div>';
 if(!now.found||now.problem){pane.innerHTML=top+`<div class="sv-mode ${now.found?'is-open':''}">${ic(now.found?'warn':'pc',22)}<div><b>${now.found?'デスクトップ版の設定を読めません':'デスクトップ版は、見つかりません'}</b><span>${E(now.problem||'サーバーの PC に、デスクトップ版の設定がありません')}</span></div></div><p class="sv-bad" role="alert"></p>`;return}
 let [kind,icon,head,text,go]=band();
 pane.innerHTML=`${top}<div class="sv-mode ${kind}">${ic(icon,22)}<div><b>${head}</b><span>${text}</span></div>${go}</div><p class="sv-bad" role="alert"></p>
 ${cards()}${now.step==='try'||now.step==='go'?result():''}
 <p class="sv-care ho-care">${ic('many',16)}<span><b>ほかの PC のデスクトップ版は、ここからは見えません。</b>自動実行を使っている PC があれば、その PC でも止めてください。</span></p>`;
 let on=(k,f)=>{let b=pane.querySelector(`[data-${k}]`);if(b)b.onclick=()=>f(b)};
 on('bring',bring);on('run',b=>run(!!b.dataset.run));
 on('again',()=>SV.confirm(pane.querySelector('.ho-two'),'デスクトップ版から持ってきますか','同じ名前の対象と共通設定は、デスクトップ版の内容で置き換わります。サーバー版で直した所も、元に戻ります。サーバー版だけにある対象は、そのまま残ります。','置き換える',bring));
 for(let [k,cat] of [['places','places'],['link','conn']])on(k,()=>$(`#settings-nav [data-cat="${cat}"]`).click());
 on('jobs',()=>$('.appbar nav [data-p="jobs"]').click());
}
// デスクトップ版がある PC でだけ、欄を足す。ほかの欄を見ているあいだも、二重に動いていれば気づけるように札を付ける
look().then(j=>{
 if(!j.found)return;
 now=j;SV.addPane('handover','デスクトップ版から移す','登録内容・自動実行',p=>{pane=p;brought=null;show(look)});mark();
}).catch(()=>{});
})();
