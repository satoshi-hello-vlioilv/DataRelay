/* データマップ（2.266.0）: どんなデータを・どれだけ・どのくらいの頻度で作っているかを、1 枚で見せる。
   段＝頻度 ／ 四角の広さ＝大きさ（いまの大きさ・作った量を切り替え） ／ 色＝種類。3 つを別々の見せ方にして、読まずに見分けられるようにする。
   数えるのは DRMap.rows（画面に触らないので、node で確かめられる）、描くのはその下。
   材料は 2 つ: 日ごとの集計（/api/data-map）と、いまあるファイル（/api/server/outputs）。 */
const DRMap=(()=>{
/* 種類（色）。形式は 6 つあるが、色で見分けられるのは 3 つほどなので、使い道でまとめ、形式の名前は字で添える */
const KINDS=[{name:'データベース・分析',formats:['parquet','sqlite3','accdb']},{name:'文字のデータ',formats:['csv','txt']},{name:'表計算',formats:['xlsx']}];
const kindOf=f=>Math.max(0,KINDS.findIndex(k=>k.formats.includes(f)));
/* 段（頻度）。min は、1 日あたりの回数の下限 */
const LANES=[{name:'1 日に 10 回以上',min:9.5},{name:'1 日に数回',min:1.5},{name:'ほぼ毎日',min:.5},{name:'週に数回',min:1.5/7},{name:'週に 1 回ほど',min:.75/7},{name:'月に数回',min:1.5/30},{name:'月に 1 回ほど',min:.02},{name:'まれに',min:1e-9},{name:'作っていない',min:0}];
const laneOf=perDay=>LANES.findIndex(l=>perDay>=l.min);
function often(runs,span){
 let d=runs/span;if(!runs)return 'この期間は 0 回';
 if(d>=.95)return `1 日に約 ${Math.round(d)} 回`;
 if(d*7>=.95)return `週に約 ${Math.round(d*7)} 回`;
 if(d*30>=.95)return `月に約 ${Math.round(d*30)} 回`;
 return `${span} 日に ${runs} 回`}
const DAY=864e5,/* 日付は UTC の 0 時で数える（夏時間などのずれを受けない） */at=s=>Date.UTC(+s.slice(0,4),+s.slice(5,7)-1,+s.slice(8,10)),text=t=>new Date(t).toISOString().slice(0,10);
const sum=(a,f)=>a.reduce((n,x)=>n+f(x),0);
/* made: 日ごとの集計 ／ files: 対象ごとの、いまあるファイル ／ jobs: 登録されている対象 */
function rows({from,today,made},files,jobs){
 // 長い期間は、記録の始まりから見せる（前の空きが、作っていない期間に見えないように）
 let first=made.reduce((a,m)=>m.day<a?m.day:a,today),days=[],start=(at(today)-at(from))/DAY<60?at(from):Math.max(at(from),Math.min(at(first),at(today)-59*DAY));
 for(let t=start;t<=at(today);t+=DAY)days.push(text(t));
 // 頻度は、記録のある日数で割る（使い始めて 3 日なのに 30 日で割ると、毎日の物が「週に数回」に見える）
 let span=Math.round((at(today)-at(first))/DAY)+1,by=new Map();
 for(let m of made){if(!by.has(m.job_id))by.set(m.job_id,[]);by.get(m.job_id).push(m)}
 let ids=new Set([...jobs.map(j=>j.id),...by.keys()]),out=[];
 for(let id of ids){
  let job=jobs.find(j=>j.id===id),mine=by.get(id)||[],now=files[id]||[],size=sum(now,f=>f.size);
  if(!mine.length&&!now.length)continue;   // まだ何も作っていない対象は、別に数だけ伝える
  let nowBy={};for(let f of now)nowBy[f.format]=(nowBy[f.format]||0)+f.size;
  // 大きさの分からない回（前の版の記録）は、その形式の分かっている 1 回分、無ければいまの大きさで見積もる
  let one={};for(let m of mine)if(m.sized){let o=one[m.format]||=[0,0];o[0]+=m.bytes;o[1]+=m.sized}
  let guess=m=>(m.runs-m.sized)*(one[m.format]?one[m.format][0]/one[m.format][1]:nowBy[m.format]??(m.format?0:size));
  let per=new Map(days.map(d=>[d,{day:d,runs:0,bytes:0,sized:0,one:0,kinds:[0,0,0]}]));
  for(let m of mine){let d=per.get(m.day);if(!d)continue;d.runs=Math.max(d.runs,m.runs);{let n=m.bytes+guess(m);d.bytes+=n;d.kinds[kindOf(m.format)]+=n}if(m.sized){d.one+=m.bytes/m.sized;d.sized=1}}
  let list=[...per.values()],runs=sum(list,d=>d.runs),seen=list.filter(d=>d.sized),formats=[...new Set([...Object.keys(nowBy),...mine.map(m=>m.format)])].filter(Boolean);
  // 種類ごとの量（同時に 2 つ以上の形式を出す対象は、四角と棒を色で分ける）
  let sizeKinds=KINDS.map((_,k)=>sum(Object.keys(nowBy).filter(f=>kindOf(f)===k),f=>nowBy[f])),madeKinds=KINDS.map((_,k)=>sum(list,d=>d.kinds[k]));
  out.push({id,job,name:job?.name||mine.at(-1)?.job_name||id,size,formats,kinds:{size:sizeKinds,made:madeKinds},days:list,runs,made:sum(list,d=>d.bytes),guessed:mine.some(m=>m.sized<m.runs),
   rows:mine.reduce((r,m)=>m.rows??r,null),lane:laneOf(runs/span),often:often(runs,span),
   // 1 回の大きさの伸び（記録の初めの日と終わりの日を比べる。離れていなければ言わない）
   grow:seen.length>4&&seen[0].one?seen.at(-1).one/seen[0].one:null,growFrom:seen[0]?.day})}
 return {days,first,span,rows:out,none:jobs.filter(j=>!out.some(r=>r.id===j.id)).map(j=>j.name)}}
/* 日の並びを、図に描ける本数（60 本まで）にまとめる。長い期間は、週ごと */
function bins(days){let step=days.length>60?7:1,out=[];for(let i=days.length;i>0;i-=step)out.unshift(days.slice(Math.max(0,i-step),i));return out}
return {KINDS,LANES,kindOf,laneOf,often,rows,bins,sum}})();
if(typeof module!=='undefined')module.exports=DRMap;

