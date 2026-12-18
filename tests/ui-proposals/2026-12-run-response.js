// 2.202.0「実行ボタンを押してからの反応」の案（CLAUDE.md §3）。
// 画面の static/app.js に、案ごとの旗（flags）で効く試作の部品（RR）を差し込んで、案を現物で再現する。
// 使い方（撮る側）: const {VARIANTS, proto} = require('./2026-12-run-response.js');
//   page.route('**/static/app.js', r => r.fulfill({contentType:'text/javascript', body: proto(原本の app.js)}));
//   page.addInitScript(f => { window.RR_FLAGS = f }, VARIANTS.X.flags);
// 案の旗:
//   refetch  押した応答の直後に状態（/api/status と /api/execution-queue）を並べて取り直す（いまは次の 1 秒の巡回まで待つ）
//   burst    押してから最長 3 秒、状態の取り直しを burstMs（既定 250 ms）間隔にする（いまは 1000 ms）。実行中になったら止める
//   light    変わっていない行・キュー一覧は DOM を作り直さない（いまは毎秒、全行の中身を書き直す）
//   rows     押した行を、押した瞬間に「受付済み／開始中」にする（'run' は何も走っていないときだけ「開始中」）
//   st       押した瞬間に右上を「開始中」にする（いまは「待機中」のまま）
//   btn      押したボタン自体を変える（'busy' は「開始中…」で押せない、'steps' は「受付済み」→「実行中 n/m」で終わるまで押せない、'steps2' は「受付済み ✓」→「完了 n/N」で押せるのは戻す）
//   btnStyle 押したボタンの見た目（受付中は淡い色＋回る輪で「押せない」と分かる。実行中は下端に完了の割合の細い線）
//   rowh     実行中の行の高さを、詳細の行が空でも同じにする（いまは 42px と 53px を行き来して表が揺れる）
//   movebar  「開始中」の行のバーを、動く縞にして「動いている」と見せる
//   subText  右上の小さい字（既定「受け付けました」）
//   cqSync   押した瞬間に、実行キューの欄（処理中・待機・全体の件数）も「処理中 N件・全体 0/N」に合わせる（いまは実際の状態が見えるまで「待機 0件・全体 0/0」のまま）
//   btnFill  実行中のボタンを、完了の割合だけ濃い色で塗る（下端の線の代わり）
//   fmt      右上の小さい字の最終完了時刻を「前回 12/18 03:05」の形にする（いまは 2026-12-18T03:05:31 のまま出る）
//   toast    'always' いまのまま ／ 'wait' 実際に待つときだけ出す ／ 'none' 出さない
//   nodlg    描画前に閉じて一度も見えない待機ダイアログ（showWaiting）を出さない
const VARIANTS = {
 // 第 1 回（7 案）
 A: { name: '速さだけ（応答の直後に取り直し＋押した後は 250 ms 間隔）', flags: { refetch: 1, burst: 1 } },
 B: { name: '見せ方だけ（押した行を即「受付済み」・右上「開始中」・待つときだけ知らせる）', flags: { rows: 'wait', st: 1, toast: 'wait', nodlg: 1 } },
 C: { name: '押したボタンが主役（「開始中…」になり押せない・右上「開始中」）', flags: { btn: 'busy', st: 1, toast: 'wait', nodlg: 1 } },
 D: { name: '処理を軽くするだけ（変わらない行は作り直さない）', flags: { light: 1 } },
 E: { name: 'A+B を素直に足す', flags: { refetch: 1, burst: 1, rows: 'wait', st: 1, toast: 'wait', nodlg: 1 } },
 F: { name: '既定で済ませて例外だけ出す（何も走っていなければ行が即「開始中」・知らせは待つときだけ）', flags: { refetch: 1, burst: 1, rows: 'run', st: 1, toast: 'wait', nodlg: 1 } },
 G: { name: '手順を分ける（押したボタンが「受付済み」→「実行中 n/m」と進む）', flags: { refetch: 1, burst: 1, btn: 'steps', st: 1, toast: 'none', nodlg: 1 } },
 // 第 2 回（組合せ 4 案＋第 1 回の上位 3 案 E・F・G）。H〜K は取り直しを 100 ms 間隔にし、右上の時刻の生表示（2026-12-18T03:05:31）を直す（fmt）
 H: { name: 'F＋押したボタンが一瞬「開始中…」（押せない）', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, btn: 'busy', toast: 'wait', nodlg: 1, fmt: 1 } },
 I: { name: 'F の取り直しを 100 ms 間隔に・時刻の表示を直す', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, toast: 'wait', nodlg: 1, fmt: 1 } },
 J: { name: '速さだけ（100 ms 間隔・行は触らず実際の状態をすぐ出す）', flags: { refetch: 1, burst: 1, burstMs: 100, st: 1, toast: 'wait', nodlg: 1, fmt: 1 } },
 K: { name: 'G の作り直し（ボタンが「受付済み ✓」→「完了 n/N」・行は即「開始中」・押せるのは戻す）', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, btn: 'steps2', toast: 'wait', nodlg: 1, fmt: 1 } },
};
// 第 3 回（組合せ 4 案＋第 2 回の上位 3 案 K・I・H）。第 2 回の減点の元: 押せないボタンが活きたボタンと同じ濃さ・右上とボタンで「受け付けた」が重なる・行の高さが 42px と 53px を行き来する
Object.assign(VARIANTS, {
 L: { name: 'K＋押せないボタンを淡く回る輪にし、実行中はボタンの下端に完了の線（右上の小さい字は「実行を始めています」）', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, btn: 'steps2', toast: 'wait', nodlg: 1, fmt: 1, btnStyle: 1, subText: '実行を始めています' } },
 M: { name: 'I＋実行中の行の高さをそろえる', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, toast: 'wait', nodlg: 1, fmt: 1, rowh: 1 } },
 N: { name: 'L＋行の高さをそろえる', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, btn: 'steps2', toast: 'wait', nodlg: 1, fmt: 1, btnStyle: 1, subText: '実行を始めています', rowh: 1 } },
 O: { name: 'N＋「開始中」の行のバーを動く縞にする', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, btn: 'steps2', toast: 'wait', nodlg: 1, fmt: 1, btnStyle: 1, subText: '実行を始めています', rowh: 1, movebar: 1 } },
});

