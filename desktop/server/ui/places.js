/* 共通設定の「読み書きできる場所」: 対象が使ってよいフォルダーを、管理する人が決める（places.rs）。
   上から、いまの状態 → 確かめる所（決めた場所の外を使う対象・見つからない場所）→ 使える場所 の順に並べる。
   押したら、その場で決まる。まちがえても、外を使う対象が「確かめる所」に出て、1 回で足し直せる。 */
if(SV.manage)(() => {
'use strict';
const I={dir:'M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z',warn:'M12 4l9 16H3zM12 10v4M12 17v.5',lock:'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3',open:'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 6.8-1.2'};
const ic=(n,s=19)=>`<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${I[n]}"/></svg>`;
const SHOWN=4;   // 名前を並べる対象の数。残りは数だけ
let pane,data;
async function load(p){pane=p;await show(()=>SV.ask('GET','places'))}
async function show(get){
 pane.querySelectorAll('button').forEach(b=>b.disabled=true);
 try{data=await get();draw();mark()}
 catch(x){if(!pane.querySelector('.sv-bad'))pane.innerHTML='<p class="sv-bad" role="alert"></p>';pane.querySelectorAll('button').forEach(b=>b.disabled=false);pane.querySelector('.sv-bad').textContent=x.message}
}
const todo=()=>data.broken||data.folders.length>0&&(data.outside.length>0||data.folders.some(f=>!f.there));
const mark=()=>SV.flag('places',todo());
const decide=folders=>show(()=>SV.ask('PUT','places',{folders}));
const chosen=()=>data.folders.map(f=>f.path),outside=()=>data.outside.map(o=>o.path);
const names=l=>l.slice(0,SHOWN).join('、')+(l.length>SHOWN?` ほか ${l.length-SHOWN} 件`:'');
const users=l=>l.length?`使っている対象: ${E(names(l))}`:'使っている対象はありません';
const leaf=p=>p.split(/[\\/]/).filter(Boolean).pop()||p;
/* 1 つ上の場所。ドライブや共有の一番上なら空 */
const above=p=>{let m=/^(.*[^\\/:])[\\/]+[^\\/]+[\\/]*$/.exec(p||'');return m&&!/^[\\/]{2}[^\\/]+$/.test(m[1])?m[1]:/^([a-z]:[\\/]|[\\/])(?=[^\\/])/i.exec(p||'')?.[1]||''};
const row=(kind,path,note,act)=>`<li class="${kind}">${ic(kind?'warn':'dir')}<div><b>${E(path)}</b><small>${note}</small></div>${act}</li>`;
const drop=i=>`<button type="button" class="sv-text" data-drop="${i}">外す</button>`;

function mode(out,lost){
 let n=data.folders.length,used=data.outside.length;
 if(data.broken)return ['is-bad','warn','場所の一覧が読めないため、どの対象も動きません','ファイル（places.json）が壊れています。決め直すと、また動きます',used?`いま使っている ${used} か所で決め直す`:''];
 if(!n)return ['is-open','open','いまは、どこでも読み書きできます',`編集する人は、サーバーから見えるファイルをすべて対象に使えます。${used?'絞っても、いまの対象はそのまま動きます':'絞るときは「＋ 場所を追加」から選びます'}`,used?`いま使っている ${used} か所に絞る`:''];
 let bad=[lost&&(n>1?`決めた ${n} か所のうち、${lost} か所は見つかりません`:'決めた場所が、見つかりません'),out&&(lost?'外を使っている対象もあります':'決めた場所の外を使っている対象があります')].filter(Boolean).join('。');
 return [bad?'is-open':'',bad?'warn':'lock',`${n} か所に絞っています${bad?`・確かめる所が ${out+lost} つあります`:''}`,bad||'対象は、この中のファイルだけを読み書きできます',out>1?`外の ${out} か所も、すべて使えるようにする`:''];
}
function draw(){
 let limited=data.folders.length>0,lost=limited?data.folders.filter(f=>!f.there):[],out=limited?data.outside:[];
 let [kind,icon,head,text,go]=mode(out.length,lost.length),at=f=>data.folders.indexOf(f),query=cfg?.jobs?.some(j=>j.source==='mquery');
 pane.innerHTML=`<div class="sv-top"><h2>読み書きできる場所</h2><p>対象が使えるフォルダーを決めます。アプリの出力先の既定は、決めなくても使えます</p><button type="button" class="secondary" data-add>＋ 場所を追加</button></div>
 <div class="sv-mode ${kind}">${ic(icon,22)}<div><b>${head}</b><span>${text}</span></div>${go?`<button type="button" data-all>${go}</button>`:''}</div><p class="sv-bad" role="alert"></p>
 ${out.length+lost.length?`<div class="sv-part"><h3>確かめる所</h3><small>${out.length+lost.length} か所</small></div><ul class="sv-places">
  ${out.map((o,i)=>row('is-out',o.path,`決めた場所の外なので、次の実行が失敗します。使っている対象: ${E(names(o.jobs))}`,`<button type="button"${out.length>1?' class="secondary"':''} data-allow="${i}">ここも使えるようにする</button>`)).join('')}
  ${lost.map(f=>row('is-out',f.path,`見つかりません。つながらない共有なら、戻れば使えます。もう使わないなら外してください・${users(f.jobs)}`,drop(at(f)))).join('')}</ul>`:''}
 ${limited&&data.folders.length>lost.length?`<div class="sv-part"><h3>使える場所</h3><small>この下のフォルダーも使えます</small></div><ul class="sv-places">${data.folders.filter(f=>f.there).map(f=>row('',f.path,users(f.jobs),drop(at(f)))).join('')}</ul>`
  :!limited&&data.outside.length?`<div class="sv-part"><h3>いま対象が使っている場所</h3><small>${data.outside.length} か所</small></div><ul class="sv-places">${data.outside.map(o=>row('',o.path,E(names(o.jobs)),'')).join('')}</ul>`:''}
 ${query?'<p class="sv-note">クエリの式が計算で作る場所は、ここには出ません。実行のときに止まったら、その場所を足してください。</p>':''}`;
 let on=(k,f)=>pane.querySelectorAll(`[data-${k}]`).forEach(b=>b.onclick=()=>f(b.dataset[k],b));
 on('all',()=>decide([...chosen(),...outside()]));
 on('allow',i=>decide([...chosen(),data.outside[i].path]));
 on('drop',(i,b)=>{let rest=chosen().filter((_,k)=>k!==Number(i));rest.length?decide(rest):ask(b.closest('li'),`「${chosen()[0]}」を外すと、どこでも読み書きできるようになります`,'最後の 1 か所です。別の場所に変えるときは、先に「＋ 場所を追加」で足してから外してください。','絞るのをやめる',()=>decide([]))});
 on('add',async()=>{
  let r=await(await fetch('/api/pick-folder',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({initial:data.outside[0]?.path||above(data.folders.find(f=>f.there)?.path),what:'使ってよいフォルダー',have:chosen(),asked:[...data.outside,...data.folders.filter(f=>f.there)].map(o=>({name:leaf(o.path),raw:o.path,n:o.jobs.length,pin:true}))})})).json();
  if(!r.path)return;
  let add=()=>decide([...chosen(),r.path]);
  // ドライブを丸ごと許すと、絞ったことにならない。わざとのとき（割り当てた共有など）だけ進めるように、1 度確かめる
  if(!SV.wholeDrive(r.path))return add();
  ask(pane.querySelector('.sv-mode'),`「${r.path}」は、ドライブ全体です`,'これでは、ほとんど絞れません。中のフォルダーを選ぶときは、「＋ 場所を追加」からやり直してください。','ドライブ全体を使えるようにする',add);
 });
}
/* 取り返しの付かないことではないが、起きることが思っているのと逆・大きいときだけ、その場で確かめる */
function ask(after,head,text,go,then){
 pane.querySelector('.sv-ask')?.remove();
 let z=document.createElement('div');z.className='sv-ask is-stop';
 z.innerHTML='<b></b><p></p><div class="sv-row"><span class="sp"></span><button type="button" class="secondary">キャンセル</button><button type="button" class="sv-go-stop"></button></div>';
 z.querySelector('b').textContent=head;z.querySelector('p').textContent=text;
 let [no,yes]=z.querySelectorAll('button');yes.textContent=go;no.onclick=()=>z.remove();yes.onclick=then;
 after.after(z);no.focus();
}
SV.addPane('places','読み書きできる場所','対象が使えるフォルダー',load,'actions');
// ほかの欄を見ているあいだも気づけるように、開いたときに札だけ付けておく
SV.ask('GET','places').then(j=>{data=j;mark()}).catch(()=>{});
})();