if(typeof document!=='undefined')(()=>{
const {KINDS,LANES,sum}=DRMap,PERIODS=[[7,'7 日'],[30,'30 日'],[365,'1 年']],FACES=[['size','いまの大きさ','対象ごとに、いちばん新しいファイルの大きさ。前に作った物は数えません。ごく小さい物は、見えるように同じ大きさの四角で描きます'],['made','作った量','この期間に作ったぜんぶの合計。作り直すたびに足します。ごく小さい物は、見えるように同じ大きさの四角で描きます']],KEEP='dr-datamap',GREW=1.3;   // 1 回の大きさがこれ以上伸びたら、印を付ける
let box=$('#datamap .dm'),kept={};try{kept=JSON.parse(localStorage[KEEP]||'{}')}catch{}
let days=PERIODS.some(p=>p[0]===kept.days)?kept.days:30,face=kept.face==='made'?'made':'size',pick='',data=null,seq=0,timer=0;
const big=n=>fmtBytes(n).replace('.0','')||'0KB',count=n=>Math.round(n).toLocaleString('ja-JP'),md=d=>`${+d.slice(5,7)}/${+d.slice(8,10)}`,about=r=>r.guessed?'約 ':'';
/* 種類の色。2 つ以上なら、量の割合で塗り分ける */
function fill(k,way){let all=sum(k,v=>v),n=0;if(!all)return 'var(--n200)';
 let stops=k.flatMap((v,i)=>{if(!v)return [];let a=n;n+=v/all*100;return [`var(--kind-${i}) ${a.toFixed(1)}% ${n.toFixed(1)}%`]});return stops.length>1?`linear-gradient(${way},${stops})`:stops[0].split(' ')[0]}
const kindsOf=r=>r.formats.map(formatName).join('・')||'形式は不明';
const toggle=(name,list,on)=>`<div class="cal-view-toggle" role="group">${list.map(([v,t,tip])=>`<button type="button"${tip?` title="${tip}"`:''} class="cal-viewbtn${v===on?' on':''}" data-${name}="${v}" aria-pressed="${v===on}">${t}</button>`).join('')}</div>`;

async function load(quiet){
 let n=++seq;clearTimeout(timer);if(!data&&!quiet)box.innerHTML='<p class="empty">集計を読み込んでいます…</p>';
 try{
  let get=u=>fetch(u,{cache:'no-store'}).then(r=>r.json()).then(b=>{if(b.ok===false)throw Error(b.error);return b});
  let [made,out]=await Promise.all([get('/api/data-map?days='+days),get('/api/server/outputs')]);
  if(n!==seq)return;
  data=DRMap.rows(made,out.jobs||{},cfg?.jobs||[]);draw()
 }catch(e){if(n===seq&&!quiet){data=null;box.innerHTML=`<p class="empty">集計を読めませんでした。${E(e.message||'')}</p>`}}
 // 開いているあいだは、できた物を 30 秒ごとに足す
 timer=setTimeout(()=>{if(document.body.dataset.pane==='datamap')document.hidden?load.later=true:load(true)},30000)}
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&load.later){load.later=false;load(true)}});