// 第 4 回（組合せ 4 案＋第 3 回の上位 3 案 N・M・H）。第 3 回の減点の元: 押した直後、行は「開始中」なのに実行キューの欄が「待機 0件・全体 0/0」のまま・実行中のボタンが押せそうに見える
Object.assign(VARIANTS, {
 P: { name: 'N＋実行キューの欄も押した瞬間に合わせる', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, btn: 'steps2', toast: 'wait', nodlg: 1, fmt: 1, btnStyle: 1, subText: '実行を始めています', rowh: 1, cqSync: 1 } },
 Q: { name: 'M＋実行キューの欄も押した瞬間に合わせる（ボタンは変えない）', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, toast: 'wait', nodlg: 1, fmt: 1, rowh: 1, cqSync: 1 } },
 R: { name: 'P＋実行中のボタンを完了の割合だけ塗る（進捗の見た目にして押せそうに見せない）', flags: { refetch: 1, burst: 1, burstMs: 100, rows: 'run', st: 1, btn: 'steps2', toast: 'wait', nodlg: 1, fmt: 1, btnStyle: 1, subText: '実行を始めています', rowh: 1, cqSync: 1, btnFill: 1 } },

});
const N_FLAGS = VARIANTS.N.flags;
// 第 5 回（組合せ 4 案＋第 4 回の上位 3 案 N・M・H）。第 4 回の P〜S は「実行キューの欄を作り物の数に合わせる」案で、
// 実際に受け付けた待機（5 件）と二重に数えて「待機 5件・全体 0/10」と誤った数を出した。ここでは作り物の数を出さない。
Object.assign(VARIANTS, {
 T: { name: 'N＋実行中のボタンを完了の割合だけ塗る（進捗の見た目にして、押せそうに見せない）', flags: Object.assign({}, N_FLAGS, { btnFill: 1 }) },
 U: { name: 'T＋ボタンの言葉を行・右上と同じ「開始中」にそろえる（受付済み ✓ をやめる）', flags: Object.assign({}, N_FLAGS, { btnFill: 1, busyText: '開始中' }) },
 V: { name: 'U＋実行キューの欄の古い「待機なし」を「開始中 N件・全体 0/N」にする（作り物の数は出さない）', flags: Object.assign({}, N_FLAGS, { btnFill: 1, busyText: '開始中', cqPend: 1 }) },
 W: { name: 'V＋取り直しを 60 ms 間隔にする', flags: Object.assign({}, N_FLAGS, { btnFill: 1, busyText: '開始中', cqPend: 1, burstMs: 60 }) },
});
// 第 6 回（組合せ 4 案＋第 5 回の上位 3 案 W・V・U）。第 5 回の指摘: 「完了 0/5」のボタンが右上の「完了 0／5」と重複する・押せないボタンのまま実行中に戻る案は弱い。
Object.assign(VARIANTS, {
 X: { name: 'W＋実行中のボタンの字を「実行中」にする（件数は右上の札に任せ、重ねて出さない。塗りは完了の割合のまま）', flags: Object.assign({}, VARIANTS.W.flags, { runLabel: '実行中' }) },
 Y: { name: 'V＋実行中のボタンの字を「実行中」にする（W の 100 ms 版）', flags: Object.assign({}, VARIANTS.V.flags, { runLabel: '実行中' }) },
 Z: { name: 'W＋実際の状態が出たらボタンを元の「全件実行」に戻す（押した直後だけ「開始中」）', flags: Object.assign({}, VARIANTS.W.flags, { btn: 'busy' }) },
 Z2: { name: 'V＋実際の状態が出たらボタンを元の「全件実行」に戻す', flags: Object.assign({}, VARIANTS.V.flags, { btn: 'busy' }) },
});
Object.assign(VARIANTS, {
 S: { name: 'P＋取り直しを 60 ms 間隔にする', flags: { refetch: 1, burst: 1, burstMs: 60, rows: 'run', st: 1, btn: 'steps2', toast: 'wait', nodlg: 1, fmt: 1, btnStyle: 1, subText: '実行を始めています', rowh: 1, cqSync: 1 } },
});

