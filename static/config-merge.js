"use strict";
/* config-merge.js: 同時に直された設定を、直した所だけ合わせる（画面には触らない）。
   ============================================================
   設定は全体をまとめて保存する。ほかの人（ほかの窓）が先に保存していると、サーバーは断る（409）。
   そのとき、次の 3 つを比べて、自分が直した所と相手が直した所の両方を残す。
     base … 読み込んだときの設定 ／ mine … 自分が直した設定 ／ theirs … いまサーバーにある設定
   比べる単位:
     ・対象は番号（id）で突き合わせる。名前・有効・グループ・コメント・見せ方は、それぞれ別に合わせる。
     ・自動実行の予定も番号で突き合わせ、1 件ずつ合わせる。
     ・ほかの項目（入力・形式・出力先など）は、組み合わせに意味があるので「内容」として 1 つに扱う。
       2 人の直しを項目ごとに混ぜると、だれも作っていない組み合わせができるため。
     ・共通設定は項目ごと。
   同じ単位を 2 人が違う形に直していたら「食い違い」として返す。どちらを残すかは picks で渡す（無ければ相手の分）。 */
(function(root){
 const obj=x=>x!==null&&typeof x==='object'&&!Array.isArray(x);
 /* 書いた順に頼らない比べ方。値が無い項目は、項目が無いのと同じ */
 const key=x=>Array.isArray(x)?'['+x.map(key).join()+']':obj(x)?'{'+Object.keys(x).filter(k=>x[k]!==undefined).sort().map(k=>JSON.stringify(k)+':'+key(x[k])).join()+'}':JSON.stringify(x??null);
 const same=(a,b)=>a===b||key(a)===key(b);
 const copy=x=>x===undefined?undefined:JSON.parse(JSON.stringify(x));

 const MINE={};                                                    // picks の代わりに渡すと、食い違いはすべて自分の分を残す
 /* 1 つの値。直した人が 1 人ならその人の分、2 人なら（同じ形でなければ）食い違い */
 function one(b,m,t,at,ctx){
  if(same(m,t)||same(m,b))return t;
  if(same(t,b))return m;
  ctx.clashes.push({...at,was:copy(b),mine:copy(m),theirs:copy(t)});
  return ctx.picks===MINE||ctx.picks[at.key]==='mine'?m:t;
 }
 /* 並び。自分が並べ替えていれば自分の順、そうでなければ相手の順。片方にしか無い物は、元の並びの手前の物に続ける */
 function order(b,m,t,keep){
  const has=new Set(keep),only=(a,s)=>a.filter(i=>s.has(i)),bs=new Set(b),ts=new Set(t),ms=new Set(m);
  const common=new Set(b.filter(i=>ms.has(i)&&ts.has(i)));
  const moved=only(m,common).join('\n')!==only(b,common).join('\n');
  const [lead,add]=moved?[m,t]:[t,m],out=lead.filter(i=>has.has(i)),seen=new Set(out);
  add.forEach((i,n)=>{
   if(!has.has(i)||seen.has(i))return;
   let p=n-1;while(p>=0&&!seen.has(add[p]))p--;
   out.splice(p<0?0:out.indexOf(add[p])+1,0,i);seen.add(i);
  });
  return out;
 }
 /* 番号つきの並び（対象・予定）。each は、3 つともにある物の合わせ方 */
 function list(b,m,t,at,each,ctx){
  const by=a=>new Map((a||[]).map(x=>[String(x.id),x])),[B,M,T]=[by(b),by(m),by(t)],kept=new Map();
  for(const i of new Set([...B.keys(),...M.keys(),...T.keys()])){
   const [x,y,z]=[B.get(i),M.get(i),T.get(i)],a=at(i,x||y||z);
   if(y&&z)kept.set(i,each(x||{},y,z,a,ctx));
   else if(!x)kept.set(i,y||z);                                  // 片方が足した
   else if(y||z){                                                // 片方が消した
    const left=y||z;
    if(same(left,x)||a.same?.(x,left))continue;                  // もう片方は触っていない → 消す
    // 消した人と直した人がいる。null は「消す」
    const v=one(x,y||null,z||null,{...a,key:a.key+'/gone',unit:'gone'},ctx);
    if(v)kept.set(i,v);
   }
  }
  const ids=a=>(a||[]).map(x=>String(x.id));
  return order(ids(b),ids(m),ids(t),[...kept.keys()]).map(i=>kept.get(i));
 }

 const APART=['name','enabled','group','comment','viewer'];       // 対象の中で、別々に合わせる項目
 const MADE=['output_plan','output_is_variable'];                 // サーバーが作って付ける項目。直した所に数えない
 const rest=j=>{const o={...j};[...APART,...MADE,'id','schedules'].forEach(k=>delete o[k]);return o};
 const sameJob=(a,b)=>same(rest(a),rest(b))&&APART.concat('schedules').every(k=>same(a[k],b[k]));
 function job(b,m,t,at,ctx){
  const out={...one(rest(b),rest(m),rest(t),{...at,key:at.key+'/content',unit:'content'},ctx),id:t.id};
  APART.forEach(k=>{const v=one(b[k],m[k],t[k],{...at,key:at.key+'/'+k,unit:k},ctx);if(v!==undefined)out[k]=v});
  MADE.forEach(k=>{if(t[k]!==undefined)out[k]=t[k]});
  out.schedules=list(b.schedules,m.schedules,t.schedules,(i,r)=>({...at,key:`${at.key}/schedule/${i}`,unit:'schedule',rule:r.name||''}),(x,y,z,a,c)=>one(x,y,z,a,c),ctx);
  return out;
 }

 /* 設定のうち、この保存では変わらない物（別の受け口で直す物と、サーバーが付ける物）。いつも相手＝いまの分 */
 const LIVE=['credential_status','text_layouts','join_recipes','m_queries','settings_revision','setting_defaults'];
 const plain=c=>{const o={...c,jobs:(c.jobs||[]).map(j=>({...j}))};LIVE.forEach(k=>delete o[k]);o.jobs.forEach(j=>MADE.forEach(k=>delete j[k]));return o};
 /* joined … 合わせた結果に、自分の分には無かった変更が入ったか */
 function merge(base,mine,theirs,picks){
  const ctx={picks:picks||{},clashes:[]},out={};
  const field=(k,b,m,t,name)=>one(b,m,t,{key:'setting/'+k,unit:'setting',name},ctx);
  for(const k of new Set([...Object.keys(theirs),...Object.keys(mine)])){
   if(LIVE.includes(k))out[k]=theirs[k];
   else if(k==='jobs')out.jobs=list(base.jobs,mine.jobs,theirs.jobs,(i,j)=>({key:'job/'+i,id:i,name:j.name||'',same:sameJob}),job,ctx);
   else if(k==='settings'&&obj(theirs[k])&&obj(mine[k])){
    out[k]={};
    for(const s of new Set([...Object.keys(theirs[k]),...Object.keys(mine[k])]))out[k][s]=field('settings.'+s,base[k]?.[s],mine[k][s],theirs[k][s],s);
   }else out[k]=field(k,base[k],mine[k],theirs[k],k);
   if(out[k]===undefined)delete out[k];
  }
  ctx.clashes.forEach(c=>delete c.same);
  return {value:copy(out),clashes:ctx.clashes,joined:!same(plain(mine),plain(out))};
 }

 /* cfg を next の中身にする。対象は同じ物（オブジェクト）のまま中身だけ替える（一覧の行がつかんでいるため） */
 function settle(cfg,next){
  const swap=(to,from)=>{Object.keys(to).forEach(k=>{if(!(k in from))delete to[k]});return Object.assign(to,from)};
  const had=new Map((cfg.jobs||[]).map(j=>[String(j.id),j]));
  const jobs=(next.jobs||[]).map(j=>had.has(String(j.id))?swap(had.get(String(j.id)),j):j);
  return swap(cfg,{...next,jobs});
 }

 const API={merge,settle,same,MINE};
 if(typeof module==='object'&&module.exports)module.exports=API;
 else root.DRMerge=API;
})(typeof window!=='undefined'?window:globalThis);