function draw(){
 let rows=data.rows;
 if(!rows.length){box.innerHTML='<div class="dm-none"><h3>まだ、作ったデータがありません</h3><p>対象を実行すると、ここに種類・大きさ・頻度の地図ができます。</p><button type="button" class="secondary">対象ファイルを開く</button></div>';box.querySelector('button').onclick=()=>showPane('jobs');return}
 let grew=rows.filter(r=>r.grow>=GREW).sort((a,b)=>b.grow-a.grow),made=sum(rows,r=>r.made),guessed=rows.some(r=>r.guessed),now=rows.find(r=>r.id===pick)||rows.reduce((a,r)=>r.made>a.made?r:a);pick=now.id;
 let word=data.span>=days?`この ${PERIODS.find(p=>p[0]===days)[1]}に `:data.span>1?`${md(data.first)} からの ${data.span} 日に `:'今日は ',top=box.scrollTop;
 box.innerHTML=`<div class="dm-say"><p>${word}<b>${rows.filter(r=>r.runs).length} 件</b>の対象から <b>${guessed?'約 ':''}${big(made)}</b>（${count(sum(rows,r=>r.runs))} 回）を作り、いまの大きさは <b>${big(sum(rows,r=>r.size))}</b>（いちばん新しい物だけ）です</p>${grew.length?`<button type="button" class="dm-grew" title="${E(grew.map(r=>r.name).join('\n'))}">↑ 大きくなっている対象 ${grew.length} 件<span>見る ›</span></button>`:''}${toggle('days',PERIODS,days)}</div>
 <div class="dm-row"><div class="dm-card"><div class="dm-hd">${KINDS.map((k,i)=>`<span class="dm-key" title="${face==='made'?'この期間に作った量':'いまの大きさ'}の合計つき"><i class="k${i}"></i><b>${k.name}</b>${k.formats.map(formatName).join('・')}<b>${big(sum(rows,r=>r.kinds[face][i]))}</b></span>`).join('')}<span class="dm-face"><small>四角の広さ</small>${toggle('face',FACES,face)}</span></div>
 <div class="dm-lanes"></div><div class="dm-hd dm-line"><h3>${data.days.length>60?'週':'日'}ごとに作った量</h3>${data.days.length>60?'':'<small class="dm-wk"><i></i>土日</small>'}${guessed?'<small>大きさの記録が無い回は、分かっている大きさで見積もっています</small>':''}</div><div class="dm-cols"></div>
 ${data.none.length?`<p class="dm-note"><span>まだ 1 度も作っていない対象 ${data.none.length} 件: ${E(data.none.slice(0,3).join('、'))}${data.none.length>3?`、ほか ${data.none.length-3} 件`:''}</span><button type="button" class="dm-jobs">対象ファイルで見る</button></p>`:''}</div>
 <aside class="dm-side">${detail(now)}${rank(rows)}</aside></div>`;
 fit(rows); box.scrollTop=top;
 let up=box.querySelector('.dm-grew');if(up)up.onclick=()=>{pick=grew[(grew.findIndex(r=>r.id===pick)+1)%grew.length].id;draw();box.querySelector('.dm-grew').focus({preventScroll:true})};   // 押すたびに、次の対象
 let go=box.querySelector('.dm-jobs');if(go)go.onclick=()=>showPane('jobs');
 let list=box.querySelector('.dm-rank'),row=list.firstElementChild?.getBoundingClientRect().height;if(row&&list.scrollHeight>list.clientHeight)list.style.setProperty('--row',list.clientHeight/Math.max(2,Math.floor(list.clientHeight/row))+'px');   // 行の途中で切らず、余りも作らない
 let more=()=>{let rows=[...list.children],end=list.getBoundingClientRect().bottom,n=rows.filter(b=>b.getBoundingClientRect().bottom>end+4).length;list.nextElementSibling.textContent=n?`下に、あと ${n} 件`:''};list.onscroll=more;more();
 let on=(k,f)=>box.querySelectorAll(`[data-${k}]`).forEach(b=>b.onclick=()=>f(b.dataset[k]));
 on('days',v=>{days=+v;keep();load(true)});on('face',v=>{face=v;keep();draw()});
 on('pick',v=>{pick=v;let old=box.querySelector('.dm-rank')?.scrollTop||0,by=document.activeElement?.className;draw();box.querySelector('.dm-rank').scrollTop=old;
  [...box.querySelectorAll('[data-pick]')].find(b=>b.dataset.pick===v&&b.className.split(' ')[0]===by?.split(' ')[0])?.focus({preventScroll:true})});
 on('open',v=>{showPane('viewer');loadViewerJobs().then(()=>{selectViewerJob(v);$('#viewer-job').value&&openViewer()})});
 function keep(){try{localStorage[KEEP]=JSON.stringify({days,face})}catch{}}}