const PRE = String.raw`
const RR=(()=>{
 const F=Object.assign({refetch:0,burst:0,light:0,rows:0,st:0,btn:0,toast:'always',nodlg:0,btnStyle:0,rowh:0,movebar:0,cqSync:0,btnFill:0,busyText:'',runLabel:'',cqPend:0,subText:'受け付けました'},window.RR_FLAGS||{});
 if(F.btnStyle||F.rowh||F.movebar)document.addEventListener('DOMContentLoaded',()=>{let st=document.createElement('style');st.textContent=(F.rowh?'.rp-detail{min-height:1.3em}':'')+(F.btnStyle?'.rr-busy,.rr-prog{transition:none!important}.rr-busy,.rr-busy:disabled{position:relative;background:#cfe6e9!important;color:#1f5c66!important;opacity:1!important;cursor:progress;box-shadow:none!important}.rr-busy::before{content:"";display:inline-block;width:.8em;height:.8em;margin-right:.45em;border:2px solid currentColor;border-right-color:transparent;border-radius:50%;animation:rr-spin .7s linear infinite;vertical-align:-.1em}@keyframes rr-spin{to{transform:rotate(360deg)}}.rr-prog{position:relative;overflow:hidden}.rr-prog::after{content:"";position:absolute;left:0;bottom:0;height:3px;width:var(--rr-p,0%);background:#fff;opacity:.9;transition:width .3s}':'')+(F.btnFill?'.rr-prog{background:linear-gradient(90deg,#0b7983 0,#0b7983 var(--rr-p,0%),#16b3ac var(--rr-p,0%),#16b3ac 100%)!important}.rr-prog::after{display:none}':'')+(F.movebar?'.rowprogress.is-running .rp-bar.rr-indet{width:40%!important;background:repeating-linear-gradient(45deg,#1ca3ae 0 8px,#5cc6cd 8px 16px);animation:rr-slide 1.1s ease-in-out infinite alternate}@keyframes rr-slide{from{margin-left:0}to{margin-left:60%}}':'');document.head.appendChild(st)});
 const S={pend:null,busy:false,btnEl:null,btnText:'',sig:''};
 const live=()=>S.pend&&Date.now()-S.pend.t<4000;
 const o={F,S,
  active:()=>!!live(),
  fmt(t){if(!F.fmt||!t)return t;let m=String(t).match(/^\d{4}-(\d\d)-(\d\d)[T ](\d\d:\d\d)/);return m?'前回 '+Number(m[1])+'/'+Number(m[2])+' '+m[3]:t},
  stPend:()=>!!(F.st&&live()),
  subTxt:()=>F.subText,
  cqPendOn:(running,d)=>!!(F.cqPend&&live()&&S.pend.idle&&!running&&!d.items.length),
  cqPendN:(running,d)=>o.cqPendOn(running,d)?S.pend.ids.size:0,
  fakeSt(s){s=s||{};if(!F.cqSync||!live()||s.running)return s;let ids=[...S.pend.ids];return Object.assign({},s,{running:true,execution_mode:'parallel',batch_job_ids:ids,queue_running_ids:ids,queue_completed_ids:[],queue_failed_ids:[],parallel_lines:[],current_job_id:''})},
  pendLive(id){
   if(!F.rows||!live()||!S.pend.ids.has(id)||(!S.pend.idle&&rowQueue[id]))return null;
   if(F.rows==='run'&&S.pend.idle)return{cls:'is-running',state:'開始中',detail:'実行を始めています',elapsed:0,percent:0,indet:F.movebar?1:0};
   return{cls:'is-wait',state:S.pend.idle?'受付済み':'実行キュー待ち',detail:S.pend.idle?'まもなく始まります':'前の実行が終わってから始まります',elapsed:0,percent:0};
  },
  paintSt(){
   if(!F.st||!$('#st'))return;
   let p=live()&&!(latestStatus&&latestStatus.running&&S.pend.seenRun);
   if(!p)return;
   $('#st').textContent='開始中';$('#sub').textContent=F.subText;$('#dot').style.background='#f0b429';
  },
  btnCls(b,mode,p){if(!F.btnStyle)return;b.classList.toggle('rr-busy',mode==='busy');b.classList.toggle('rr-prog',mode==='prog');if(p!=null)b.style.setProperty('--rr-p',p+'%')},
  paintBtn(){
   let b=S.btnEl;if(!F.btn||!b)return;
   let n=S.pend?S.pend.ids.size:0,st=latestStatus||{};
   if(live()&&!(st.running&&S.pend.seenRun)){
    b.disabled=true;b.textContent=F.busyText||(F.btn==='steps'||F.btn==='steps2'?'受付済み ✓':'開始中…');o.btnCls(b,'busy',0);
   }else if(F.btn==='steps2'&&st.running&&S.pend&&S.pend.seenRun){
    let done=(st.queue_completed_ids||[]).length+(st.queue_failed_ids||[]).length,tot=(st.batch_job_ids||[]).length||n;
    b.disabled=false;b.textContent=F.runLabel||('完了 '+done+'/'+tot);o.btnCls(b,'prog',Math.round(done/Math.max(1,tot)*100));
   }else if(F.btn==='steps'&&st.running&&S.pend&&S.pend.seenRun){
    let done=(st.queue_completed_ids||[]).length+(st.queue_failed_ids||[]).length,tot=(st.batch_job_ids||[]).length||n;
    b.disabled=true;b.textContent='実行中 '+done+'/'+tot;
   }else{b.disabled=false;b.textContent=S.btnText;b.style.minWidth='';o.btnCls(b,'',0);S.btnEl=null}
  },
  paintNow(){paintRowProgress();o.paintSt();o.paintBtn()},
  onStatus(s){
   if(S.pend&&s.running&&(!S.pend.wasRunning||s.run_id!==S.pend.rid0))S.pend.seenRun=true;
   if(S.pend&&S.pend.seenRun&&F.btn!=='steps'&&F.btn!=='steps2')S.pend.t=Math.min(S.pend.t,Date.now()-4001);
   if(S.pend&&!s.running&&S.pend.seenRun)S.pend=null;
   o.paintBtn();
  },
  skipRow(el,sig){if(!F.light)return false;if(el._sig===sig)return true;el._sig=sig;return false},
  skipCq(d){
   if(!F.light)return false;let s=latestStatus||{};
   let sg=JSON.stringify([d,commandQueueOpen,s.running,s.execution_mode,s.current_job_id,s.queue_completed_ids,s.queue_failed_ids,s.queue_running_ids,s.batch_job_ids,(s.parallel_lines||[]).map(l=>[l.job,l.percent])]);
   if(sg===S.sig)return true;S.sig=sg;return false;
  },
  burst(){
   if(!F.burst||S.busy)return;S.busy=true;let t0=Date.now();
   let step=async()=>{try{await poll()}catch{}if(Date.now()-t0<3000&&((S.pend&&!S.pend.seenRun)||!(latestStatus&&latestStatus.running)))setTimeout(step,F.burstMs||250);else S.busy=false};
   setTimeout(step,F.burstMs||250);
  },
  async run(ids,btn){
   resetProgressView();
   let st=latestStatus||{},idle=!st.running&&!Object.keys(rowQueue).length;
   let targets=ids||cfg.jobs.filter(j=>j.enabled!==false).map(j=>j.id);
   S.pend={t:Date.now(),ids:new Set(targets),idle,rid0:st.run_id,wasRunning:!!st.running,seenRun:false};
   if(F.btn&&btn){if(!S.btnEl){S.btnEl=btn;S.btnText=btn.textContent.trim();btn.style.minWidth=btn.offsetWidth+'px'}}
   if(!F.nodlg)showWaiting('処理を開始しています','APIセッションと実行対象を準備しています...','engine');
   if(F.rows||F.st||F.btn)o.paintNow();
   if(F.cqSync)loadCommandQueue();
   let r=await fetch('/api/run',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({job_ids:ids,parallel_lines:Math.max(1,Math.min(24,Number(cfg?.settings?.api_parallel_lines)||12))})}),d=await r.json();
   if(!F.nodlg)hideWaiting();
   if(!r.ok){S.pend=null;o.paintNow();if(S.btnEl){S.btnEl.disabled=false;S.btnEl.textContent=S.btnText;S.btnEl=null}toast(d.error);return}
   let waits=!!d.joined||!idle||d.position>1;
   if(F.toast==='always'||(F.toast==='wait'&&waits))toast(d.joined?'実行中の処理に加えて、空いているラインですぐ実行します（'+(d.job_names||[]).slice(0,3).join('・')+'）':'実行キュー '+d.position+'番へ追加しました（前の実行が終わってから始まります）');
   if(F.refetch)await Promise.all([poll(),loadCommandQueue()]);else await loadCommandQueue();
   o.burst();
  }};
 return o;
})();
`;