/* 1 画面に収まるいちばん大きい四角にして、余った高さはグラフに使う（件数や画面の大きさが変わっても、切れず・空かない） */
function fit(rows){
 let at=box.querySelector('.dm-lanes'),body=box.querySelector('.dm-row'),chart=box.clientHeight>900?210:130,
  room=box.clientHeight-12-(body.getBoundingClientRect().top-box.getBoundingClientRect().top+box.scrollTop);
 let left=body.querySelector('.dm-card'),free=0,rowsNow=()=>[...at.querySelectorAll('.dm-it')].filter(b=>b.offsetLeft===b.parentNode.firstElementChild.offsetLeft).length;
 at.style.removeProperty('--air');at.innerHTML=lanes(rows,48);let least=rowsNow();   // 四角を大きくしたせいで、折り返しが増えないように
 for(let side of [140,126,112,98,84,72,60,48]){at.innerHTML=lanes(rows,side);free=room-left.offsetHeight;if(free>=chart&&rowsNow()<=least)break}
 let over=Math.max(0,free-8-chart*1.25);if(over)at.style.setProperty('--air',Math.min(6,over/2/at.children.length)+'px');
 free=room-left.offsetHeight;columns(rows,Math.max(chart,Math.floor(free)-8))}
/* 段ごとの四角。いちばん大きい物を決めた大きさにして、広さ（辺の 2 乗）を量に比べる */
function lanes(rows,side){
 let max=Math.max(...rows.map(r=>r[face]),1);
 return LANES.map((l,i)=>{
  let mine=rows.filter(r=>r.lane===i).sort((a,b)=>b[face]-a[face]);if(!mine.length)return '';
  return `<div class="dm-lane"><div><h4>${l.name}</h4><p>${mine.length} 件${l.min?`<br>${face==='made'?`作った量 ${mine.some(r=>r.guessed)?'約 ':''}`:'いまの大きさ '}${big(sum(mine,r=>r[face]))}`:'<br>この期間は 0 回'}</p></div><div class="dm-shelf">${mine.map(r=>{
   let s=Math.max(6,Math.round(Math.sqrt(r[face]/max)*side)),val=face==='made'?(r.made?about(r)+big(r.made):'なし'):r.size?big(r.size):'ファイルなし';
   return `<button type="button" class="dm-it${r.id===pick?' on':''}" data-pick="${E(r.id)}" aria-pressed="${r.id===pick}" title="${E(`${r.name}\n${r.often}・いま ${big(r.size)}・作った量 ${r.made?about(r)+big(r.made):'なし'}`)}"><i style="width:${s}px;height:${s}px;border-radius:${Math.min(5,Math.round(s/7))}px;background:${fill(r.kinds[face],'to top')}"></i><span><b>${E(r.name)}</b><small>${val}・${E(kindsOf(r))}${r.grow>=GREW?`<em title="1 回の大きさが、${md(r.growFrom)} の ${r.grow.toFixed(1)} 倍">↑${r.grow.toFixed(1)} 倍</em>`:''}</small></span></button>`}).join('')}</div></div>`}).join('')}