// 画面（static/app.js）の差し替え箇所。どれも 1 回だけ当たることを確かめる。
function proto(src) {
 const rep = (a, b) => {
  const n = src.split(a).length - 1;
  if (n !== 1) throw new Error('差し込み箇所が ' + n + ' 個: ' + a.slice(0, 60));
  src = src.replace(a, () => b);
 };
 // runJobs 全体
 const i0 = src.indexOf('async function runJobs(ids){');
 const i1 = src.indexOf('$(\'#run-all\').onclick=()=>runJobs(null);');
 if (i0 < 0 || i1 < i0) throw new Error('runJobs が見つからない');
 src = src.slice(0, i0) + 'async function runJobs(ids,btn){return RR.run(ids,btn)}' + src.slice(i1);
 rep("$('#run-all').onclick=()=>runJobs(null);", "$('#run-all').onclick=()=>runJobs(null,$('#run-all'));");
 rep("if(ids.length)runJobs(ids)};", "if(ids.length)runJobs(ids,$('#run-selected'))};");
 // poll
 rep("latestStatus=s;lastRunning=s.running;", "latestStatus=s;lastRunning=s.running;RR.onStatus(s);");
 rep("$('#st').textContent=s.running?'処理中':s.step==='error'", "$('#st').textContent=s.running?'処理中':RR.stPend()?'開始中':s.step==='error'");
 rep("$('#sub').textContent=s.running?s.step_label:(", "$('#sub').textContent=s.running?s.step_label:RR.stPend()?RR.subTxt():(");
 rep("(s.last_finished_at||'実行待ち')", "(RR.fmt(s.last_finished_at)||'実行待ち')");
 rep("$('#dot').style.background=s.running?'#f0b429':", "$('#dot').style.background=s.running||RR.stPend()?'#f0b429':");
 // 実行キューの欄
 rep("let st=latestStatus||{},running=!!st.running;", "let st=RR.fakeSt(latestStatus),running=!!st.running;");
 rep("let overallTotal=batchLen+queuedJobs,", "let overallTotal=batchLen+queuedJobs+RR.cqPendN(running,d),");
 rep("anyQueue=running||d.items.length>0;", "anyQueue=running||d.items.length>0||RR.cqPendOn(running,d);");
 rep("if(!running&&!d.items.length){summary.innerHTML='<span class=\"cq-badge cq-idle\">待機なし</span>';}", "if(RR.cqPendOn(running,d)){summary.innerHTML='<span class=\"cq-badge cq-run\">開始中 '+RR.S.pend.ids.size+'件</span>'}else if(!running&&!d.items.length){summary.innerHTML='<span class=\"cq-badge cq-idle\">待機なし</span>';}");
 // 行（動く縞）
 rep("bar.classList.toggle('guess',live.cls==='is-running'&&live.measured===false);", "bar.classList.toggle('guess',live.cls==='is-running'&&live.measured===false);bar.classList.toggle('rr-indet',!!live.indet);");
 // 行
 rep("let id=el.dataset.jobid,live=rowLive[id];", "let id=el.dataset.jobid,live=rowLive[id]||RR.pendLive(id);if(RR.skipRow(el,JSON.stringify([live,rowQueue[id]])))return;");
 // キュー一覧
 rep("applyRowQueueProgress(d);if(!list||!summary)return;", "applyRowQueueProgress(d);if(!list||!summary)return;if(RR.skipCq(d))return;");
 return PRE + src;
}

if (typeof module !== 'undefined') module.exports = { VARIANTS, proto };