/* 積み上げの棒。1 本が 1 日（長い期間は 1 週間） */
function columns(rows,H){
 let at=box.querySelector('.dm-cols'),W=at.clientWidth,L=58,B=20,bins=DRMap.bins(data.days),index=new Map(data.days.map((d,i)=>[d,i]));
 let tot=bins.map(b=>{let i=index.get(b[0]),n=b.length,cut=r=>r.days.slice(i,i+n);return {b,k:KINDS.map((_,k)=>sum(rows,r=>sum(cut(r),d=>d.kinds[k]))),runs:sum(rows,r=>sum(cut(r),d=>d.runs))}});
 let max=Math.max(...tot.map(t=>sum(t.k,v=>v)),1),step=1024;while(max/step>4.5)step*=2;
 let bw=(W-L)/tot.length,y=v=>8+(H-B-8)*(1-v/max),s='';
 for(let v=0;v<=max;v+=step)s+=`<line x1="${L}" x2="${W}" y1="${y(v)}" y2="${y(v)}"/><text x="${L-7}" y="${y(v)+4}" text-anchor="end">${v?big(v).replace('.0',''):0}</text>`;
 let every=Math.ceil(56/bw);
 tot.forEach((t,i)=>{
  let x=L+i*bw,base=0,w=Math.min(24,bw*.66),w7=new Date(t.b[0]).getUTCDay(),name=t.b.length>1?`${md(t.b[0])}〜${md(t.b.at(-1))}`:`${md(t.b[0])}（${'日月火水木金土'[w7]}）`;
  if(t.b.length===1&&w7%6===0)s+=`<rect class="dm-rest" x="${x}" width="${bw}" y="0" height="${H-B}"/>`;
  t.k.forEach((v,k)=>{if(!v)return;let hi=y(base+v),lo=y(base);s+=`<rect class="k${k}" x="${x+(bw-w)/2}" width="${w}" y="${hi}" height="${Math.max(1.5,lo-hi-(base?1:0))}" rx="1.5"/>`;base+=v});
  if((tot.length-1-i)%every===0)s+=`<text x="${Math.min(W-18,x+bw/2)}" y="${H-4}" text-anchor="middle">${md(t.b.at(-1))}</text>`;
  s+=`<rect class="dm-hit" x="${x}" width="${bw}" y="0" height="${H-B}"><title>${name}\n${big(base)}・${count(t.runs)} 回${KINDS.map((k,j)=>t.k[j]?`\n${k.name} ${big(t.k[j])}`:'').join('')}</title></rect>`});
 at.innerHTML=`<svg width="${W}" height="${H}" role="img" aria-label="${data.days.length>60?'週':'日'}ごとに作った量。いちばん多い所で ${big(max)}">${s}</svg>`}

const SOURCE={rne:'RNE',text:'テキスト',folder:'フォルダー',join:'ファイル結合',mquery:'Power Query'};
function spark(r,f,label){
 let v=DRMap.bins(r.days).map(f),max=Math.max(...v,1),w=100/v.length;
 return `<svg class="dm-spark" viewBox="0 0 100 40" preserveAspectRatio="none" role="img" aria-label="${label}">${v.map((n,i)=>{let h=n?Math.max(3,n/max*40):1.5;return `<rect${n?'':' class="dm-zero"'} x="${i*w+w*.1}" width="${w*.8}" y="${40-h}" height="${h}"/>`}).join('')}</svg>`}
function detail(r){
 let from=r.job?`${SOURCE[r.job.source||'rne']||'元のデータ'} から ${kindsOf(r)}`:`${kindsOf(r)}・いまは登録されていない対象`,g=r.job&&normGroup(r.job.group),rest=r.days.filter(d=>!d.runs&&d.day>=data.first).length,one=b=>{let s=b.filter(d=>d.sized);return s.length?sum(s,d=>d.one)/s.length:0};
 return `<div class="dm-card dm-one"><h3>${E(r.name)}</h3><p>${g?E(g)+'・':''}${E(from)}</p>
 ${r.grow>=GREW?`<p class="dm-grow">1 回の大きさが、${md(r.growFrom)} の ${r.grow.toFixed(1)} 倍に増えています。心当たりが無ければ、中身を確かめてください</p>`:''}
 <dl><dt>頻度</dt><dd>${r.often}</dd><dt>作った量</dt><dd>${r.made?about(r)+big(r.made):'なし'}<small>${count(r.runs)} 回${r.made?`・${data.rows.filter(x=>x.made>r.made).length+1} 位`:''}</small></dd><dt>いまの大きさ</dt><dd>${r.size?big(r.size):'ファイルなし'}</dd>${r.rows==null?'':`<dt>行数</dt><dd>${count(r.rows)} 行</dd>`}</dl>
 <h5>${data.days.length>60?'週':'日'}ごとの回数<small>最大 ${count(Math.max(...DRMap.bins(r.days).map(b=>sum(b,d=>d.runs))))} 回${rest?`・作らなかった日 ${rest} 日`:''}</small></h5>${spark(r,b=>sum(b,d=>d.runs),'作った回数の動き')}
 ${r.days.some(d=>d.sized)?`<h5>1 回の大きさ<small>${data.days.length>60?'週':'日'}ごとの平均</small></h5>${spark(r,one,'1 回の大きさの動き')}`:''}<div class="dm-ax"><span>${md(data.days[0])}</span><span>${md(data.days.at(-1))}</span></div>
 ${r.size?`<button type="button" class="secondary" data-open="${E(r.id)}">データビュワーで開く</button>`:''}</div>`}
function rank(rows){
 let list=rows.filter(r=>r[face]).sort((a,b)=>b[face]-a[face]),max=list[0]?.[face]||1;
 return `<div class="dm-card dm-list"><h3>${face==='made'?'作った量の多い順':'いまの大きさの大きい順'}<small>${list.length} 件</small></h3><div class="dm-rank">${list.map(r=>`<button type="button" class="dm-rk${r.id===pick?' on':''}" data-pick="${E(r.id)}"><b>${E(r.name)}</b><span>${face==='made'?about(r):''}${big(r[face])}</span><i style="width:${Math.max(1,r[face]/max*100)}%;background:${fill(r.kinds[face],'to right')}"></i></button>`).join('')||`<p class="dm-note">${face==='made'?'この期間に作った物は、ありません':'いま残っているファイルは、ありません'}</p>`}</div><p class="dm-more"></p></div>`}

let wide=0;addEventListener('resize',()=>{clearTimeout(wide);wide=setTimeout(()=>{if(data&&document.body.dataset.pane==='datamap')draw()},200)});
window.openDataMap=()=>load();
})();
