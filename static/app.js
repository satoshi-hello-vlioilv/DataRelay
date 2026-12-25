const UI_BUILD='1.72.0-web';
// 固定長テキストの既定（本体の TEXT_TABLE_DEFAULT と同じ値。片方だけ変えない）。
const TEXT_TABLE_DEFAULT='DATA';
let cfg,editing=null,editingFrom=null,editingRule=null,sortDir=1,scheduleInfo={},freshInfo={},rowLive={},rowQueue={},statusFailCount=0,serverLostShown=false;
// 読取マスタは一覧の描画（sourceCell）からも読むので、ここで先に用意する。
let layoutCache=[],layoutMeta={encodings:[],units:[],trims:[],modes:[],delimiters:[],quotes:[],types:[],stamp_formats:[],max_scale:9,date_format_default:'YYYYMMDD',datetime_format_default:'YYYYMMDDHHMMSS',type_formats:{}},layEditing=null,laySearch='';
let joinCache=[],joinMeta={types:[],formats:[],layouts:[],max_sources:8},jnEditing=null,jnSearch='',
    jnProbe={},jnPreviewTimer=null,jnColMode='auto',
    jnCandidates=[],jnCandLoaded=false,jnPickFor=-1,jnPickQ='',jnPickIdx=0,
    jnMode={},jnHints={},jnHintBusy={},jnHintOpen={};const $=s=>document.querySelector(s),$$=s=>[...document.querySelectorAll(s)],E=s=>String(s??'').replace(/[&<>"']/g,x=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[x]));const uid=()=>crypto.randomUUID?crypto.randomUUID():'10000000-1000-4000-8000-100000000000'.replace(/[018]/g,c=>(c^crypto.getRandomValues(new Uint8Array(1))[0]&15>>c/4).toString(16));/* randomUUID は、暗号化していない所（http）には無い。同じ形の番号を、同じ OS の乱数から作る */function toast(t){let el=$('#toast'),top=[...document.querySelectorAll('dialog[open]')].pop();(top||document.body).appendChild(el);el.textContent=t;el.style.display='block';setTimeout(()=>el.style.display='none',2500)}/* 知らせは開いているダイアログの中に出す（外に出すと覆いの下に隠れる。2.6.0） *//* 設定は変えた瞬間に保存する。保存ボタンの押し忘れで、画面に見えている設定と
   実際に使われる設定が食い違うことがあったため、押す操作そのものを無くした。 */
let saveTimer=null,saveSeq=0,saveRetry=0;
function saveState(text,kind){let e=$('#dirty');if(e){e.textContent=text;e.className='autosave-state '+(kind||'')}}
/* 共通設定の値は、欄を触った時点で cfg.settings へ入る（renderSettingFields）。送る中身は cfg から作る（putConfig） */
/* 「あとで決める」のあと。直した内容は画面に残っているので、選び直す入口を下の帯に置く */
const clockText=()=>new Date().toLocaleTimeString('ja-JP',{hour:'2-digit',minute:'2-digit',second:'2-digit'});
function saveLater(n){
 saveState(`まだ保存していません（ほかの画面と重なった変更 ${n} 件）`,'is-ng');
 let b=document.createElement('button');b.type='button';b.className='save-choose';b.textContent='残すほうを選んで保存する';b.onclick=()=>saveSettingsNow();$('#dirty')?.append(b);
}
function scheduleSave(delay=450){clearTimeout(saveTimer);saveTimer=setTimeout(()=>saveSettingsNow(),delay)}
function saveFailed(why){if(saveRetry<3){saveRetry++;saveState(`保存できません（${why}）／${saveRetry}回目の再試行をします`,'is-ng');scheduleSave(3000)}else saveState(`保存できません（${why}）／画面を再読込してやり直してください`,'is-ng');return false}
async function saveSettingsNow(){clearTimeout(saveTimer);saveTimer=null;if(!cfg)return false;let seq=++saveSeq;saveState('保存しています','is-saving');try{let r=await putConfig();if(seq!==saveSeq)return true;if(r.later){saveLater(r.later);return false}if(!r.ok)return saveFailed(r.error);saveRetry=0;saveState('自動保存しました '+clockText(),'is-ok');return true}catch(e){if(seq!==saveSeq)return true;return saveFailed('サーバーへ届きませんでした')}}
/* 対象の編集画面は下書き（editing）を触っているので、閉じるまで保存しない。 */
function dirty(){if($('#editor')?.open||$('#rule-editor')?.open)return;saveRetry=0;saveState('変更を保存しています','is-saving');scheduleSave()}
/* 有効・無効は「設定」ではなく「状態」。一覧のバッジ・右クリック・編集画面の
   どこで切り替えても、その場で一覧へ出て、その場で保存する。

   編集画面の下書きは閉じるまで保存しない（dirty が編集中を素通りする）。その
   ルールに乗せていたせいで、編集画面で切り替えても一覧のバッジが変わらず、
   「設定を反映」を押さずに閉じると黙って元へ戻っていた。ここだけは cfg へ
   直接書いて即保存する。下書き（editing）には触らないので、ほかの編集途中の
   項目が巻き添えで保存されることはない。 */
async function setJobsEnabled(ids,on){
 on=!!on;
 let hit=(cfg?.jobs||[]).filter(j=>ids.includes(j.id)&&j.enabled!==on);
 if(!hit.length)return true;               // 未保存の新規対象は「設定を反映」で確定する
 hit.forEach(j=>{j.enabled=on});
 if(editing&&ids.includes(editing.id)){
  editing.enabled=on;
  let box=$('#m-enabled');if(box&&box.checked!==on)box.checked=on;
 }
 render();
 // 絞り込みが「有効のみ」「無効のみ」のときは、切り替えた行が一覧から外れる。
 // 黙って消えると消したように見えるので、どこへ行ったのかを言う。
 let gone=hit.filter(j=>!document.querySelector(`#jobs-body tr[data-id="${CSS.escape(j.id)}"]`)).length;
 toast((hit.length>1?`${hit.length}件`:`「${hit[0].name}」`)+`を${on?'有効':'無効'}にしました`
       +(gone?`（${gone>1?`${gone}件が`:''}いま見ている「${JOB_STATE[jobView]?.word||'絞り込み'}」から外れました）`:''));
 saveRetry=0;
 let saved=await saveSettingsNow();loadFreshness();return saved;
}
function setJobEnabled(id,on){return setJobsEnabled([id],on)}
document.addEventListener('visibilitychange',()=>{if(document.visibilityState==='hidden'&&saveTimer)saveSettingsNow()});
window.addEventListener('beforeunload',()=>{if(!saveTimer||!cfg)return;clearTimeout(saveTimer);saveTimer=null;try{fetch('/api/config',{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify(cfg),keepalive:true})}catch{}});const MASTER_TABS=['paths','layouts','joins','mqueries'];
function showPane(p){
 $$('nav [data-p],#subnav button,section').forEach(x=>x.classList.remove('on'));   // data-p が画面を選ぶボタン（設定の左の一覧も nav の中にある）
 $('#'+p)?.classList.add('on');
 document.body.dataset.pane=p;closeJobPops();
 let inMasters=MASTER_TABS.includes(p);
 // 上のタブは「いま何の話をしているか」を指す。下の段に居るあいだは共通設定を点けたまま。
 document.querySelector(`nav button[data-p="${inMasters?'paths':p}"]`)?.classList.add('on');
 let sub=$('#subnav');
 if(sub){sub.hidden=!inMasters;if(inMasters)sub.querySelector(`button[data-p="${p}"]`)?.classList.add('on')}
 if(p==='logs')loadLog();
 if(p==='calendar')openCalendar();
 if(p==='viewer')loadViewerJobs();
 if(p==='layouts')openLayouts();
 if(p==='joins')openJoins();
 if(p==='mqueries')openMQueries();
}
$$('nav [data-p],#subnav button').forEach(b=>b.onclick=()=>showPane(b.dataset.p));
// 一覧の「入力」欄が読取マスタの名前を出すので、最初に一度だけ読んでおく。
Promise.all([loadLayouts(),loadJoins(),mqLoad()]).then(()=>{if(typeof cfg!=='undefined'&&cfg)render()});
const paths={default_output_folder:['既定の出力先','folder'],rne_folder:['RNE の置き場','folder'],backup_folder:['控えの置き場','folder'],text_folder:['テキストの置き場','folder'],accdb_template:['ACCDB の雛形','file',[['Access Database','*.accdb'],['すべて','*.*']]],symnavim_conf:['symnavim.conf（接続情報の取り込み元）','file',[['CONFファイル','*.conf'],['すべて','*.*']]]};
const PATH_HOME={symnavim_conf:'#pathform-conn'};   // ほかは「場所」の #pathform
let waitingTimer=null,waitingStarted=0;function waitingEngineLabel(context='common'){return context==='api'||context==='engine'?'NAVIGATOR API':'COMMON OPERATION'}function showWaiting(title='確認中',detail='処理を続行しています...',context='common'){let d=$('#waiting-dialog');$('#waiting-engine').textContent=waitingEngineLabel(context);$('#waiting-title').textContent=title;$('#waiting-detail').textContent=detail;waitingStarted=Date.now();clearInterval(waitingTimer);let tick=()=>{let sec=Math.floor((Date.now()-waitingStarted)/1000);$('#waiting-elapsed').textContent=`経過 ${String(Math.floor(sec/60)).padStart(2,'0')}:${String(sec%60).padStart(2,'0')}`};tick();waitingTimer=setInterval(tick,1000);if(!d.open)d.showModal()}function hideWaiting(){clearInterval(waitingTimer);waitingTimer=null;let d=$('#waiting-dialog');if(d?.open)d.close()}// パスの欄の下の行（2.2.4。案の比較は tests/ui-proposals/2026-10-path-kind）。基準の札（置き場 │ \rne）と書き換えのボタン、
// 置き場に無くてほかの場所の物を使っているときだけ黄色の帯。書き方の種類と在りかはサーバー（navi_paths.locate）だけが決める
// （2.2.3 までは画面が「ドライブ名か \\ で始まらなければ相対」と見ていて、<PC>\… も %USERPROFILE%\… も相対と出ていた）。
// 基準の言葉（置き場・データの基準・アプリの場所・このPC）もサーバー（navi_paths.BASE_LABEL）が w.label・w.primary_label で渡す
const PATH_WORD={abs:'絶対パス',unc:'共有（UNC）',empty:'未設定'};
function pathWhereHtml(w,value){
 let k=w.kind,tog=k==='rel'?['absolute','絶対パスに書き換える']:(k==='abs'||k==='unc')?['relative','相対パスに書き換える']:null;
 let chip=PATH_WORD[k]?`<span class="pw-chip">${PATH_WORD[k]}</span>`
  :`<span class="pw-crumb is-${w.fell?'fell':k}" title="${E(w.resolved)}"><b>${k==='env'?'利用者ごと':E(w.label)}</b><span>${E(k==='env'?String(value).replace(/^(%[^%]+%|~|\$\w+)/,''):w.rest)}</span></span>`;
 return `<div class="pw-line">${chip}${tog?`<button type="button" class="pw-toggle" data-mode="${tog[0]}">${tog[1]}</button>`:''}</div>`
  +(w.fell?`<div class="pw-band">⚠ ${E(w.note)}</div>`:'')}
async function describePath(value,folder){
 let r=await fetch('/api/path-convert',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({value,mode:'absolute',folder})});
 return (await r.json()).where}
async function convertPath(input,mode){showWaiting('パス変換中',mode==='relative'?'置き場からの相対パスへ書き換えています...':'実際の絶対パスを解決しています...');try{let r=await fetch('/api/path-convert',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({value:input.value,mode,folder:input._pathFolder?.()})}),d=await r.json();if(!r.ok)return toast(d.error);input.value=d.value;input.dispatchEvent(new Event('change'));input._refreshPathControl?.();dirty()}finally{hideWaiting()}}
// 書き方が相対か（最後に調べた答え。参照で選び直したとき、相対だった欄は相対へ戻す）
function wasRelativePath(input){return input.dataset.pathKind==='rel'}
function enhancePathInput(input,kind='folder',folder=null){if(!input||input.dataset.pathEnhanced)return;input.dataset.pathEnhanced='1';input._pathFolder=folder||(()=>undefined);
 let tools=document.createElement('div');tools.className='path-tools pw';input.closest('label')?.appendChild(tools);let seq=0,timer=0;
 async function refresh(){let n=++seq,v=input.value;try{let w=await describePath(v,input._pathFolder());if(n!==seq)return;input.dataset.pathKind=w.kind;tools.innerHTML=pathWhereHtml(w,v);let t=tools.querySelector('.pw-toggle');if(t)t.onclick=()=>convertPath(input,t.dataset.mode)}catch(e){}}
 input.addEventListener('input',()=>{clearTimeout(timer);timer=setTimeout(refresh,250)});input._refreshPathControl=refresh;refresh()}
function refreshPathControls(root){(root||document).querySelectorAll('[data-path-enhanced]').forEach(i=>i._refreshPathControl?.())}
/* what: 何を選ぶのか（「出力先のフォルダー」など）。サーバー版の小窓の見出しに使う */
async function browse(kind,initial,types,what){showWaiting('参照画面を準備中','設定中のパスを解決して、その場所から開きます...');try{let url=kind==='folder'?'/api/pick-folder':'/api/pick-file',r=await fetch(url,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({initial,types,what})}),d=await r.json();if(!r.ok)toast(d.error);return d.path||''}finally{hideWaiting()}}
async function checkConfiguredPath(item,jobId){showWaiting('ファイル存在確認中','設定場所と周辺フォルダーを検索しています...');try{let r=await fetch('/api/path-check',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({item,job_id:jobId})}),d=await r.json();if(!r.ok)return toast(d.error);showPathResult(d)}finally{hideWaiting()}}function showPathResult(d){let box=$('#suggest-content');if(d.ok){box.innerHTML=`<p class="path-ok">存在を確認しました。</p><code>${E(d.resolved)}</code>`}else if(d.candidates?.length){box.innerHTML=`<p class="path-ng">設定先には存在しません。</p><p>設定値: <code>${E(d.configured)}</code></p><p>実在する修正候補:</p><div class="candidate-list">${d.candidates.map(x=>`<div class="candidate"><code>${E(x)}</code><button class="apply-suggestion" data-path="${E(x)}">このパスへ修正</button></div>`).join('')}</div>`;box.querySelectorAll('.apply-suggestion').forEach(b=>b.onclick=async()=>{let r=await fetch('/api/apply-path-suggestion',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({item:d.item,job_id:d.job_id,candidate:b.dataset.path})}),x=await r.json();if(r.ok){$('#path-suggestion').close();toast('設定を修正しました');await init()}else toast(x.error)})}else{box.innerHTML=`<p class="path-ng">ファイルが見つかりません。</p>${(d.tried||[]).length>1?`<p>探した順:</p><ol class="pw-tried">${d.tried.map(x=>`<li><b>${E(x.label)}</b> <code>${E(x.path)}</code></li>`).join('')}</ol>`:`<p>確認先: <code>${E(d.resolved)}</code></p>`}<p class="reselect">上2階層・下1階層の検索範囲にも候補がありません。参照ボタンから再指定してください。</p>`}if(!$('#path-suggestion').open)$('#path-suggestion').showModal()}

/* 出力形式の一覧はここ1か所（並び・拡張子・表示名・使い道・注記）。この並びが、出力形式のプルダウンと「同時に出す形式」のボタンの並びになる
   （プルダウンの選択肢は下で、ボタンは ALL_FORMATS から作る）。形式を足す・並べ替えるときは、ここだけを直す。
   並び: Parquet・SQLite3・TXT・CSV・EXCEL・ACCESS（Parquet が既定。新しい対象の初期値は DEFAULT_FORMAT）。 */
const FORMATS={parquet:{ext:'.parquet',name:'Parquet',use:'BI・分析で読む',note:'Excelでは直接開けません。Power BI・DuckDB・Python(pandas) などで読みます。列の型（数値・日付）はそのまま入ります'},
 sqlite3:{ext:'.sqlite3',name:'SQLite3',use:'アプリ・BIから読む'},txt:{ext:'.txt',name:'TXT',use:'タブ区切りで取り込む'},csv:{ext:'.csv',name:'CSV',use:'そのまま配る・取り込む'},
 xlsx:{ext:'.xlsx',name:'EXCEL',use:'Excelで開く'},accdb:{ext:'.accdb',name:'ACCESS',use:'Accessで使う'}};
/* 新しく作る対象の出力形式の初期値。読めない値の戻し先（normalizeFormat・サーバーの normalize_output_format）は、別に SQLite3 のまま */
const DEFAULT_FORMAT='parquet';
function expectedExt(f){return FORMATS[normalizeFormat(f)]?.ext||'.sqlite3'}
function normalizeFormat(f){f=String(f||'').trim().toLowerCase();return ({sqlite:'sqlite3',db:'sqlite3',access:'accdb',excel:'xlsx',xls:'xlsx'}[f]||f||'sqlite3')}
function canonicalOutputFile(name,format){let ext=expectedExt(format),leaf=String(name||'output').trim(),dot=leaf.lastIndexOf('.');if(dot>0)leaf=leaf.slice(0,dot);/* 語幹の末尾にある形式名は削らない（勤怠CSV.csv が 勤怠.csv になっていた）。
   削るのは、本当に拡張子が二重のとき（勤怠.csv.csv）だけ。サーバー側と同じ決まり。 */
leaf=leaf.replace(/\.(?:sqlite3|sqlite|accdb|xlsx|xls|csv|txt|parquet)$/i,'');return (leaf||'output')+ext}
function outputStem(name){let leaf=String(name||'').trim(),dot=leaf.lastIndexOf('.');if(dot>0)leaf=leaf.slice(0,dot);leaf=leaf.replace(/(?:sqlite3|sqlite|accdb|xlsx|xls|csv|txt|parquet)$/i,'');return leaf}
function updateFixedNameNote(){let f=normalizeFormat($('#m-format')?.value),ext=expectedExt(f),stem=(($('#m-output-file')?.value||'').trim()||'output');if($('#m-ext-suffix'))$('#m-ext-suffix').textContent=ext;if($('#m-format-note'))$('#m-format-note').textContent=`選択中: ${formatName(f)}（拡張子 ${ext}）／ 最終ファイル名 → ${outputStem(stem)||'output'}${ext}${FORMATS[f]?.note?' ／ '+FORMATS[f].note:''}`}
function syncOutputExtension(){let f=normalizeFormat($('#m-format')?.value),i=$('#m-output-file');if($('#m-format'))$('#m-format').value=f;if(i)i.value=outputStem(i.value);updateFixedNameNote();renderAlsoFormats()}
/* ==== 同時に出す形式 ========================================================
   抽出（問い合わせと転送）は形式に関係なく共通で、そこから先の変換だけが違う。
   だから形式を足しても増えるのは変換と公開だけで、取り直しは起きない。
   選ぶ側にその関係が見えないと「もう1回走らせるのでは」と思えてしまうので、
   選んだ結果できるファイルを、その場に名前で並べる。 */
const ALL_FORMATS=Object.keys(FORMATS);
{let sel=document.getElementById('m-format');if(sel)sel.innerHTML=ALL_FORMATS.map(k=>`<option value="${k}">${FORMATS[k].name} (${FORMATS[k].ext})</option>`).join('')}
const FORMAT_USE=Object.fromEntries(ALL_FORMATS.map(k=>[k,FORMATS[k].use]));
function alsoFormats(){
 let f=normalizeFormat($('#m-format')?.value);
 return (editing?.extra_formats||[]).map(normalizeFormat).filter((x,i,a)=>x!==f&&a.indexOf(x)===i);
}
function alsoToggle(f){
 let cur=alsoFormats(),i=cur.indexOf(f);
 if(i<0){if(cur.length>=4)return toast('同時に出せるのは、主の形式のほかに4つまでです');cur.push(f)}
 else cur.splice(i,1);
 editing.extra_formats=cur;renderAlsoFormats();dirty()
}
function alsoPlanNames(){
 let f=normalizeFormat($('#m-format')?.value),stem;
 if(currentNamingMode()==='template'){
  let p=$('#m-name-preview');stem=outputStem((p?.textContent||'').trim())
 }
 if(!stem)stem=outputStem($('#m-output-file')?.value||'')||'output';
 return [f].concat(alsoFormats()).map(x=>({format:x,file:stem+expectedExt(x)}));
}
/* 索引に使う列。カンマ区切りで受け取り、空と重複を落として最大4つまで。
   どの列があるかは調査済みの列一覧から出す（打ち間違いを減らす）。 */
function indexColumns(){
 let raw=($('#m-index-columns')?.value||'').split(/[,、]/).map(x=>x.trim()).filter(Boolean);
 return raw.filter((x,i)=>raw.indexOf(x)===i).slice(0,4);
}
function fillIndexSuggestions(cols){
 let dl=$('#suggest-index-columns');if(!dl)return;
 dl.innerHTML=(cols||[]).slice(0,400).map(x=>`<option value="${E(x)}">`).join('');
}
/* 索引はSQLite3だけの話。他の形式では出しても意味がないので隠す。 */
function updateIndexField(){
 let on=[normalizeFormat($('#m-format')?.value)].concat(alsoFormats()).includes('sqlite3');
 let f=$('#m-index-field'),n=$('#m-index-note');
 if(f)f.style.display=on?'':'none';
 if(n)n.style.display=on?'':'none';
}
function renderAlsoFormats(){
 let box=$('#m-also');if(!box)return;
 let f=normalizeFormat($('#m-format')?.value),on=alsoFormats();
 box.innerHTML=ALL_FORMATS.map(x=>x===f
  ?`<span class="af-chip is-primary" title="出力形式で選んでいる形式です">${E(formatName(x))}<i>主</i></span>`
  :`<button type="button" class="af-chip${on.includes(x)?' on':''}" data-f="${E(x)}" aria-pressed="${on.includes(x)}">`
   +`${E(formatName(x))}<i>${E(FORMAT_USE[x]||'')}</i></button>`).join('');
 box.querySelectorAll('.af-chip[data-f]').forEach(b=>b.onclick=()=>alsoToggle(b.dataset.f));
 let plan=$('#m-also-plan');if(!plan)return;
 let names=alsoPlanNames();
 plan.className='af-plan'+(on.length?' on':'');
 updateIndexField();
 plan.innerHTML=on.length
  ?`<b>1回の実行でできるファイル（${names.length}件）</b><div class="af-files">`
    +names.map((x,i)=>`<span class="af-file${i?'':' is-primary'}"><i>${E(formatName(x.format))}</i><b>${E(x.file)}</b></span>`).join('')
    +`</div><small>抽出は1回のままです。増えるのは変換と公開だけなので、別々に実行するより速く済みます。`
    +(on.includes('accdb')?'ACCESSはテンプレートが要ります（設定 → 変換環境）。':'')+`</small>`
  :`<small>選ばなければ、これまでどおり ${E(formatName(f))} だけを出します。</small>`;
}
function formatName(f){return FORMATS[f]?.name||f}
function segmentHtml(segments){return (segments||[]).map(s=>s.var?`<span class="fname-var">${E(s.text)}</span>`:E(s.text)).join('')}
/* 一覧の「管理名称」の下に出す短い説明。入力の種類で、意味を持つ項目が違う。
     テーブル名 … SQLite3・ACCESSへ出すときだけ使う（CSVやEXCELでは使わない）
     シート名   … RNEの読込シート（入力側）と、EXCELへ出すとき（出力側）
     読込形式   … RNEの読み方。固定長テキストや結合には無い区別
   関係のない項目を並べると、そこに設定としての意味があるように見えてしまう。
   固定長テキストの行に「Page1」と出ていたのがこれで、シートという概念そのものが無い。
   full=true では、短く切らずに全部を返す（マウスを当てたときの説明用）。 */
/* その対象の「入力の名前」。並べ替えと検索が、RNE以外でも同じように効くようにする。 */
const folderName=p=>String(p||'').split(/[\\/]/).filter(Boolean).pop()||'';
function jobSourceName(j){
 let src=j.source||'rne';
 if(src==='text')return String(j.text_path||'').split(/[\\/]/).pop()||'';
 if(src==='folder')return folderName(j.folder?.path);
 if(src==='join'){let r=joinCache.find(x=>x.id===j.recipe_id);return r?r.name:''}
 if(src==='mquery'){let q=mqCache.find(x=>x.id===j.query_id);return q?q.name:''}
 return j.rne||'';
}
function jobFormats(j){return [normalizeFormat(j.output_format),...(j.extra_formats||[]).map(normalizeFormat)]}
function jobMetaCell(j,full){
 let src=j.source||'rne',f=jobFormats(j),bits=[];
 if(j.table&&f.some(x=>x==='sqlite3'||x==='accdb'))bits.push('テーブル '+j.table);
 if(j.sheet&&(src==='rne'||f.includes('xlsx')))bits.push('シート '+j.sheet);
 // 読込形式は、既定（詳細データ）と違うときだけ行に出す
 if(src==='rne'&&j.type&&(full||j.type!=='詳細データ'))bits.push('読込 '+j.type);
 return bits.join(' / ');
}
/* 1行目は形式の札とファイル名、2行目は置く場所。入力データのセルと同じ組み方にして、左右を見比べられるようにする。
   （2.238.0 で「出力先」の列をここへまとめた。案の比べ方は tests/ui-proposals/2026-12-rows） */
function outputFileCell(j,common){
 // 変数扱いはバックエンドが実トークンの有無で判定した output_is_variable のみ。単に変数欄へ入力しただけでは変数バッジを出さない。
 let isVar=j.output_is_variable,segs=j.output_file_segments||[];
 let name=isVar?(segs.length?segmentHtml(segs):E(j.output_file_preview||'(実行時に決定)')):E(j.output_file);
 let tag=colOpt('file','sub')?`<i class="src-tag">${E(formatName(j.output_format))}</i>`:'';
 return `<div class="primarytext out-name" title="${E(isVar?j.output_pattern||'':j.output_file)}">${tag}${isVar?'<span class="name-var-badge">変数</span>':''}<span class="nm">${name}</span>${alsoBadge(j)}${variantBadge(j)}</div>`
  +outputPlace(j,common);
}
function alsoBadge(j){
 // 1回の実行で複数の形式が出る対象は、一覧の時点で分かるようにする。
 let x=(j.extra_formats||[]).map(normalizeFormat);
 if(!x.length)return '';
 return `<span class="also-badge" title="1回の抽出から同時に出します: ${E(x.map(formatName).join(' / '))}">＋${x.map(formatName).join('・')}</span>`;
}function scheduleSummary(r){if(r.type==='daily')return `毎日 ${r.time}`;if(r.type==='weekdays')return `${(r.weekdays||[]).map(x=>'月火水木金土日'[x]).join('・')} ${r.time}`;if(r.type==='monthly')return `毎月 ${(r.month_days||[]).join(',')}日 ${r.time}`;if(r.type==='interval')return `${r.interval_minutes||60}分間隔`;if(r.type==='specific_dates')return `${(r.dates||[]).length}日指定 ${r.time}`;return ''}function typeName(t){return {daily:'毎日',weekdays:'曜日指定',monthly:'月日指定',interval:'一定間隔',specific_dates:'特定日'}[t]||t}
/* 道具の段のポップオーバー（絞り込み・表示）。開くのは1つだけ。外を押す・Esc・タブを替えると閉じる */
/* ==== 対象の状態（2.236.0。案の比べ方は tests/ui-proposals/2026-12-notice） ====
   1件の対象は、いつも次のどれか1つ。言葉と色と並びはここだけで決め、件数の切り替え・一覧の区切り・グループの見出し・
   行の札・帯の知らせが同じ物を使う（同じ事実を「要対応」「確認待ち」「処理失敗」と言い分けない）。
   判定はサーバー（/api/freshness）。無効の対象は判定に入らないので、画面で足す */
const JOB_STATE={
 failed:{word:'失敗',tone:'ng'},
 held:{word:'未反映',tone:'ng',hint:'実行はできたが、共有先のファイルへ差し替えられていない'},
 stale:{word:'古い',tone:'warn',hint:'予定より遅れている、またはしばらく実行していない'},
 never:{word:'未実行',tone:'new',hint:'まだ1度も実行していない'},
 ok:{word:'正常',tone:'ok',hint:'前回の実行が成功し、データも新しい'},
 off:{word:'無効',tone:'off',hint:'自動でも「全件実行」でも動かさない'}};
const PINNED=['failed','held'];      // グループがあっても、いちばん上へ集める状態（人が直さないと進まない）
let jobView='',freshReady=false;     // jobView: 件数の切り替えで見ている状態（空はすべて）
const jobState=j=>!j.enabled?'off':freshInfo[j.id]?.state||(scheduleInfo[j.id]?.last_run?'ok':'never');
const countStates=jobs=>{let n={};jobs.forEach(j=>{let k=jobState(j);n[k]=(n[k]||0)+1});return n};
const failedCount=()=>(cfg?.jobs||[]).filter(j=>jobState(j)==='failed').length;
function closeJobPops(except){
 $$('.jobbar [aria-controls]').forEach(b=>{let p=$('#'+b.getAttribute('aria-controls'));if(!p||p===except)return;
  p.hidden=true;b.setAttribute('aria-expanded','false')});
}
function toggleJobPop(btn,focus){
 let pop=$('#'+btn.getAttribute('aria-controls'));if(!pop)return;
 let open=pop.hidden;closeJobPops(pop);pop.hidden=!open;btn.setAttribute('aria-expanded',String(open));
 if(open&&focus)setTimeout(()=>focus.focus(),0);
}
/* 絞り込みの要約。いまの条件をボタンに書き、既定から変えているときは色を付ける（開かずに分かる） */
function paintFilterSummary(){
 let q=$('#search').value.trim(),parts=[];
 if(q)parts.push(`「${q}」`);
 let sch=$('#filter-schedule');if(sch.value!=='all')parts.push(sch.selectedOptions[0].textContent);
 let set=parts.length>0;
 $('#filter-summary').textContent=[...parts,$('#sort').selectedOptions[0].textContent].join('・');
 $('#filter-open').classList.toggle('is-set',set);
 $('#search-open').classList.toggle('is-set',!!q);
}
// 人が直さないと進まない行に、左の赤い線を引く（並び順を変えていても、どの行か分かる）
function markFreshRows(){
 $$('#jobs-body tr[data-id]').forEach(tr=>{let j=cfg?.jobs?.find(x=>x.id===tr.dataset.id);tr.classList.toggle('is-ng',!!j&&PINNED.includes(jobState(j)))});
 paintGroupHeads();paintSecHeads();
}
// 検索と予定で絞った対象（件数の切り替えは、この中を数える）
function matched(){
 let q=$('#search').value.trim().toLowerCase(),fs=$('#filter-schedule').value,auto=j=>(j.schedules||[]).some(r=>r.enabled);
 return cfg.jobs.filter(j=>(fs==='all'||(fs==='scheduled')===auto(j))
  &&[j.name,j.rne,j.rne_path,j.text_path,j.folder?.path,jobSourceName(j),j.output_file,j.output_folder,j.table,j.output_format,j.comment].join(' ').toLowerCase().includes(q));
}
const SORT_KEY={name:j=>j.name,rne:jobSourceName,output:j=>j.output_folder||'',schedule:j=>(j.schedules||[]).filter(r=>r.enabled).length};
function sorted(a){
 let key=SORT_KEY[$('#sort').value];
 if(!key)return sortDir<0&&$('#sort').value==='order'?a.slice().reverse():a;      // 状態ごと・登録順は、登録の並びのまま
 return a.slice().sort((x,y)=>(typeof key(x)==='number'?key(x)-key(y):String(key(x)).localeCompare(String(key(y)),'ja'))*sortDir);
}
/* 件数の切り替え: 全体の内訳を見せ、押すとその状態だけになる。0件の状態は、ふだん見る3つ（失敗・未実行・正常）だけ残す */
function paintJobTabs(jobs){
 let n=countStates(jobs),box=$('#job-tabs');
 let tab=(k,word,c,tone,hint)=>`<button type="button" class="jt ${tone}${k===jobView?' on':''}${c?'':' is-zero'}" data-view="${k}" aria-pressed="${k===jobView}" title="${E(hint)}">${word} <b>${c}</b></button>`;
 box.innerHTML=tab('','すべて',jobs.length,'all','すべての対象を見る')
  +(freshReady?Object.entries(JOB_STATE).filter(([k])=>n[k]||k===jobView||['failed','never','ok'].includes(k)).map(([k,x])=>tab(k,x.word,n[k]||0,x.tone,`${x.word}の対象だけを見る${x.hint?`（${x.hint}）`:''}`)).join(''):'');
}
/* ==== 状態ごとの区切り ====
   並びが「実行の状態ごと」（既定。表の「状態」の列は有効・無効のこと）のとき、一覧を状態で区切る。区切りには 何件・なぜ・次にすること を書く。
   失敗は原因が同じ物どうしでまとめる（1つ直せば何件直るかが分かる）。原因が多いときは1つにまとめ、行に理由を出す。
   グループを使っているときは、失敗と未反映だけを上に集め、残りはグループのまま並べる */
const CAUSE_MAX=3;
let secs=[],secSig='';
const sectioned=()=>freshReady&&$('#sort').value==='state';
const baseName=p=>String(p||'').split(/[\\/]/).filter(Boolean).pop()||'';
const inputPath=j=>{let k=j.source||'rne';return k==='text'?j.text_path:k==='folder'?j.folder?.path:k==='rne'?(j.rne_path||j.rne):''};
// 記録の1行目を「何が起きたか」と「どのファイルか」に分ける（場所の全体は、かざすと出る）
const failCause=j=>splitCause(scheduleInfo[j.id]?.last_detail);
function splitCause(detail){
 let text=String(detail||'').split('\n')[0].trim(),m=text.match(/^(.{2,80}?)[:：]\s*(\S.*[\\/].+)$/);
 return {text,lead:m?m[1]:text,file:m?baseName(m[2]):''};
}
// 直し方の案内（2文目から）を除いた、何が起きたか。直すボタンや見出しと並べるときに使う
const causeBrief=c=>c.lead.split('。')[0];
// 1つの文にする: 「テキストファイルが見つかりません: …\a.csv」→「テキストファイル a.csv が見つかりません」
function causeHtml(c,brief){
 if(brief)c={...c,lead:causeBrief(c)};
 let f=c.file&&`<b class="sec-file">${E(c.file)}</b>`,m=f&&c.lead.match(/^(.*?(?:ファイル|フォルダー))([がをに].+)$/);
 return m?`${E(m[1])} ${f} ${E(m[2])}`:[E(c.lead)||'理由は記録されていません',f].filter(Boolean).join(' ');
}
// 原因から、直す画面（secActs の名前）を決める。一覧の帯とログが同じ決まりを使う。分からなければ空
function causeFix(c,jobs){
 let paths=[...new Set(jobs.map(inputPath).filter(Boolean))];
 if(/見つかりません/.test(c.lead)&&paths.length===1&&(!c.file||baseName(paths[0])===c.file))return 'input';
 return /接続情報/.test(c.text)?'login':'';
}
function failGroups(jobs){
 let by=new Map();jobs.forEach(j=>{let c=failCause(j);by.has(c.text)?by.get(c.text).jobs.push(j):by.set(c.text,{key:'failed',cause:c,jobs:[j]})});
 return by.size>CAUSE_MAX?[{key:'failed',jobs}]:[...by.values()];
}
/* 一覧に出す行の並び。{sec}＝状態の区切り・{head}＝グループの見出し・{job}＝対象。区切りに入った行は sec を持つ */
function listRows(a,grouped){
 secs=[];
 let plain=()=>grouped?groupRows(a):a.map(job=>({job}));
 if(!sectioned())return plain();
 let out=[],of={};a.forEach(j=>(of[jobState(j)]||=[]).push(j));
 for(let k in JOB_STATE){
  if(!of[k]||(grouped&&!jobView&&!PINNED.includes(k)))continue;
  for(let s of k==='failed'?failGroups(of[k]):[{key:k,jobs:of[k]}]){
   let i=secs.push(s)-1;out.push({sec:i});
   if(!grouped||PINNED.includes(k))s.jobs.forEach((job,x)=>out.push({job,sec:i,end:grouped&&x===s.jobs.length-1}));
  }
 }
 if(grouped&&(!jobView||!PINNED.includes(jobView)))out.push(...groupRows(a,j=>PINNED.includes(jobState(j))));
 return out;
}
const SEC_ICON={failed:'<path d="M12 4l9 16H3z"/><path d="M12 10v4.5M12 17.4v.1"/>',held:'<path d="M12 4l9 16H3z"/><path d="M12 10v4.5M12 17.4v.1"/>',
 stale:'<circle cx="12" cy="12" r="8.5"/><path d="M12 7v5.2l3.4 2"/>',never:'<circle cx="12" cy="12" r="8.5" stroke-dasharray="3.2 3.2"/>',
 ok:'<circle cx="12" cy="12" r="8.5"/><path d="M8.3 12.2l2.6 2.6 4.8-5.2"/>',off:'<circle cx="12" cy="12" r="8.5"/><path d="M6.2 6.2l11.6 11.6"/>'};
const secActs={
 run:{text:n=>`${n}件を実行`,go:s=>runJobs(s.jobs.map(j=>j.id))},
 rerun:{text:n=>`${n}件を実行し直す`,go:s=>runJobs(s.jobs.map(j=>j.id))},
 manual:{text:n=>`手動の ${n}件を実行`,go:s=>runJobs(s.jobs.filter(j=>!freshInfo[j.id]?.next_run).map(j=>j.id))},
 input:{text:()=>'入力の場所を直す',go:s=>s.jobs.length>1?openInputFix(s.jobs):openEditor(s.jobs[0])},
 login:{text:()=>'接続を設定する',go:()=>openSettingsPane('conn')},
};
// 区切りの1行: なぜ（note）と、次にすること（acts。先頭の main だけ濃い）
function secSay(s){
 let n=s.jobs.length,uniq=f=>[...new Set(s.jobs.map(f).filter(Boolean))];
 if(s.key==='failed'){
  let c=s.cause;
  if(!c)return {note:'原因は対象ごとに違います（行に書いてあります）',acts:[['rerun',n]]};
  let main=causeFix(c,s.jobs);
  if(main==='input')c={...c,file:baseName(uniq(inputPath)[0])};
  return {note:causeHtml(c,!!main),title:c.text,main,acts:[...(main?[[main,n]]:[]),...(n>1?[['rerun',n]]:[])]};      // 1件なら、行の「実行」で足りる
 }
 if(s.key==='held'){let w=uniq(j=>freshInfo[j.id]?.hold_reason);return {note:w.length===1?E(w[0]):'共有先のファイルへ差し替えられていません。空くと自動で差し替えます',title:uniq(j=>(freshInfo[j.id]?.hold_advice||[]).join('\n')).join('\n'),acts:[]}}
 if(s.key==='stale'){
  let late=s.jobs.filter(j=>freshInfo[j.id]?.expect_source==='schedule').length;
  return {note:[late?`予定より遅れ ${late}件`:'',n-late?`しばらく実行なし ${n-late}件`:''].filter(Boolean).join('・'),acts:[['run',n]]};
 }
 if(s.key==='never'){
  let auto=s.jobs.filter(j=>freshInfo[j.id]?.next_run).length,man=n-auto,stop=schedPause?.paused;
  return {note:!auto?'自動実行の予定はありません。実行を押すと始まります'
    :stop?`自動実行を止めています。予定のある ${auto}件は、再開すると動きます`
    :man?`${auto}件は予定の時刻に自動で実行します。手動の ${man}件は、実行を押すと始まります`:'予定の時刻に自動で実行します',
   acts:man?[[auto?'manual':'run',man]]:[]};
 }
 return {note:s.key==='off'?'自動でも「全件実行」でも動きません':'',acts:[]};
}
function secBarHtml(s){
 let x=JOB_STATE[s.key],say=secSay(s);
 return `${gsvg(SEC_ICON[s.key],16)}<b>${x.word} ${s.jobs.length}件</b><span class="sec-note" title="${E(say.title||'')}">${say.note}</span>`
  +say.acts.map(([k,n])=>`<button type="button" class="tbtn${k===say.main?' add':''}" data-sec-act="${k}">${secActs[k].text(n)}</button>`).join('');
}
const secHeadHtml=(r,cols,gap)=>(gap?`<tr class="grp-gap" aria-hidden="true"><td colspan="${cols.length}"></td></tr>`:'')
 +`<tr class="sec-head ${JOB_STATE[secs[r.sec].key].tone}" data-sec="${r.sec}"><td colspan="${cols.length}"><div class="sec-bar">${secBarHtml(secs[r.sec])}</div></td></tr>`;
function paintSecHeads(){
 $$('#jobs-body tr.sec-head').forEach(h=>{let s=secs[h.dataset.sec],bar=h.querySelector('.sec-bar'),html=s&&secBarHtml(s);if(html&&bar._html!==html){bar._html=html;bar.innerHTML=html}});
}
/* 状態が変わったら区切り直す。実行中・選んでいる間・つかんでいる間は行を動かさない（見ている行が逃げない）。次の読み直しで追いつく */
const stateSig=()=>(cfg?.jobs||[]).map(j=>{let k=jobState(j);return j.id+k+(k==='failed'?failCause(j).text:'')}).join('|')+freshReady;
function syncSections(){
 if(!cfg||!$('#job-tabs')||stateSig()===secSig)return;
 if(latestStatus?.running||dnd||$('#jobs-body tr.selected'))return paintJobTabs(matched());
 render();
}
/* 同じ入力を使う対象の、入力の場所をまとめて直す（1件ずつ開かせない） */
let fixJobs=[];
function openInputFix(jobs){
 fixJobs=jobs;let path=inputPath(jobs[0]);
 $('#fi-title').textContent=`${jobs.length}件の入力の場所を直す`;
 $('#fi-names').textContent=jobs.map(j=>j.name).join('・');
 $('#fi-path').value=path;fixNote();$('#input-fix').showModal();$('#fi-path').select();
}
function fixNote(){
 let v=$('#fi-path').value.trim(),same=!v||v===inputPath(fixJobs[0]||{});
 $('#fi-save').disabled=same;$('#fi-run').textContent=same?`${fixJobs.length}件を実行し直す`:`直して ${fixJobs.length}件を実行し直す`;
}
async function saveInputFix(run){
 let v=$('#fi-path').value.trim(),ids=fixJobs.map(j=>j.id);if(!v)return toast('入力の場所を入れてください');
 (cfg.jobs||[]).filter(j=>ids.includes(j.id)).forEach(j=>{let k=j.source||'rne';
  if(k==='text')j.text_path=v;else if(k==='folder')j.folder={...j.folder,path:v};else{j.rne_path=v;j.rne=baseName(v)}});
 $('#input-fix').close();render();saveRetry=0;
 if(!await saveSettingsNow())return toast('保存できませんでした。実行はしていません');
 toast(`${ids.length}件の入力の場所を直しました`);if(run)runJobs(ids);
}
// 出力先リンク: 1回クリックでフォルダーを開き、2回で詳細（設定編集）を開く。
// ブラウザは1回目のclickを先に配ってからdblclickを出すので、待たずに開くと必ずフォルダーが先に出てしまう。
// そこで開く動作だけを DBLCLICK_WINDOW ぶん遅らせ、その間に2回目が来たら取り消して詳細へ回す。
// フォルダーを開くのはエクスプローラーの起動を伴うので、この程度の遅れは体感に出ない。
//
// 2回目の判定は dblclick イベントに頼らず、自前で間隔を測る。dblclick が出るかどうかは
// OS側のダブルクリック速度の設定しだいで、そこが遅い環境では2連打が「単発クリック2回」として
// 届き、フォルダーが開いてしまうため。自前で測れば、どの環境でも同じ間隔で判定できる。
const DBLCLICK_WINDOW=400;   // Windowsのダブルクリック既定は500ms。実際の操作はおおむね300ms以内。
function bindOutputLink(l,j){
 let timer=null,last=0;
 l.title=`${l.dataset.path||''}\nクリックで出力先を開く / ダブルクリックで詳細を開く`;
 l.onclick=e=>{
  e.preventDefault();e.stopPropagation();
  let now=Date.now();
  if(timer&&now-last<DBLCLICK_WINDOW){        // 2回目: フォルダーを開くのは取りやめて詳細へ
   clearTimeout(timer);timer=null;last=0;openEditor(j);return;
  }
  last=now;clearTimeout(timer);
  timer=setTimeout(()=>{timer=null;openOutputFolder(l.dataset.path)},DBLCLICK_WINDOW);
 };
 // dblclick も来るが、詳細は上のclickで開き終えている。ここでは取り消しだけして二重に開かない。
 l.ondblclick=e=>{e.preventDefault();e.stopPropagation();clearTimeout(timer);timer=null};
}
async function openOutputFolder(path){
 try{
  let r=await fetch('/api/open-path',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({path})}),d=await r.json();
  if(r.ok&&d.ok)toast('出力先を開きました');else toast(d.error||'出力先を開けませんでした');
 }catch{toast('出力先を開けませんでした')}
}
// 「選択を実行」は、選んだ件数をボタン自身に出す。押してから「選択してください」と
// 叱るのではなく、押せるかどうかが押す前に分かるようにする。
/* 選択しているのは「行」であって、チェックの四角ではない。1.88.0までは
   .rowcheck:checked を数えていたので、選択の列を隠した瞬間に「表示対象を選択」も
   「まとめて変更」も黙って効かなくなる。数えるのは行の状態にし、四角はその写しにする。 */
function setAllSelected(on){
 $$('#jobs-body tr[data-id]').forEach(tr=>{tr.classList.toggle('selected',on);
  let cb=tr.querySelector('.rowcheck');if(cb)cb.checked=on});
 updateSelCount();
}
/* 道具の段は場面で中身を入れ替える（2.9.0。案の比べ方は tests/ui-proposals/2026-10-topbar）。
   ふだんは件数・絞り込み・表示・新規追加。1件でも選ぶと、段ごと「選んだ物への操作」になる ――
   選択を実行を帯の全件実行の隣に置かない（押し間違えると取り消しにくい）ためでもある。 */
function updateSelCount(){
 let n=$$('#jobs-body tr.selected').length,b=$('#run-selected'),c=$('#sel-count');
 if(c)c.textContent=n;paintGroupChecks();paintSelection();
 document.querySelector('#jobs .jb-idle')?.toggleAttribute('hidden',!!n);
 document.querySelector('#jobs .jb-sel')?.toggleAttribute('hidden',!n);
 if(n)closeJobPops();
 if(b){b.disabled=!n;b.title=`チェックした ${n}件 を実行します`}
 let e=$('#bulk-edit');
 if(e){e.hidden=n<2;e.title=`選んだ${n}件の出力先・同時出力・有効無効をまとめて変えます`}
 /* 選んだぶんの登録内容を、そのまま持ち出せるようにする。1件から出せる
    （行を右クリックしても同じことができる）。 */
 let x=$('#export-selected');
 if(x)x.title=`選んだ${n}件の登録内容（使う読取マスタ・結合マスタ・予定も一緒に）をZIPで書き出します`;
}
/* ==== まとめて変更 ==========================================================
   出力先の付け替え・同時出力の追加・有効無効の切替は、対象が増えるほど
   1件ずつ開くのが苦痛になる。触った項目だけを、選んだ全部へ適用する。
   触っていない項目はそれぞれの設定のままにする（勝手に揃えない）。 */
function selectedJobs(){
 return $$('#jobs-body tr.selected').map(tr=>cfg.jobs.find(j=>j.id===tr.dataset.id)).filter(Boolean);
}
let bulkAlso=[];
function bulkFields(){
 return $$('#bulk-dialog .bulk-on input:checked').map(x=>x.dataset.bf);
}
function bulkValues(){
 let v={};
 for(let f of bulkFields()){
  if(f==='enabled')v.enabled=$('#bulk-enabled').value==='1';
  if(f==='output_folder')v.output_folder=$('#bulk-output').value.trim();
  if(f==='extra_formats')v.extra_formats=bulkAlso.slice();
  if(f==='skip_if_unchanged')v.skip_if_unchanged=$('#bulk-skip').value==='1';
  if(f==='split_shape')v.split_shape=$('#bulk-shape').value;
 }
 return v;
}
function bulkRender(){
 let on=bulkFields();
 $('#bulk-enabled').disabled=!on.includes('enabled');
 $('#bulk-output').disabled=!on.includes('output_folder');
 $('#bulk-skip').disabled=!on.includes('skip_if_unchanged');
 $('#bulk-shape').disabled=!on.includes('split_shape');
 $$('#bulk-also .af-chip').forEach(b=>b.disabled=!on.includes('extra_formats'));
 let v=bulkValues(),jobs=selectedJobs();
 $('#bulk-apply').disabled=!on.length||!jobs.length;
 let label={enabled:'有効・無効',output_folder:'出力先',extra_formats:'同時に出す形式',
            skip_if_unchanged:'前回と同じなら更新しない',split_shape:'分け方'};
 let show=x=>x===true?'有効':x===false?'無効':Array.isArray(x)?(x.length?x.map(formatName).join('・'):'なし'):(x||'（空）');
 $('#bulk-preview').innerHTML=on.length
  ?`<b>${jobs.length}件に、次の${on.length}項目を適用します</b>`
   +`<ul>${on.map(f=>`<li>${E(label[f])} → <code>${E(show(v[f]))}</code></li>`).join('')}</ul>`
   +`<small>ここに出ていない項目は、それぞれの対象の設定のままです。</small>`
  :'<small>変更したい項目にチェックを入れてください。</small>';
}
function openBulk(){
 let jobs=selectedJobs();
 if(jobs.length<2)return toast('2件以上を選んでから使ってください');
 bulkAlso=[];
 $$('#bulk-dialog .bulk-on input').forEach(x=>x.checked=false);
 $('#bulk-output').value=jobs[0].output_folder||cfg.default_output_folder||'';
 $('#bulk-title').textContent=`選択した${jobs.length}件を変更`;
 $('#bulk-targets').innerHTML=jobs.map(j=>`<span class="bt-chip">${E(j.name)}</span>`).join('');
 $('#bulk-also').innerHTML=ALL_FORMATS.map(x=>
  `<button type="button" class="af-chip" data-f="${E(x)}" aria-pressed="false">${E(formatName(x))}<i>${E(FORMAT_USE[x]||'')}</i></button>`).join('');
 $$('#bulk-also .af-chip').forEach(b=>b.onclick=()=>{
  let i=bulkAlso.indexOf(b.dataset.f);
  if(i<0)bulkAlso.push(b.dataset.f);else bulkAlso.splice(i,1);
  b.classList.toggle('on',i<0);b.setAttribute('aria-pressed',i<0);bulkRender();
 });
 bulkRender();$('#bulk-dialog').showModal();
}
if($('#bulk-edit'))$('#bulk-edit').onclick=openBulk;
$$('#bulk-dialog .bulk-on input').forEach(x=>x.onchange=bulkRender);
['#bulk-enabled','#bulk-output','#bulk-skip','#bulk-shape'].forEach(sel=>{
 let e=$(sel);if(e){e.addEventListener('input',bulkRender);e.addEventListener('change',bulkRender)}});
if($('#bulk-close'))$('#bulk-close').onclick=()=>$('#bulk-dialog').close();
if($('#bulk-cancel'))$('#bulk-cancel').onclick=()=>$('#bulk-dialog').close();
if($('#bulk-apply'))$('#bulk-apply').onclick=async()=>{
 let v=bulkValues(),jobs=selectedJobs();
 if(!Object.keys(v).length||!jobs.length)return;
 for(let j of jobs){
  let i=cfg.jobs.findIndex(x=>x.id===j.id);
  if(i<0)continue;
  let next={...cfg.jobs[i],...v};
  // 同時出力は主の形式と重ねられない。対象ごとに主が違うので、ここで落とす。
  if(v.extra_formats)next.extra_formats=v.extra_formats.filter(f=>f!==normalizeFormat(next.output_format));
  cfg.jobs[i]=next;
 }
 $('#bulk-dialog').close();
 showWaiting('まとめて変更中',`${jobs.length}件へ適用しています...`);
 try{
  let r=await putConfig();
  if(!r.ok)throw Error(r.later?r.error:'保存できませんでした');
  await init();toast(`${jobs.length}件へ変更を適用しました`);
 }catch(e){toast(e.message)}
 finally{hideWaiting()}
};
/* ==== 出力先は、違うところだけ出す =========================================
   1.88.0まで、6件すべてが同じ出力先でも、同じ文字列を6行ぶん全部書いていた。
   244px×6行のうち情報を持っているのは1行ぶんだけで、残りは目を通させるだけの面積
   だった。同じ値は一覧の上で一度だけ言い、行では「共通」と示す。逆に、そこだけ
   違う対象は場所を出す ―― 見つけてほしいのはそちらなので。 */
function commonOutputFolder(list){
 let n={};
 for(let j of list){let v=j.output_folder||cfg.default_output_folder||'';if(v)n[v]=(n[v]||0)+1}
 let best=Object.entries(n).sort((a,b)=>b[1]-a[1])[0];
 // 大半が同じときだけ畳む。半々では「共通」がどちらか分からず、隠すほうが害になる。
 return best&&best[1]>=2&&best[1]/list.length>=.6?best[0]:'';
}
function folderTail(v){let p=String(v||'').replace(/[\\/]+$/,'').split(/[\\/]/);return p[p.length-1]||v||''}
function outputPlace(j,common){
 let mode=colOpt('file','place');if(mode==='none')return '';
 let v=j.output_folder||cfg.default_output_folder||'',same=mode==='smart'&&common&&v===common;
 let text=same?'共通の出力先':mode==='tail'?folderTail(v):v;
 return `<a class="output-link out-place ${same?'is-common':mode==='smart'&&common?'is-other':''}" href="#" data-path="${E(v)}"${text===v?` data-fit="${E(v)}"`:''} title="${E(v||'出力先')}">${E(text)}</a>`;
}
/* 列に入らない場所は、頭からフォルダーの区切りごとに省く。行どうしの違いは末尾に出るので、末尾を残す（全文は触れると出る）。
   幅を全部読んでから書く（行ごとに読み書きを交ぜると、そのたびに並べ直しが走る）。 */
function fitPath(full,width,font,pre=''){
 let parts=full.split(/(?=[\\/](?![\\/]))/),n=0,text=pre+full;
 while(textWidth(text,font)>width&&n<parts.length-1)text=pre+'…'+parts.slice(++n).join('');
 return text;
}
function fitPaths(){
 let fonts={},a=$$('#jobs .tablebox [data-fit]').map(e=>{
  let f=fonts[e.className]||(fonts[e.className]=(c=>`${c.fontWeight} ${c.fontSize} ${c.fontFamily}`)(getComputedStyle(e)));
  return [e,e.clientWidth,f]});
 for(let [e,w,f] of a)if(w)e.textContent=fitPath(e.dataset.fit,w,f,e.dataset.pre||'');
}
/* ==== 一覧の列は、使う人が決める ===========================================
   1.88.0まで、列は8つで固定だった。出力先をフルパスで出すか「共通」と省略するかは
   画面が勝手に決め、行のボタンは実行と詳細の2つに絞っていた。どちらも「たいていの人
   にはこれがよい」という当てずっぽうで、当てが外れた人には直す手段が無かった
   （削除を消したのも、まさにその一例）。
   ここで決められるのは3つ ―― 出すか出さないか、どの順で出すか、その列をどう見せるか。
   決めた内容は設定として残るので、次に開いたときも同じ並びになる。 */
const COLUMNS=[
 {key:'check',name:'選択',w:46,cls:'c-check',head:'',
  why:'まとめて実行・変更するための選択と、ドラッグで並べ替える取っ手'},
 {key:'state',name:'有効',w:58,cls:'c-state',why:'有効か無効か。押すと切り替わります'},
 {key:'name',name:'管理名称',w:168,sort:'name',lock:true,why:'この対象の呼び名。消せません',
  opts:{meta:true,comment:true},
  optUI:[{name:'meta',label:'表・シート名も出す',toggle:true},
         {name:'comment',label:'用途も出す',toggle:true}]},
 {key:'source',name:'入力データ',w:200,sort:'rne',why:'何から作るか（RNE・テキスト・結合・Power Query・フォルダー）'},
 {key:'file',name:'出力ファイル',w:260,sort:'output',why:'出来上がるファイルの名前・形式と、置く場所',
  opts:{sub:true,place:'smart'},
  optUI:[{name:'sub',label:'形式も出す',toggle:true},
         {name:'place',label:'出力先の見せ方',
          choices:[['smart','同じ場所は「共通」と省略'],['full','いつも場所を出す'],['tail','いちばん下のフォルダー名だけ'],['none','出さない']]}]},
 {key:'progress',name:'進捗・次回実行',w:270,cls:'c-progress',
  why:'いつのデータか、次はいつ動くか。実行中はここが進捗になります',
  opts:{metrics:true},optUI:[{name:'metrics',label:'前回の実績も出す（所要・件数・速度）',toggle:true}]},
 {key:'action',name:'操作',cls:'c-action',why:'行から直接押せるボタン',
  opts:{buttons:['run','edit']},
  optUI:[{name:'buttons',label:'出すボタン',
          multi:[['run','実行'],['edit','詳細'],['copy','複製'],['delete','削除']]}]},
];
const ROW_BUTTONS={run:['run-one','','実行'],edit:['edit','secondary','詳細'],
                   copy:['copy-one','secondary','複製'],delete:['delete','danger','削除']};
let colPref={order:[],hidden:[],opt:{}};
function colDef(k){return COLUMNS.find(c=>c.key===k)}
function colOrder(){
 let seen=new Set(),out=[];
 for(let k of (colPref.order||[]))if(colDef(k)&&!seen.has(k)){seen.add(k);out.push(k)}
 // あとから増えた列は末尾へ。古い設定を読んだだけで新しい列が消えると、直しようがない。
 for(let c of COLUMNS)if(!seen.has(c.key))out.push(c.key);
 return out;
}
function colVisible(){return colOrder().filter(k=>colDef(k).lock||!(colPref.hidden||[]).includes(k))}
function colOpt(key,name){
 let d=colDef(key)||{},v=((colPref.opt||{})[key]||{})[name];
 return v===undefined?(d.opts||{})[name]:v;
}
function setColOpt(key,name,value){
 colPref.opt=colPref.opt||{};colPref.opt[key]=Object.assign({},colPref.opt[key],{[name]:value});
 saveColumns();
}
/* 列の幅（2.12.0）: 決めた幅を下限にし、表の幅の余りを、文字が長くなりやすい列（名前・入力・出力ファイル）へ割合で配る。
   隠した列のぶんは下限にも入れない（固定のまま残すと、列を減らしたのに横スクロールが残る） */
const COL_GROW={name:3,source:4,file:4};
// 操作の列は、出すボタンの数だけの幅（ボタン1つ 54px）。rowMore は、サーバー版が足すボタンと、並べ替えられる人か（desktop/server/ui/take.js）
let rowMore={width:0,html:()=>'',reorder:true};
const colBase=k=>k==='action'?24+rowMore.width+54*Math.max(2,(colOpt('action','buttons')||[]).length):colDef(k).w;
function colMinWidth(cols){return cols.reduce((a,k)=>a+colBase(k),0)}
function textWidth(t,font){let c=textWidth.c||(textWidth.c=document.createElement('canvas').getContext('2d'));c.font=font;return Math.ceil(c.measureText(t).width)}
function colWidths(cols){
 let box=document.querySelector('#jobs .tablebox'),avail=Math.max(0,(box?.clientWidth||0)-2),
     grow=k=>COL_GROW[k]||0,extra=Math.max(0,avail-colMinWidth(cols)),g=cols.reduce((a,k)=>a+grow(k),0);
 return Object.fromEntries(cols.map(k=>[k,Math.floor(colBase(k)+(g?extra*grow(k)/g:0))]));
}
function applyColWidths(){
 let ths=$$('#jobs-head th');if(!ths.length)return;
 let cols=ths.map(th=>[...th.classList].find(c=>c.startsWith('col-')).slice(4)),w=colWidths(cols);
 ths.forEach((th,i)=>th.style.width=w[cols[i]]+'px');
}
// 窓の大きさを変えたときや、ほかの画面から戻って表が見えたとき（隠れている間は幅が測れない）に配り直す
if(window.ResizeObserver){let box=document.querySelector('#jobs .tablebox');if(box)new ResizeObserver(()=>requestAnimationFrame(()=>{applyColWidths();fitPaths();pushGroupHeads()})).observe(box)}
function renderJobsHead(cols){
 let head=$('#jobs-head');if(!head)return;
 let w=colWidths(cols);
 head.innerHTML='<tr>'+cols.map(k=>{
  let d=colDef(k),label=d.head===undefined?d.name:d.head;
  return `<th class="col-${k} ${d.cls||''} ${d.sort?'sortable':''}" ${d.sort?`data-sort="${d.sort}"`:''}`
   +` style="width:${w[k]}px">${E(label)}</th>`;
 }).join('')+'</tr>';
 let t=head.closest('table');if(t)t.style.minWidth=colMinWidth(cols)+'px';
 $$('#jobs-head .sortable').forEach(h=>h.onclick=()=>{$('#sort').value=h.dataset.sort;sortDir*=-1;render()});
}
const STOP_BTN=(cls,label='止める',attr='')=>`<button type="button" class="stop-btn ${cls}" ${attr}>${gsvg(GI.stop,12)}${label}</button>`;
function rowActionsHtml(j){
 let on=colOpt('action','buttons')||[],more=rowMore.html(j);
 let want=['run','edit','copy','delete'].filter(x=>on.includes(x));
 if(!want.length&&!more)return '<span class="rowactions-none" title="この列に出すボタンは「列の表示」で選べます">—</span>';
 // 動いている間は「実行」の場所に「止める」を出す（グループの見出しと同じ。出し入れは paintRowProgress）
 return `<div class="rowactions">${more}${STOP_BTN('stop-one')}`+want.map(x=>{
  let [cls,extra,label]=ROW_BUTTONS[x];
  return `<button class="${cls} ${extra}" title="${E(label)}">${E(label)}</button>`;
 }).join('')+`</div>`;
}
function cellHtml(k,j,ctx){
 if(k==='check')return `<span class="drag-handle" title="${ctx.canReorder?'ドラッグで並べ替え（実行する順も変わります）':'並べ替えは検索・絞り込み解除時に有効です'}">⋮⋮</span><input class="rowcheck" type="checkbox" aria-label="${E(j.name)} を選ぶ">`;
 if(k==='state')return `<button type="button" class="state ${j.enabled?'on':'off'}" title="クリックで${j.enabled?'無効':'有効'}にします">${j.enabled?'有効':'無効'}</button>`;
 if(k==='name')return `<div class="primarytext" title="${E(j.name)}">${E(j.name)}</div>`
  +(colOpt('name','meta')?`<div class="subtext" title="${E(jobMetaCell(j,true))}">${E(jobMetaCell(j))}</div>`:'')
  +(colOpt('name','comment')&&j.comment?`<div class="job-comment" title="${E(j.comment)}"><i class="jc-ic">用途</i><span>${E(j.comment)}</span></div>`:'');
 if(k==='source')return sourceCell(j);
 if(k==='file')return outputFileCell(j,ctx.commonOut);
 if(k==='progress')return rowProgressCell(j);
 if(k==='action')return rowActionsHtml(j);
 return '';
}
/* 決めた内容の保存。設定の一部なので、ほかの未保存の編集には触らない軽い受け口へ送る。
   保存に失敗しても画面はそのまま使える（次に開くと既定へ戻る、とだけ言う）。 */
let colSaveTimer=null;
async function saveColumns(){
 render();colDialogNote('この画面での変更は、すぐ一覧に出ます');
 clearTimeout(colSaveTimer);
 colSaveTimer=setTimeout(async()=>{
  try{
   let r=await fetch('/api/settings/columns',{method:'POST',headers:{'Content-Type':'application/json'},
                                              body:JSON.stringify({layout:colPref})});
   if(!r.ok)throw Error();
   if(cfg&&cfg.settings)cfg.settings.column_layout=structuredClone(colPref);
   colDialogNote('保存しました（次に開いたときも同じ並びです）');
  }catch{colDialogNote('保存できませんでした。この画面を閉じるまでは、いまの並びのままです');}
 },250);
}
function colDialogNote(text){let n=$('#col-note');if(n)n.textContent=text}
function loadColumns(){
 let v=(cfg&&cfg.settings&&cfg.settings.column_layout)||{};
 colPref={order:Array.isArray(v.order)?v.order.slice():[],
          hidden:Array.isArray(v.hidden)?v.hidden.slice():[],
          opt:(v.opt&&typeof v.opt==='object')?structuredClone(v.opt):{}};
 // 2.237.0 までの「出力先」の列の決めごとは、出力ファイルの「出力先の見せ方」へ引き継ぐ
 let {folder,...opt}=colPref.opt,old=colPref.hidden.includes('folder')?'none':folder?.mode;
 if(old&&opt.file?.place===undefined)opt.file={...opt.file,place:old};
 colPref={order:colPref.order.filter(k=>k!=='folder'),hidden:colPref.hidden.filter(k=>k!=='folder'),opt};
}
function moveColumn(key,step){
 let o=colOrder(),i=o.indexOf(key),n=i+step;
 if(i<0||n<0||n>=o.length)return;
 o.splice(n,0,o.splice(i,1)[0]);colPref.order=o;saveColumns();renderColumnDialog();
}
function renderColumnDialog(){
 let box=$('#col-list');if(!box)return;
 let order=colOrder(),vis=colVisible();
 box.innerHTML=order.map((k,i)=>{
  let d=colDef(k),on=vis.includes(k);
  let opts=(d.optUI||[]).map(o=>{
   if(o.toggle)return `<label class="col-opt"><input type="checkbox" data-col="${k}" data-opt="${o.name}" ${colOpt(k,o.name)?'checked':''}><span>${E(o.label)}</span></label>`;
   if(o.choices)return `<label class="col-opt col-opt-select"><span>${E(o.label)}</span><select data-col="${k}" data-opt="${o.name}">`
    +o.choices.map(([v,t])=>`<option value="${E(v)}" ${colOpt(k,o.name)===v?'selected':''}>${E(t)}</option>`).join('')+`</select></label>`;
   let picked=colOpt(k,o.name)||[];
   return `<div class="col-opt col-opt-multi"><span>${E(o.label)}</span>`
    +o.multi.map(([v,t])=>`<button type="button" class="col-chip ${picked.includes(v)?'on':''}" data-col="${k}" data-opt="${o.name}" data-val="${E(v)}" aria-pressed="${picked.includes(v)}">${E(t)}</button>`).join('')
    +`</div>`;
  }).join('');
  return `<div class="col-row ${on?'':'is-off'}" draggable="true" data-key="${k}">`
   +`<span class="col-grip" title="つかんで上下に動かすと並び順が変わります">⋮⋮</span>`
   +`<label class="col-show"><input type="checkbox" data-show="${k}" ${on?'checked':''} ${d.lock?'disabled':''}><b>${E(d.name)}</b></label>`
   +`<div class="col-meta"><small>${E(d.why||'')}</small>${opts?`<div class="col-opts">${opts}</div>`:''}</div>`
   +`<div class="col-move"><button type="button" class="secondary" data-up="${k}" ${i===0?'disabled':''} title="1つ上へ">▲</button>`
   +`<button type="button" class="secondary" data-down="${k}" ${i===order.length-1?'disabled':''} title="1つ下へ">▼</button></div>`
   +`</div>`;
 }).join('');
 box.querySelectorAll('[data-show]').forEach(x=>x.onchange=()=>{
  let k=x.dataset.show,h=new Set(colPref.hidden||[]);
  x.checked?h.delete(k):h.add(k);colPref.hidden=[...h];saveColumns();renderColumnDialog();
 });
 box.querySelectorAll('[data-up]').forEach(b=>b.onclick=()=>moveColumn(b.dataset.up,-1));
 box.querySelectorAll('[data-down]').forEach(b=>b.onclick=()=>moveColumn(b.dataset.down,1));
 box.querySelectorAll('input[data-opt]').forEach(x=>x.onchange=()=>setColOpt(x.dataset.col,x.dataset.opt,x.checked));
 box.querySelectorAll('select[data-opt]').forEach(x=>x.onchange=()=>setColOpt(x.dataset.col,x.dataset.opt,x.value));
 box.querySelectorAll('.col-chip').forEach(b=>b.onclick=()=>{
  let cur=(colOpt(b.dataset.col,b.dataset.opt)||[]).slice(),i=cur.indexOf(b.dataset.val);
  if(i<0)cur.push(b.dataset.val);else cur.splice(i,1);
  setColOpt(b.dataset.col,b.dataset.opt,cur);renderColumnDialog();
 });
 bindColumnDnD(box);
}
function bindColumnDnD(box){
 let src=null;
 box.querySelectorAll('.col-row').forEach(row=>{
  row.ondragstart=e=>{src=row.dataset.key;row.classList.add('dragging');try{e.dataTransfer.setData('text/plain',src)}catch{}};
  row.ondragend=()=>{src=null;box.querySelectorAll('.col-row').forEach(x=>x.classList.remove('dragging','col-over'))};
  row.ondragover=e=>{e.preventDefault();if(row.dataset.key!==src)row.classList.add('col-over')};
  row.ondragleave=()=>row.classList.remove('col-over');
  row.ondrop=e=>{
   e.preventDefault();row.classList.remove('col-over');
   if(!src||row.dataset.key===src)return;
   let o=colOrder(),from=o.indexOf(src),to=o.indexOf(row.dataset.key);
   /* 先に抜くと、下方向(from<to)では添字が1つ詰まって「相手の後ろ」に入る。目印の線は
      相手の上端にしか出ないので、同じ操作なのに向きで結果が変わっていた。常に線のとおり
      「相手の前」へ入れる。 */
   let moved=o.splice(from,1)[0];o.splice(from<to?to-1:to,0,moved);colPref.order=o;saveColumns();renderColumnDialog();
  };
 });
}
function openColumnDialog(){
 renderColumnDialog();colDialogNote('');
 let d=$('#col-dialog');if(d)d.showModal();
}
if($('#col-config'))$('#col-config').onclick=openColumnDialog;
if($('#col-close'))$('#col-close').onclick=()=>$('#col-dialog').close();
if($('#col-done'))$('#col-done').onclick=()=>$('#col-dialog').close();
if($('#col-reset'))$('#col-reset').onclick=()=>{
 colPref={order:[],hidden:[],opt:{}};saveColumns();renderColumnDialog();
 colDialogNote('既定に戻しました');
};
function render(){
 let all=matched(),body=$('#jobs-body');
 if(jobView&&!cfg.jobs.some(j=>jobState(j)===jobView))jobView='';      // 見ていた状態が1件も無くなったら（全部直ったら）、すべてへ戻す
 let a=sorted(jobView?all.filter(j=>jobState(j)===jobView):all),canReorder=rowMore.reorder&&!$('#search').value.trim()&&!jobView&&$('#filter-schedule').value==='all';
 secSig=stateSig();paintJobTabs(all);
 let cols=colVisible(),ctx={canReorder,commonOut:commonOutputFolder(a)};
 renderJobsHead(cols);
 // 子のグループの行は、管理名称を段の深さぶん字下げする（どの段の行か、見出しまで戻らずに分かる）
 let grouped=hasGroups(),rowHtml=({job:j,end,sec})=>`<tr data-id="${E(j.id)}" data-sec="${sec??''}" draggable="${canReorder}" class="${canReorder?'reorderable':''}${end?' grp-end':''}${j.enabled?'':' is-off'}"${grouped&&sec===undefined&&groupParts(groupOf(j)).length>1?` style="--rd:${groupParts(groupOf(j)).length-1}"`:''}>`
  +cols.map(k=>`<td class="col-${k} ${colDef(k).cls||''}">${k==='name'&&grouped&&sec!==undefined&&groupOf(j)?`<div class="sec-path">${E(groupLabel(groupOf(j)))}</div>`:''}${cellHtml(k,j,ctx)}</td>`).join('')
  +`</tr>`;
 // グループがあれば、見出しの行で区切る。畳んだグループの行は作らない（見出しに件数と状態が出る）
 body.innerHTML=listRows(a,grouped).map(r=>r.job?rowHtml(r):r.sec!==undefined?secHeadHtml(r,cols,grouped):groupHeadHtml(r,cols,canReorder)).join('');
 body.closest('.tablebox')?.classList.toggle('is-grouped',grouped);
 bindGroupHeads(body);bindListDnD(body);paintGroupFold();paintRowProgress();
 let tb=body.closest('.tablebox');if(tb&&!tb.dataset.grpPush){tb.dataset.grpPush='1';tb.addEventListener('scroll',()=>requestAnimationFrame(pushGroupHeads),{passive:true})}applyScheduleCells();updateSelCount();$('#empty').hidden=a.length>0;
 // 大半が同じ出力先なら、その場所は列の見出しに1度だけ書く（行には「共通の出力先」）。表の上に段を足さない
 let fth=$('#jobs-head th.col-file'),co=E(ctx.commonOut||'');
 if(fth&&co&&colOpt('file','place')==='smart')fth.insertAdjacentHTML('beforeend',`<a class="th-sub output-link" href="#" data-path="${co}" data-pre="共通: " data-fit="${co}" title="${co}">共通: ${co}</a>`);
 fitPaths();
 // グループの見出しは表の見出しのすぐ下に残す（長いグループの途中でも、どのグループの行か分かる）。
 // 表の見出しの高さは「共通: 出力先」を足したあとで測り、1px 下へ潜らせて隙間から行が透けないようにする
 let thead=$('#jobs-head');if(thead)body.parentElement.style.setProperty('--jobs-th',Math.max(0,thead.getBoundingClientRect().height-1)+'px');
 pushGroupHeads();
 let lc=$('#jobs-head .output-link');if(lc)lc.onclick=e=>{e.preventDefault();e.stopPropagation();openOutputFolder(lc.dataset.path)};
 paintFilterSummary();body.querySelectorAll('tr[data-id]').forEach(tr=>{let j=cfg.jobs.find(x=>x.id===tr.dataset.id);tr.onmousedown=e=>{if(e.shiftKey)e.preventDefault()};tr.onclick=e=>{if(!e.target.closest('button,a,input'))pickRow(tr,e,!tr.classList.contains('selected'))};let cb=tr.querySelector('.rowcheck');if(cb)cb.onclick=e=>{e.stopPropagation();pickRow(tr,e,cb.checked)};tr.ondblclick=e=>{if(!e.target.closest('button,input,select,a'))openEditor(j)};let ed=tr.querySelector('.edit');if(ed)ed.onclick=()=>openEditor(j);let st=tr.querySelector('.state');if(st)st.onclick=e=>{e.stopPropagation();setJobEnabled(j.id,!j.enabled)};let ro=tr.querySelector('.run-one');if(ro)ro.onclick=()=>runJobs([j.id]);let cp=tr.querySelector('.copy-one');if(cp)cp.onclick=()=>duplicateJob(j);let dl=tr.querySelector('.rowactions .delete');if(dl)dl.onclick=()=>deleteJob(j);let l=tr.querySelector('.output-link');if(l)bindOutputLink(l,j);tr.oncontextmenu=e=>{if(e.target.closest("a.output-link"))return;e.preventDefault();showJobContextMenu(e,j,tr)}})}
/* ==== 対象のグループ（2.11.0。2.12.0 で5階層・ドラッグ・範囲選択。案の比べ方は tests/ui-proposals/2026-10-job-groups・2026-10-job-groups2） ====
   グループは対象ごとの「グループの道筋」1つ（j.group。例: 生産・品質/品質/圧延）。空はグループなし。5階層まで。
   1件でもグループがあると、一覧はグループの木の順（見出し → そのグループの対象 → 子のグループ）に見出しの行で区切る。
   ・いちばん上の段のグループ1つが、白いカード1枚（見出しも中の行も入る。見た目の案の比べ方は tests/ui-proposals/2026-12-group-look）
   ・見出し: 畳む・名前・件数・いつもと違う状態（失敗・未実行など）・実行中の進み具合・グループを実行・操作。数と実行は子のグループも含む
   ・グループの並びは一覧の並びで最初に出てくる順。対象の並び（問い合わせ順）はいつも木の順にそろえて保存する
   ・畳んだかどうかはこの PC の画面だけの好み（localStorage）。検索している間は、当たった行のあるグループを開いて見せる
   保存の決まり（段の区切り・階層の数・1段の長さ）は desktop/core/src/config.rs と同じ。 */
const GROUP_CLOSED_KEY='datarelay-groups-closed',GROUP_SEP='/',GROUP_DEPTH=5,GROUP_PART_MAX=40;
let groupClosed=new Set();
try{groupClosed=new Set(JSON.parse(localStorage.getItem(GROUP_CLOSED_KEY)||'[]'))}catch{}
function saveGroupClosed(){try{localStorage.setItem(GROUP_CLOSED_KEY,JSON.stringify([...groupClosed]))}catch{}}
function normGroup(s){
 if(typeof s!=='string')return '';
 return s.split(GROUP_SEP).map(p=>p.replace(/\s+/g,' ').trim().slice(0,GROUP_PART_MAX)).filter(Boolean).slice(0,GROUP_DEPTH).join(GROUP_SEP);
}
const groupOf=j=>normGroup(j?.group||'');
const groupParts=p=>p?p.split(GROUP_SEP):[];
const groupParent=p=>groupParts(p).slice(0,-1).join(GROUP_SEP);
const groupLeaf=p=>groupParts(p).pop()||'グループなし';
const groupLabel=p=>p?groupParts(p).join(' › '):'グループなし';
// そのグループ（子のグループも含む）に入るか。グループなし（''）は、どこにも入っていない対象だけ
const inGroup=(g,p)=>p?(g===p||g.startsWith(p+GROUP_SEP)):!g;
const hasGroups=()=>(cfg?.jobs||[]).some(j=>groupOf(j));
/* グループの木。対象の並びで最初に出てくる順に、親の下へ子を並べる。親だけのグループ（対象が無く子だけある）も節になる */
function groupTree(jobs=cfg?.jobs||[]){
 let root={path:'',kids:[]},map=new Map([['',root]]);
 for(let j of jobs){
  let parts=groupParts(groupOf(j));
  for(let i=1;i<=parts.length;i++){let p=parts.slice(0,i).join(GROUP_SEP);if(!map.has(p)){let n={path:p,kids:[]};map.set(p,n);map.get(parts.slice(0,i-1).join(GROUP_SEP)).kids.push(n)}}
 }
 return root;
}
function walkTree(node,f,depth=0){for(let k of node.kids){f(k,depth);walkTree(k,f,depth+1)}}
// グループの道筋を木の順（親 → 子）に並べたもの
function groupOrder(){let out=[];walkTree(groupTree(),n=>out.push(n.path));return out}
function treeNode(root,path){let hit=null;walkTree(root,n=>{if(n.path===path)hit=n});return hit}
// 木の順に対象を並べる: グループの対象 → 子のグループ。グループなしは最後。グループの中の順は今の順のまま
function jobsInTreeOrder(root=groupTree(),jobs=cfg?.jobs||[]){
 let out=[];
 (function emit(n){if(n.path)out.push(...jobs.filter(j=>groupOf(j)===n.path));for(let k of n.kids)emit(k)})(root);
 return out.concat(jobs.filter(j=>!groupOf(j)));
}
// 畳んだか: 自分か、上の段のどれかを畳んでいれば隠れる。検索している間は畳まない
const groupSearching=()=>!!$('#search')?.value.trim();
function groupIsClosed(path){return groupClosed.has(path)&&!groupSearching()}
function setGroupClosed(path,closed){closed?groupClosed.add(path):groupClosed.delete(path);saveGroupClosed();render()}
function openGroupPath(path){let ps=groupParts(path),hit=false;for(let i=1;i<=ps.length;i++)if(groupClosed.delete(ps.slice(0,i).join(GROUP_SEP)))hit=true;if(hit)saveGroupClosed();return hit}
const groupJobs=path=>(cfg?.jobs||[]).filter(j=>inGroup(groupOf(j),path));
/* 一覧に出す行の組み立て。a は絞り込み・並べ替えを済ませた対象。返すのは見出しと行の並び。
   end は、いちばん上の段のグループ（カード1枚）の最後の行。above は、上の区切りへ集めた対象（見出しの件数には入れ、行は出さない） */
function groupRows(a,above=()=>false){
 let out=[],shown=p=>a.filter(j=>groupOf(j)===p&&!above(j));
 let root=groupTree();
 for(let k of root.kids)(function emit(n,depth){
  let sub=a.filter(j=>inGroup(groupOf(j),n.path));if(!sub.length)return;
  out.push({head:n.path,depth,shown:sub.length});
  if(groupIsClosed(n.path))return;
  shown(n.path).forEach(j=>out.push({job:j}));
  for(let c of n.kids)emit(c,depth+1);
 })(k,0);
 let none=shown('');
 if(none.length){out.push({head:'',depth:0,shown:a.filter(j=>!groupOf(j)).length});if(!groupIsClosed(''))none.forEach(j=>out.push({job:j}))}
 out.forEach((r,i)=>{let n=out[i+1];r.end=!n||(!n.job&&!n.depth)});
 return out;
}
// いつもと違う状態だけを出す（正常の数は出さない）。言葉と色は JOB_STATE
function groupChipsHtml(jobs){
 // この回で済んだ対象は数えない（判定の読み直しを待たずに、見出しの数を進み具合と合わせる）
 let n=countStates(jobs.filter(j=>rowLive[j.id]?.cls!=='is-done'||!j.enabled));
 return freshReady?Object.entries(JOB_STATE).filter(([k])=>k!=='ok'&&n[k]).map(([k,x])=>`<span class="grp-chip ${x.tone}">${x.word} ${n[k]}</span>`).join(''):'';
}
const GI={down:'<path d="M6 9.5l6 6 6-6"/>',right:'<path d="M9.5 6l6 6-6 6"/>',play:'<path d="M8 5.5v13l10.5-6.5z"/>',more:'<circle cx="5.5" cy="12" r="1.4"/><circle cx="12" cy="12" r="1.4"/><circle cx="18.5" cy="12" r="1.4"/>',stop:'<rect x="6" y="6" width="12" height="12" rx="1.5" fill="currentColor"/>',fold:'<path d="M7 14.5l5-5 5 5"/>'};
const gsvg=(d,w=14)=>`<svg viewBox="0 0 24 24" width="${w}" height="${w}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d}</svg>`;
function groupHeadHtml(r,cols,reorder){
 let path=r.head,closed=groupIsClosed(path),all=groupJobs(path),leaf=groupLeaf(path),label=groupLabel(path),ncols=cols.length,
     // まとめて選ぶチェックは、行のチェックと縦に揃う位置に置く（チェックの列を先頭に出しているとき）
     ck=cols[0]==='check'&&ncols>1,crumb=groupParts(groupParent(path));
 return (r.depth?'':`<tr class="grp-gap" aria-hidden="true"><td colspan="${ncols}"></td></tr>`)
  +`<tr class="grp-head${closed?' is-closed':''}${r.depth?' is-sub':''}${r.end?' grp-end':''}" data-group="${E(path)}" data-depth="${r.depth}" style="--depth:${r.depth}"`
  +` draggable="${reorder&&!!path}">`
  +`<td colspan="${ncols}"><div class="grp-bar${ck?` has-ck${reorder?' has-dh':''}`:''}">`
  +(ck?`<input class="grp-ck" type="checkbox" title="「${E(label)}」の対象をまとめて選ぶ" aria-label="「${E(label)}」の対象をまとめて選ぶ">`:'')
  +`<span class="grp-indent" aria-hidden="true"></span>`
  +`<button type="button" class="grp-tw" aria-expanded="${!closed}" title="${closed?'開く':'畳む'}（見出しを押しても同じ）">${gsvg(closed?GI.right:GI.down,15)}</button>`
  +(crumb.length?`<span class="grp-crumb" title="${E(label)}">${E(crumb.join(' › '))} ›</span>`:'')
  +`<b class="grp-name" title="${E(label)}">${E(leaf)}</b><span class="grp-n">${all.length}件${r.shown!==all.length?`<small>（表示 ${r.shown}）</small>`:''}</span>`
  +`<span class="grp-chips">${groupChipsHtml(all)}</span>`
  // 畳んだときは、中の対象の名前を並べる（開かずに何が入っているか分かる）
  +(closed?closedNamesHtml(path,all):'<span class="grp-sp"></span>')
  +`<span class="grp-live" hidden></span>`
  +`<button type="button" class="grp-run" title="「${E(label)}」の有効な対象をまとめて実行します（子のグループも）">${gsvg(GI.play)}グループを実行</button>`
  +`<button type="button" class="grp-stop" hidden title="このグループの実行を止めます">${gsvg(GI.stop,12)}止める</button>`
  +`<button type="button" class="grp-more" aria-haspopup="menu" title="グループの操作" aria-label="グループの操作">${gsvg(GI.more,16)}</button>`
  +`</div></td></tr>`;
}
// 畳んだ見出しに並べる中身: 子のグループを先に「計測（2件）」と分けて、そのあとにこのグループの対象の名前
function closedNamesHtml(path,all){
 let node=treeNode(groupTree(),path),kids=(node?.kids||[]).map(n=>`${groupLeaf(n.path)}（${groupJobs(n.path).length}件）`),
     own=all.filter(j=>groupOf(j)===path).map(j=>j.name),items=[...kids,...own],shown=items.slice(0,6);
 return `<span class="grp-names" title="${E([...kids.map(k=>'▸ '+k),...own].join('\n'))}">`
  +shown.map((t,i)=>i<kids.length?`<b>▸ ${E(t)}</b>`:E(t)).join('・')+(items.length>6?` ほか${items.length-6}件`:'')+`</span>`;
}
// 実行中の様子を見出しへ（行の進み具合と同じ rowLive・rowQueue から数える）
function paintGroupHeads(){
 $$('#jobs-body tr.grp-head').forEach(h=>{
  let path=h.dataset.group,jobs=groupJobs(path),st={run:0,done:0,wait:0,err:0};
  jobs.forEach(j=>{let l=rowLive[j.id];if(l)st[l.cls==='is-running'?'run':l.cls==='is-done'||l.cls==='is-stopped'?'done':l.cls==='is-error'?'err':'wait']++;else if(rowQueue[j.id])st.wait++});
  let total=st.run+st.done+st.wait+st.err,busy=st.run+st.wait>0,live=h.querySelector('.grp-live'),run=h.querySelector('.grp-run');
  h.querySelector('.grp-chips').innerHTML=groupChipsHtml(jobs);
  live.hidden=!busy;
  if(busy)live.innerHTML=`<span>${st.run?'実行中':'待ち'} ${st.done+st.err} / ${total}</span><i><b style="width:${Math.round((st.done+st.err)/total*100)}%"></b></i>`+(st.err?`<em>失敗 ${st.err}</em>`:'');
  // 実行中は「グループを実行」の場所に「止める」を出す（次にできることを、同じ場所で）
  run.hidden=busy;h.querySelector('.grp-stop').hidden=!busy;
 });
 paintGroupChecks();
}
const rowsOfGroup=path=>$$('#jobs-body tr[data-id]').filter(tr=>inGroup(groupOf(cfg.jobs.find(j=>j.id===tr.dataset.id)),path));
// 見出しのチェック: グループ（子も含む）の行が全部選ばれていれば入、一部なら途中（−）
function paintGroupChecks(){
 $$('#jobs-body tr.grp-head').forEach(h=>{
  let ck=h.querySelector('.grp-ck');if(!ck)return;
  let rows=rowsOfGroup(h.dataset.group),n=rows.filter(tr=>tr.classList.contains('selected')).length;
  ck.checked=!!rows.length&&n===rows.length;ck.indeterminate=n>0&&n<rows.length;
 });
}
function runGroup(path){
 let ids=groupJobs(path).filter(j=>j.enabled).map(j=>j.id);
 if(!ids.length)return toast(`「${groupLabel(path)}」に有効な対象がありません`);
 runJobs(ids);
}
// 並べ替え・グループの付け替えのあとは、対象の並びを木の順にそろえて保存する（見た目の順＝問い合わせ順）
async function commitGroups(message){
 cfg.jobs=jobsInTreeOrder();
 if(!sectioned()){$('#sort').value='order';sortDir=1}
 render();if(message)toast(message);
 saveRetry=0;await saveSettingsNow();
}
// 対象をグループへ移す（行をまとめる・右クリック・見出しへ落とす で共通）。移した対象は、そのグループの最後へ
async function setJobsGroup(ids,path){
 path=normGroup(path);
 let hit=(cfg?.jobs||[]).filter(j=>ids.includes(j.id)&&groupOf(j)!==path);
 if(!hit.length)return;
 hit.forEach(j=>{j.group=path});
 cfg.jobs=[...cfg.jobs.filter(j=>!hit.includes(j)),...hit];
 openGroupPath(path);
 await commitGroups((hit.length>1?`${hit.length}件`:`「${hit[0].name}」`)+(path?`を「${groupLabel(path)}」へ移しました`:'をグループから外しました'));
}
// 道筋の付け替え: from とその下の段を、すべて to の下へ（名前を変える・グループを動かす・解く で共通）
function retargetGroup(from,to){
 groupJobs(from).forEach(j=>{let g=groupOf(j);j.group=normGroup(to+g.slice(from.length))});
 let moved=[...groupClosed].filter(p=>inGroup(p,from));moved.forEach(p=>{groupClosed.delete(p);let q=normGroup(to+p.slice(from.length));if(q)groupClosed.add(q)});saveGroupClosed();
}
// 下の段のいちばん深いところまでの段の数（自分を1とする）
const groupHeight=path=>Math.max(1,...groupJobs(path).map(j=>groupParts(groupOf(j)).length-groupParts(path).length+1));
async function renameGroup(path,leaf){
 leaf=normGroup(String(leaf||'').split(GROUP_SEP).join(' '));
 let parent=groupParent(path),to=parent?parent+GROUP_SEP+leaf:leaf;
 if(!leaf||to===path)return;
 retargetGroup(path,to);
 await commitGroups(`グループ「${groupLabel(path)}」を「${groupLabel(to)}」にしました`);
}
/* グループを動かす: target の前・後ろ（同じ段の兄弟として）か、target の中（子として）へ。5階層を超えるときは動かさない */
async function moveGroupTo(src,target,mode){
 if(!src||src===target)return;
 if(target&&inGroup(target,src))return toast('グループを自分の中へは動かせません');
 let parent=mode==='into'?target:groupParent(target),leaf=groupLeaf(src),to=parent?parent+GROUP_SEP+leaf:leaf;
 if(groupParts(parent).length+groupHeight(src)>GROUP_DEPTH)return toast(`グループは${GROUP_DEPTH}階層までです（「${groupLabel(src)}」は下に${groupHeight(src)-1}段あります）`);
 if(to!==src&&treeNode(groupTree(),to))return toast(`「${groupLabel(to)}」はもうあります。名前を変えてから動かしてください`);
 retargetGroup(src,to);
 // 兄弟の中の位置: 木を作り直し、動かした節を target の前・後ろ（中へのときは最後）に置く
 let root=groupTree(),par=parent?treeNode(root,parent):root,node=par&&par.kids.find(n=>n.path===to);
 if(par&&node&&mode!=='into'){par.kids.splice(par.kids.indexOf(node),1);let i=par.kids.findIndex(n=>n.path===target);if(i>=0)par.kids.splice(mode==='after'?i+1:i,0,node);else par.kids.push(node)}
 cfg.jobs=jobsInTreeOrder(root);
 openGroupPath(parent);
 await commitGroups(mode==='into'?`「${leaf}」を「${groupLabel(parent)}」の中へ動かしました`:`グループ「${leaf}」の並びを変えました`);
}
// 同じ段の兄弟の中で、上下へ1つ動かす（メニューの「上へ」「下へ」）
async function moveGroup(path,dir){
 let root=groupTree(),par=groupParent(path)?treeNode(root,groupParent(path)):root,sib=par.kids.map(n=>n.path),i=sib.indexOf(path),to=i+dir;
 if(i<0||to<0||to>=sib.length)return toast(dir<0?'すでに先頭です':'すでに最後です');
 return moveGroupTo(path,sib[to],dir<0?'before':'after');
}
// グループを解く: その段を道筋から外す。対象と子のグループは1つ上の段へ移る（対象は消えない）
async function ungroupGroup(path){
 retargetGroup(path,groupParent(path));
 await commitGroups(`グループ「${groupLabel(path)}」を解きました`);
}
function selectGroup(path){rowsOfGroup(path).forEach(tr=>setRowSelected(tr,true));updateSelCount()}
/* グループの操作（見出しの「…」）。取り消せない「グループを解く」は最後に離して赤で置く（対象は消えない、と添える） */
let groupMenuFor=null;
function closeGroupMenu(){let m=$('#group-menu');if(m)m.hidden=true;groupMenuFor=null;$$('#jobs-body .grp-more[aria-expanded="true"]').forEach(b=>b.setAttribute('aria-expanded','false'))}
function openGroupMenu(btn,path){
 let m=$('#group-menu');if(!m)return;closeGroupMenu();groupMenuFor=path;btn.setAttribute('aria-expanded','true');
 let jobs=groupJobs(path),named=!!path,root=groupTree(),par=groupParent(path)?treeNode(root,groupParent(path)):root,sib=par?par.kids.map(n=>n.path):[],i=sib.indexOf(path),
     canChild=named&&groupParts(path).length<GROUP_DEPTH;
 m.innerHTML=`<div class="jcm-head"><b>${E(groupLabel(path))}</b><span>${jobs.length}件・有効 ${jobs.filter(j=>j.enabled).length}</span></div>`
  // 実行は見出しのボタンにある。メニューには重ねない
  +`<button type="button" data-g="select">このグループの対象をすべて選ぶ</button><hr>`
  +`<button type="button" data-g="on">すべて有効にする</button><button type="button" data-g="off">すべて無効にする</button>`
  +(named?`<hr><button type="button" data-g="rename">名前を変える…</button>`
   +(canChild?`<button type="button" data-g="child">選んだ対象で子のグループを作る…<small>${GROUP_DEPTH}階層まで</small></button>`:'')
   +`<div class="jcm-pair"><button type="button" data-g="up" ${i<=0?'disabled':''}>↑ 上へ</button><button type="button" data-g="down" ${i<0||i>=sib.length-1?'disabled':''}>↓ 下へ</button></div>`
   +`<hr><button type="button" data-g="ungroup" class="danger">グループを解く<small>対象は残ります</small></button>`:'');
 m.hidden=false;
 let r=btn.getBoundingClientRect(),x=Math.min(r.right-m.offsetWidth,innerWidth-m.offsetWidth-8),y=r.bottom+4;
 if(y+m.offsetHeight>innerHeight-8)y=Math.max(8,r.top-m.offsetHeight-4);
 m.style.left=Math.max(8,x)+'px';m.style.top=y+'px';
}
/* グループの道筋を入れる小窓（行をまとめる・名前を変える・右クリックから移す・子を作る で共通）。あるグループは札で1回で選べる */
let groupAsk=null;
function askGroup({title,note,value='',ok,onOk,clear,picks=true}){
 let d=$('#group-dialog');if(!d)return;groupAsk=onOk;$('#gd-clear').hidden=!clear;
 $('#gd-title').textContent=title;$('#gd-note').textContent=note||'';$('#gd-name').value=value;$('#gd-ok').textContent=ok||'決める';
 let names=picks?groupOrder():[];
 $('#gd-chips').innerHTML=names.map(n=>`<button type="button" class="grp-pick" data-name="${E(n)}">${E(groupLeaf(n))}${groupParts(n).length>1?`<small>${E(groupParts(groupParent(n)).join(' › '))}</small>`:''}</button>`).join('');
 $('#gd-chips').hidden=!names.length;
 d.showModal();$('#gd-name').focus();$('#gd-name').select();
}
const GROUP_NOTE=`あるグループを選ぶか、新しい名前を入れてください。「親/子」のように / で区切ると、子のグループになります（${GROUP_DEPTH}階層まで）`;
function groupDialogInit(){
 let d=$('#group-dialog');if(!d)return;
 let done=v=>{d.close();let f=groupAsk;groupAsk=null;if(f)f(v)};
 $('#gd-ok').onclick=()=>{let v=normGroup($('#gd-name').value);if(!v){$('#gd-name').focus();return}done(v)};
 $('#gd-name').onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();$('#gd-ok').click()}};
 $('#gd-cancel').onclick=$('#gd-close').onclick=()=>{d.close();groupAsk=null};
 $('#gd-clear').onclick=()=>done('');
 $('#gd-chips').onclick=e=>{let b=e.target.closest('.grp-pick');if(b)done(b.dataset.name)};
 $('#group-menu').onclick=async e=>{
  let b=e.target.closest('[data-g]');if(!b||groupMenuFor===null)return;
  let path=groupMenuFor,act=b.dataset.g,ids=groupJobs(path).map(j=>j.id);closeGroupMenu();
  if(act==='select')selectGroup(path);
  else if(act==='on'||act==='off')setJobsEnabled(ids,act==='on');
  else if(act==='rename')askGroup({title:'グループの名前を変える',note:'この段の名前だけが変わります（上の段・下の段はそのまま）',value:groupLeaf(path),ok:'変える',picks:false,onOk:v=>renameGroup(path,v)});
  else if(act==='child'){let sel=selectedJobs().map(j=>j.id);if(!sel.length)return toast('先に、子のグループへ入れる対象を選んでください');
   askGroup({title:`「${groupLabel(path)}」の中に子のグループを作る`,note:`選んだ ${sel.length}件を入れます`,ok:'作る',picks:false,onOk:v=>setJobsGroup(sel,path+GROUP_SEP+v.split(GROUP_SEP).join(' '))})}
  else if(act==='up'||act==='down')moveGroup(path,act==='up'?-1:1);
  else if(act==='ungroup'&&confirm(`グループ「${groupLabel(path)}」を解きます。\n${ids.length}件の対象と子のグループは消えず、1つ上の段（${groupLabel(groupParent(path))}）へ移ります。`))ungroupGroup(path);
 };
 document.addEventListener('click',e=>{if(!e.target.closest('#group-menu,.grp-more'))closeGroupMenu()});
 document.addEventListener('keydown',e=>{if(e.key==='Escape')closeGroupMenu()});
 $('#group-selected').onclick=()=>{
  let ids=selectedJobs().map(j=>j.id);if(!ids.length)return;
  askGroup({title:`選んだ ${ids.length}件をグループにまとめる`,note:GROUP_NOTE,ok:'まとめる',onOk:v=>setJobsGroup(ids,v)});
 };
}
// すべて畳む／開く（道具の段。グループがあるときだけ出す）。1つでも開いていれば「畳む」
function paintGroupFold(){
 let b=$('#groups-fold');if(!b)return;let names=[...groupOrder(),''].filter(n=>groupJobs(n).length),anyOpen=names.some(n=>!groupClosed.has(n));
 b.hidden=!hasGroups();b.innerHTML=gsvg(anyOpen?GI.fold:GI.down)+(anyOpen?'すべて畳む':'すべて開く');
 b.onclick=()=>{names.forEach(n=>anyOpen?groupClosed.add(n):groupClosed.delete(n));saveGroupClosed();render()};
}
/* 貼り付いた見出しは、次の見出しが来たら押し上げる（行の無くなった前のグループの見出しを残さない）。
   表の行は1つの tbody にあるので、貼り付きの範囲がグループで切れない。そのぶんを送るたびに計算する */
function pushGroupHeads(){
 let box=document.querySelector('#jobs .tablebox'),heads=$$('#jobs-body tr.grp-head,#jobs-body tr.sec-head');if(!box||!heads.length)return;
 let line=box.getBoundingClientRect().top+box.clientTop+(parseFloat(getComputedStyle(box.querySelector('table')).getPropertyValue('--jobs-th'))||0);
 heads.forEach((h,i)=>{
  let tds=[...h.children],next=heads[i+1];
  // 区切りの終わり = 次の見出し（の前の空き行があればその上端）。最後は表の下端。そこが見出しの下へ来たら、そのぶん押し上げる
  let edge=next&&(next.previousElementSibling?.classList.contains('grp-gap')?next.previousElementSibling:next),
      end=edge?edge.getBoundingClientRect().top:box.querySelector('table').getBoundingClientRect().bottom,hh=h.offsetHeight,
      push=Math.max(0,Math.min(hh,line+hh-end));
  tds.forEach(td=>td.style.transform=push?`translateY(${-push}px)`:'');
 });
}
function bindGroupHeads(body){
 body.querySelectorAll('tr.grp-head').forEach(h=>{
  let path=h.dataset.group;
  h.onclick=e=>{if(e.target.closest('.grp-run,.grp-stop,.grp-more,.grp-ck'))return;if(groupSearching())return toast('検索している間は、当たった行のあるグループを開いて見せます');setGroupClosed(path,!groupIsClosed(path))};
  h.querySelector('.grp-run').onclick=()=>runGroup(path);
  h.querySelector('.grp-stop').onclick=()=>stopRun(groupJobs(path).map(j=>j.id).filter(isBusy),`「${groupLabel(path)}」`);
  let ck=h.querySelector('.grp-ck');
  if(ck){ck.onclick=e=>e.stopPropagation();ck.onchange=()=>{
   // 畳んだグループは開いてから選ぶ（選んだ行が見えないままにしない）
   let on=ck.checked;if(on&&(openGroupPath(path)||[...groupClosed].some(p=>inGroup(p,path)))){[...groupClosed].filter(p=>inGroup(p,path)).forEach(p=>groupClosed.delete(p));saveGroupClosed();render()}
   rowsOfGroup(path).forEach(tr=>setRowSelected(tr,on));updateSelCount();
  }}
  h.querySelector('.grp-more').onclick=e=>{e.stopPropagation();groupMenuFor===path?closeGroupMenu():openGroupMenu(e.currentTarget,path)};
 });
}
/* ==== 選択（2.12.0）: 行を押す・チェックで1件ずつ。SHIFT を押しながらだと、前に押した行からここまでをまとめて選ぶ ==== */
/* 選んだ行の見せ方（2.12.0。案の比べ方は tests/ui-proposals/2026-10-job-groups2）: 行は地色だけ（CSS）。
   上の段には、どのグループから何件選んだかを添える */
function paintSelection(){
 let box=$('#sel-groups');if(!box)return;
 let by=new Map();$$('#jobs-body tr.selected[data-id]').forEach(tr=>{let g=groupOf(cfg.jobs.find(j=>j.id===tr.dataset.id));by.set(g,(by.get(g)||0)+1)});
 box.textContent=hasGroups()?[...by].map(([g,n])=>`${groupLeaf(g)} ${n}件`).join('・'):'';
 box.title=[...by].map(([g,n])=>`${groupLabel(g)} ${n}件`).join('\n');
}
let selAnchor=null;
function setRowSelected(tr,on){tr.classList.toggle('selected',on);let cb=tr.querySelector('.rowcheck');if(cb)cb.checked=on}
function pickRow(tr,e,on){
 let rows=$$('#jobs-body tr[data-id]'),a=selAnchor?rows.findIndex(r=>r.dataset.id===selAnchor):-1,b=rows.indexOf(tr);
 if(e?.shiftKey&&a>=0&&b>=0){let [s,t]=a<b?[a,b]:[b,a];rows.slice(s,t+1).forEach(r=>setRowSelected(r,true))}
 else{setRowSelected(tr,on);selAnchor=tr.dataset.id}
 updateSelCount();
}
/* ==== ドラッグ（2.12.0）: 表の全体で受け取る ====
   行 → 行: その行の前・後ろへ（そのグループへ移る）。行 → 見出し: そのグループへ（畳んだ見出しにも）。
   選んだ行をつかむと、選んだ全部を動かす。見出し → 見出し: 上 1/3 は前・下 1/3 は後ろ（同じ段）、まん中はその中（子）へ。
   落とす位置は線（前・後ろ）と枠（中へ）で示す。行を差し込まないので、落とす場所が動かない */
let dnd=null;
function clearDropMarks(){$$('#jobs-body .drop-before,#jobs-body .drop-after,#jobs-body .drop-into').forEach(x=>x.classList.remove('drop-before','drop-after','drop-into'));$$('#jobs-body .drop-say').forEach(x=>x.remove())}
// 落とす先を言葉でも示す: グループの中へは見出しに「『品質』へ入れる」、グループの並べ替えは線の上に「『管理・保全』をここへ（『生産・品質』の前）」
function sayDrop(s){
 if(!s.tr.classList.contains('grp-head'))return;
 let bar=s.tr.querySelector('.grp-bar'),tgt=groupLeaf(s.group);
 if(s.mode==='into'){let sp=bar.querySelector('.grp-sp,.grp-names');(sp||bar.lastChild).insertAdjacentHTML('beforebegin',`<span class="drop-say drop-say-into">「${E(tgt)}」へ入れる</span>`)}
 else if(dnd?.kind==='group')bar.insertAdjacentHTML('afterbegin',`<span class="drop-say drop-say-move ${s.mode}">「${E(groupLeaf(dnd.group))}」をここへ（「${E(tgt)}」の${s.mode==='before'?'前':'後ろ'}）</span>`);
}
function dropSpot(e){
 let tr=e.target.closest?.('#jobs-body tr');if(!tr||!dnd)return null;
 if(tr.classList.contains('grp-gap'))tr=tr.nextElementSibling;if(!tr||tr.classList.contains('sec-head'))return null;
 let r=tr.getBoundingClientRect(),y=(e.clientY-r.top)/r.height,head=tr.classList.contains('grp-head');
 if(dnd.kind==='rows'){
  if(head)return {tr,mode:'into',group:tr.dataset.group};
  // 状態の区切りをまたいで並べても行は動いて見えないので、同じ区切りの中だけ受ける
  if(dnd.ids.includes(tr.dataset.id)||tr.dataset.sec!==dnd.sec)return null;
  return {tr,mode:y<.5?'before':'after',id:tr.dataset.id};
 }
 // グループをつかんでいるとき
 if(head){let g=tr.dataset.group;if(g&&inGroup(g,dnd.group))return null;
  return {tr,mode:!g?'into':y<.3?'before':y>.7?'after':'into',group:g}}
 let g=groupOf(cfg.jobs.find(j=>j.id===tr.dataset.id));if(inGroup(g,dnd.group))return null;
 return {tr,mode:'into',group:g};
}
function bindListDnD(body){
 if(body.dataset.dnd)return;body.dataset.dnd='1';
 body.addEventListener('dragstart',e=>{
  let tr=e.target.closest?.('tr[draggable="true"]');if(!tr)return;
  if(tr.classList.contains('grp-head'))dnd={kind:'group',group:tr.dataset.group};
  else{let sel=$$('#jobs-body tr.selected[data-id]').map(x=>x.dataset.id);dnd={kind:'rows',sec:tr.dataset.sec,ids:sel.includes(tr.dataset.id)?sel:[tr.dataset.id]}}
  tr.classList.add('dragging');if(dnd.kind==='rows')dnd.ids.forEach(id=>body.querySelector(`tr[data-id="${CSS.escape(id)}"]`)?.classList.add('dragging'));
  try{e.dataTransfer.effectAllowed='move';e.dataTransfer.setData('text/plain',dnd.kind==='rows'?dnd.ids.join(','):dnd.group);
   let n=dnd.kind==='rows'?dnd.ids.length:0,img=document.createElement('div');img.className='drag-label';
   img.textContent=dnd.kind==='rows'?(n>1?`${n}件を動かす`:`「${cfg.jobs.find(j=>j.id===dnd.ids[0])?.name||''}」を動かす`):`グループ「${groupLeaf(dnd.group)}」を動かす`;
   document.body.appendChild(img);e.dataTransfer.setDragImage(img,14,14);setTimeout(()=>img.remove(),0)}catch{}
 });
 body.addEventListener('dragover',e=>{
  let s=dropSpot(e);clearDropMarks();if(!s)return;
  e.preventDefault();try{e.dataTransfer.dropEffect='move'}catch{}
  s.tr.classList.add('drop-'+s.mode);sayDrop(s);
 });
 body.addEventListener('dragleave',e=>{if(!body.contains(e.relatedTarget))clearDropMarks()});
 body.addEventListener('drop',e=>{
  let s=dropSpot(e),d=dnd;clearDropMarks();if(!s||!d)return;e.preventDefault();
  if(d.kind==='rows'){if(s.mode==='into')setJobsGroup(d.ids,s.group);else moveJobsTo(d.ids,s.id,s.mode==='after')}
  else if(s.mode==='into'&&!s.group)moveGroupToTop(d.group);
  else moveGroupTo(d.group,s.group,s.mode);
 });
 body.addEventListener('dragend',()=>{dnd=null;clearDropMarks();$$('#jobs-body tr.dragging').forEach(x=>x.classList.remove('dragging'))});
}
// グループなしの見出しへ落としたグループは、いちばん上の段へ
async function moveGroupToTop(path){
 if(!groupParent(path))return;
 let leaf=groupLeaf(path);if(treeNode(groupTree(),leaf))return toast(`「${leaf}」はもうあります。名前を変えてから動かしてください`);
 retargetGroup(path,leaf);await commitGroups(`「${leaf}」をいちばん上の段へ動かしました`);
}
/* 対象を target の前・後ろへ動かす。動かした対象は target のグループへ移る（見出しの下に並んだ物は、そのグループの物） */
async function moveJobsTo(ids,targetId,after){
 let moving=cfg.jobs.filter(j=>ids.includes(j.id)),target=cfg.jobs.find(j=>j.id===targetId);
 if(!moving.length||!target||moving.includes(target))return;
 let toGroup=groupOf(target),moved=moving.filter(j=>groupOf(j)!==toGroup);
 let rest=cfg.jobs.filter(j=>!moving.includes(j)),i=rest.indexOf(target);
 rest.splice(after?i+1:i,0,...moving);cfg.jobs=rest;
 if(hasGroups())moving.forEach(j=>{j.group=toGroup});
 let name=moving.length>1?`${moving.length}件`:`「${moving[0].name}」`;
 await commitGroups(hasGroups()&&moved.length?`${name}を「${groupLabel(toGroup)}」へ移しました`:'問い合わせ順を更新しました');
}
async function reorderJobs(srcId,targetId,after){return moveJobsTo([srcId],targetId,after)}
async function deleteJob(j){
 if(!confirm(`管理単位「${j.name}」を削除します。よろしいですか？\n登録内容と自動実行ルールが削除されます（この操作は元に戻せません）。`))return;
 let i=cfg.jobs.findIndex(x=>x.id===j.id);if(i<0)return;
 cfg.jobs.splice(i,1);render();
 try{let r=await putConfig();if(r.ok){saveState('管理単位を削除しました','is-ok');await init();toast(`「${j.name}」を削除しました`)}else if(r.later)saveLater(r.later);else{dirty();toast('削除を保存できませんでした。自動で再試行します')}}catch{dirty();toast('削除を保存できませんでした。自動で再試行します')}
}
function fillSuggestions(){let sets={names:cfg.jobs.map(j=>j.name),rne:cfg.jobs.map(j=>j.rne_path),output:[cfg.default_output_folder,...cfg.jobs.map(j=>j.output_folder)],'output-file':cfg.jobs.map(j=>j.output_file),table:cfg.jobs.map(j=>j.table),sheet:cfg.jobs.map(j=>j.sheet),groups:groupOrder()};Object.entries(sets).forEach(([k,v])=>$('#suggest-'+k).innerHTML=[...new Set(v.filter(Boolean))].map(x=>`<option value="${E(x)}">`).join(''))}
function rulesRender(){let box=$('#m-rules');box.innerHTML=editing.schedules.length?editing.schedules.map(r=>`<div class="rule-row" data-id="${E(r.id)}"><input class="rule-toggle" type="checkbox" ${r.enabled?'checked':''}><b>${E(r.name)}</b><span class="rule-type">${E(typeName(r.type))}</span><span class="rule-summary">${E(scheduleSummary(r))}</span><button class="rule-edit secondary" type="button">編集</button><button class="rule-delete danger" type="button">削除</button></div>`).join(''):'<div class="empty">自動実行ルールはありません。手動実行のみです。</div>';box.querySelectorAll('.rule-row').forEach(el=>{let r=editing.schedules.find(x=>x.id===el.dataset.id);el.querySelector('.rule-toggle').onchange=e=>{r.enabled=e.target.checked;dirty()};el.querySelector('.rule-edit').onclick=()=>openRule(r);el.querySelector('.rule-delete').onclick=()=>{editing.schedules=editing.schedules.filter(x=>x.id!==r.id);rulesRender()}});updateRuleCount()}
let contextJob=null,contextRow=null;
function hideJobContextMenu(){let m=$('#job-context-menu');if(m)m.hidden=true;contextJob=null;contextRow=null}
function showJobContextMenu(e,j,tr){let m=$('#job-context-menu');if(!m)return;contextJob=j;contextRow=tr;m.hidden=false;let ids=contextTargets(),many=ids.length>1;if($('#jcm-name'))$('#jcm-name').textContent=many?`選択した ${ids.length}件`:(j.name||'');if($('#jcm-rne'))$('#jcm-rne').textContent=many?'まとめて実行できます':(jobSourceName(j)||'');let rb=m.querySelector('[data-action="run"]');if(rb)rb.textContent=many?`選択した ${ids.length}件を実行`:'実行';let live=ids.filter(isBusy).length,sp=m.querySelector('[data-action="stop"]');if(sp){sp.hidden=!live;sp.textContent=live>1?`${live}件の実行を止める`:'実行を止める'}let tb=m.querySelector('[data-action="toggle"]');if(tb)tb.textContent=(many?`選択した ${ids.length}件を`:'')+(j.enabled?'無効にする':'有効にする');
 let xb=m.querySelector('[data-action="export"]');if(xb)xb.textContent=(many?`選択した ${ids.length}件の`:'')+'登録内容を書き出す（ZIP）';
 // 入力の種類で、意味を持つ操作と呼び名が変わる。RNEを調べる道具は、RNEのときだけ出す
 // （押しても何も起きない項目を残すと、押せるのに効かない、を作ってしまう）。
 let src=j.source||'rne',isRne=src==='rne';
 m.querySelectorAll('[data-action="inspect"],[data-action="inspect-now"]').forEach(b=>b.hidden=!isRne);
 let ob=m.querySelector('[data-action="open-rne"]');
 if(ob){ob.textContent=isRne?'RNEのフォルダー':src==='text'?'テキストのフォルダー':src==='folder'?'一覧にするフォルダー':src==='mquery'?'クエリを開く':'結合マスタを開く';ob.hidden=false}
 let cb=m.querySelector('[data-action="copy-rne"]');
 if(cb)cb.textContent=isRne?'RNEパス':src==='text'?'テキストのパス':src==='folder'?'フォルダーのパス':src==='mquery'?'クエリ名':'結合マスタ名';let x=Math.min(e.clientX,innerWidth-m.offsetWidth-8),y=Math.min(e.clientY,innerHeight-m.offsetHeight-8);m.style.left=Math.max(8,x)+'px';m.style.top=Math.max(8,y)+'px'}
/* 一覧から、選んだ対象の登録内容だけを書き出す。共通設定の「登録内容の持ち出し」は
   全部まとめて出す口で、こちらは「この1件だけ渡したい」ときの口。中身は同じ形なので、
   受け取った側はどちらも同じように取り込める。使う読取マスタ・結合マスタも一緒に入る
   （名前で結び直すので、相手のPCに無ければ持ち込み時に名指しで知らせる）。 */
function exportJobs(ids){
 ids=(ids||[]).filter(Boolean);
 if(!ids.length)return toast('書き出す対象を選んでください');
 location.href='/api/bundle/export?parts=jobs,schedules,layouts,recipes&job_ids='+encodeURIComponent(ids.join(','));
 toast(ids.length===1?'この対象の登録内容を書き出しました':`選択した ${ids.length}件の登録内容を書き出しました`);
}
/* 写す。写せたら true。暗号化していない所（http。サーバー版をほかの PC から開いたとき）では navigator.clipboard が無いので、選んで写す */
async function toClipboard(text){
 if(navigator.clipboard)try{await navigator.clipboard.writeText(text);return true}catch{}
 let t=document.createElement('textarea'),from=document.activeElement;t.value=text;t.style.cssText='position:fixed;top:0;opacity:0';
 // 開いている小窓（dialog）の外は選べないので、その中に置く
 ([...document.querySelectorAll('dialog[open]')].pop()||document.body).append(t);t.select();
 let ok=document.execCommand('copy');t.remove();from?.focus?.();return ok;
}
async function copyTextValue(v,label){toast(await toClipboard(v||'')?label+'をコピーしました':'クリップボードへコピーできませんでした')}
async function openJobOutput(j){try{let r=await fetch('/api/open-path',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({path:j.output_folder||cfg.default_output_folder})}),d=await r.json();toast(r.ok&&d.ok?'出力先を開きました':d.error||'出力先を開けませんでした')}catch{toast('出力先を開けませんでした')}}
function duplicateJob(j){let n=structuredClone(j);n.id=uid();n.name+=' コピー';n.schedules=(n.schedules||[]).map(r=>({...r,id:uid(),enabled:false}));cfg.jobs.splice(cfg.jobs.indexOf(j)+1,0,n);render();dirty()}
/* 右クリックの操作盤。一覧の行から、その対象について「よくやること」へ直行できる。
   どの対象に対する操作なのかが分からないと押せないので、先頭に名前とRNEを出す。
   行を選んだ状態で右クリックしたときは、選択した全件が対象になる。 */
function contextTargets(){
 let ids=$$('#jobs-body tr.selected').map(tr=>tr.dataset.id);
 if(contextJob&&ids.includes(contextJob.id)&&ids.length>1)return ids;
 return contextJob?[contextJob.id]:[];
}
function jobFolder(path){return String(path||'').replace(/[\\/][^\\/]*$/,'')}
async function inspectNow(j){
 try{
  let d=await fetch('/api/inspect-task/all',{method:'POST',headers:{'Content-Type':'application/json'},
   body:JSON.stringify({job_id:j.id,rne_path:j.rne_path||j.rne,job_name:j.name,parts:2})}).then(r=>r.json());
  if(d.ok){toast(`「${j.name}」の調査を裏で始めました`);loadBgTasks()}else toast(d.error||'調査を始められませんでした');
 }catch{toast('調査を始められませんでした')}
}
function showJobLog(j){
 document.querySelector('[data-p="logs"]')?.click();
 showJobLogRun(j.name).then(()=>toast(`「${j.name}」が入った最新の実行を開き、名前で絞り込みました`));
}
async function moveJob(j,dir){
 let i=cfg.jobs.findIndex(x=>x.id===j.id),to=i+dir;
 if(i<0||to<0||to>=cfg.jobs.length)return toast(dir<0?'すでに先頭です':'すでに最後です');
 await reorderJobs(j.id,cfg.jobs[to].id,dir>0);
}
if($('#job-context-menu')){$('#job-context-menu').onclick=e=>{
 let a=e.target.closest('[data-action]');if(!a||!contextJob)return;
 let j=contextJob,act=a.dataset.action,ids=contextTargets();
 hideJobContextMenu();
 if(act==='edit')openEditor(j);
 else if(act==='inspect'){openEditor(j);setEditorTab('inspect');inspGo('read')}
 else if(act==='inspect-now')inspectNow(j);
 else if(act==='run')runJobs(ids);
 else if(act==='stop')stopRun(ids.filter(isBusy));
 else if(act==='group')askGroup({title:ids.length>1?`選んだ ${ids.length}件をグループへ移す`:`「${j.name}」をグループへ移す`,note:GROUP_NOTE,value:ids.length>1?'':groupOf(j),ok:'移す',clear:ids.some(id=>groupOf(cfg.jobs.find(x=>x.id===id))),onOk:v=>setJobsGroup(ids,v)});
 else if(act==='open-output')openJobOutput(j);
 else if(act==='open-rne'){
  // 開く先は入力の種類しだい。結合は複数のファイルを読むので、つなぎ方の画面へ送る。
  let src=j.source||'rne';
  if(src==='join')document.querySelector('[data-p="joins"]')?.click();
  else if(src==='mquery'){let it=mqCache.find(x=>x.id===j.query_id);if(it)mqOpen(it);else document.querySelector('[data-p="mqueries"]')?.click()}
  else if(src==='text')openFolderPath(jobFolder(j.text_path)||cfg.text_folder,'テキストのフォルダー');
  else if(src==='folder')openFolderPath(j.folder?.path,'一覧にするフォルダー');
  else openFolderPath(jobFolder(j.rne_path||j.rne)||cfg.rne_folder,'RNEのフォルダー');
 }
 else if(act==='log')showJobLog(j);
 else if(act==='viewer'){document.querySelector('[data-p="viewer"]')?.click();setTimeout(()=>{let sel=$('#viewer-job');if(sel){selectViewerJob(j.id);sel.dispatchEvent(new Event('change'))}},100)}
 else if(act==='copy-rne'){
  let src=j.source||'rne';
  copyTextValue(src==='text'?(j.text_path||''):src==='folder'?(j.folder?.path||''):(src==='join'||src==='mquery')?jobSourceName(j):(j.rne_path||j.rne),
                src==='text'?'テキストのパス':src==='folder'?'フォルダーのパス':src==='join'?'結合マスタ名':src==='mquery'?'クエリ名':'RNEパス');
 }
 else if(act==='copy-output')copyTextValue(j.output_folder||cfg.default_output_folder,'出力先');
 else if(act==='copy-file')copyTextValue(j.output_file||'','出力ファイル名');
 else if(act==='move-up')moveJob(j,-1);
 else if(act==='move-down')moveJob(j,1);
 else if(act==='duplicate')duplicateJob(j);
 else if(act==='export')exportJobs(ids);
 else if(act==='toggle')setJobsEnabled(ids,!j.enabled);
 else if(act==='delete')deleteJob(j)};
 document.addEventListener('click',e=>{if(!e.target.closest('#job-context-menu'))hideJobContextMenu()});
 document.addEventListener('keydown',e=>{if(e.key==='Escape')hideJobContextMenu()});
 window.addEventListener('blur',hideJobContextMenu)}
async function openFolderPath(path,label){
 if(!path)return toast(`${label}が設定されていません`);
 try{let d=await fetch('/api/open-path',{method:'POST',headers:{'Content-Type':'application/json'},
      body:JSON.stringify({path})}).then(r=>r.json());
  toast(d.ok?`${label}を開きました`:(d.error||`${label}を開けませんでした`))}
 catch{toast(`${label}を開けませんでした`)}
}
// 読込形式の見通し。RNEが集計表（表頭あり）なら、読込形式の指定に関わらず見出しの段を畳んで
// 1行1件のリストにする。それを保存前に、出来上がる列名の例つきで見せる（実行してから驚かせない）。
let typeHintTimer=null,typeHintSeq=0;
// 集計表のRNEで「集計表」に固定した選択を、明細のRNEへ差し替えたときに元へ戻す。
// 固定したままだと、明細のRNEで先頭1行を読み飛ばす従来の「集計表」指定になり、列がずれる。
function releaseTypeHint(restore){
 let box=$('#m-type-hint'),sel=$('#m-type');if(!box||!sel)return;
 box.hidden=true;sel.disabled=false;
 if(restore&&sel.dataset.prev!==undefined){sel.value=sel.dataset.prev;if(editing)editing.type=sel.value}
 delete sel.dataset.prev;
}
function refreshTypeHint(){
 let box=$('#m-type-hint'),sel=$('#m-type');if(!box||!sel)return;
 clearTimeout(typeHintTimer);
 let path=($('#m-rne-path')?.value||'').trim(),src=$('.src-btn.on')?.dataset.src||'rne';
 if(!path||src!=='rne'){releaseTypeHint(true);return}
 let seq=++typeHintSeq;
 typeHintTimer=setTimeout(async()=>{
  let d={};
  try{let r=await fetch('/api/rne-shape',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({rne_path:path})});d=await r.json()}catch{d={}}
  if(seq!==typeHintSeq)return;
  if(!d.ok||!d.crosstab){releaseTypeHint(true);return}
  // 集計表は読み方がRNEで決まる。選択肢を選べる形のまま残すと、選んだ値が効くと誤解させる。
  if(sel.dataset.prev===undefined)sel.dataset.prev=sel.value;
  sel.value='集計表';sel.disabled=true;if(editing)editing.type='集計表';
  let ex=(d.example||[]).map(x=>`<code>${E(x)}</code>`).join(' ');
  box.className='type-hint'+(d.detail_only?'':' warn');
  box.innerHTML=`<b>集計表として読みます</b>（表頭: ${E((d.head||[]).join('／'))}・表側${(d.side||[]).length}・データ${(d.data||[]).length}）。`
   +`データ項目は表頭の値ごとの列（例: ${ex} …）になり、1行1件で出力します。`
   +`〈 〉には ${E((d.head||[]).join('／'))} の値がそのまま入ります。同じ値が重なったときは 2つ目から _2, _3 … を付けます。`
   +(d.detail_only?'':'<br>集計するデータ項目が含まれています。付帯情報（集計しない）のときと列の並びが違う場合があります。');
  box.hidden=false;
 },250);
}
function openEditor(job){editingFrom=job&&cfg.jobs.includes(job)?structuredClone(job):null;editing=structuredClone(job||{id:uid(),name:'新しい対象',enabled:true,rne:'NEW.RNE',rne_path:cfg.rne_folder+'\\NEW.RNE',output_folder:cfg.default_output_folder,output_format:DEFAULT_FORMAT,output_file:'NEW'+expectedExt(DEFAULT_FORMAT),extra_formats:[],table:'仕掛',sheet:'Page1',type:'詳細データ',naming_mode:'fixed',output_pattern:'',comment:'',group:'',split_mode:'auto',split_shape:'auto',source:'rne',text_path:'',layout_id:'',recipe_id:'',query_id:'',query_out:'',period:{enabled:false,control_point:'',unit:'month',from_offset:-1,to_offset:0},schedules:[]});$('#modal-title').textContent=job?'対象を編集':'対象を追加';$('#m-id').value=editing.id;$('#m-name').value=editing.name;$('#m-enabled').checked=editing.enabled;$('#m-rne-path').value=editing.rne_path||'';$('#m-output').value=editing.output_folder||cfg.default_output_folder;refreshPathControls($('#editor'));editing.output_format=normalizeFormat(editing.output_format);editing.extra_formats=(editing.extra_formats||[]).map(normalizeFormat);editing.index_columns=(editing.index_columns||[]).map(String);if($('#m-skip-unchanged'))$('#m-skip-unchanged').checked=!!editing.skip_if_unchanged;if($('#m-index-columns'))$('#m-index-columns').value=(editing.index_columns||[]).join(', ');$('#m-format').value=editing.output_format;$('#m-output-file').value=editing.output_file;$('#m-table').value=editing.table;$('#m-sheet').value=editing.sheet;releaseTypeHint(false);$('#m-type').value=editing.type;if($('#m-comment'))$('#m-comment').value=editing.comment||'';if($('#m-group'))$('#m-group').value=editing.group||'';if($('#m-split-mode'))$('#m-split-mode').value=editing.split_mode||'auto';if($('#m-split-shape'))$('#m-split-shape').value=editing.split_shape||'auto';if($('#m-axis-mode'))$('#m-axis-mode').value=editing.row_axis_mode||'first';if($('#m-axis-index'))$('#m-axis-index').value=editing.row_axis_index||1;AXIS_PICK.forEach(g=>{if($(g.n))$(g.n).innerHTML=`<option value="${E(editing.row_axis_name||'')}">${E(editing.row_axis_name||'（先に「RNEを調査」）')}</option>`;if($(g.m))$(g.m).value=editing.row_axis_mode||'first';if($(g.i))$(g.i).value=editing.row_axis_index||1});syncAxisPick();setSource(editing.source||'rne');fillFolder(editing.folder);if($('#m-text-path'))$('#m-text-path').value=editing.text_path||'';fillLayoutPicker(editing.layout_id||'');fillRecipePicker(editing.recipe_id||'');fillQueryPicker(editing.query_id||'',editing.query_out||'');syncOutputExtension();initNaming(editing);setPeriodUI(editing.period);renderRuntimeSplit(null);inspReset();refreshTypeHint();loadMaster(false);splitTrialPoll();rulesRender();updatePeriodBadge();loadJobTrend(editing.id);fillVariants(editing);fillPost(editing);setEditorTab('basic');refreshPathControls($('.src-pane[data-src="folder"]'));askFolder(true);$('#editor').showModal()}
$('#m-format').onchange=()=>{syncOutputExtension();if(currentNamingMode()==='template')refreshNamePreview();if($('#m-layout'))fillLayoutPicker($('#m-layout').value)};$('#m-rne-check').onclick=async()=>{showWaiting('RNEファイル確認中','設定場所と周辺フォルダーを検索しています...');try{let temp={item:'rne',job_id:editing.id,label:editing.rne,configured:$('#m-rne-path').value,resolved:$('#m-rne-path').value,candidates:[],ok:false};let r=await fetch('/api/path-check',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({item:'rne',job_id:editing.id,value:$('#m-rne-path').value,expected_name:$('#m-rne-path').value.split(/[\\/]/).pop()})}),d=await r.json();if(r.ok)showPathResult(d);else toast(d.error)}finally{hideWaiting()}};$('#m-rne-pick').onclick=async()=>{let p=await browse('file',$('#m-rne-path').value,[['RNEファイル','*.RNE'],['すべて','*.*']],'RNE ファイル');if(p){let i=$('#m-rne-path'),wasRel=wasRelativePath(i);i.value=p;if(wasRel)await convertPath(i,'relative');i._refreshPathControl?.();refreshTypeHint()}};$('#m-output-pick').onclick=async()=>{let p=await browse('folder',$('#m-output').value,undefined,'出力先のフォルダー');if(p){let i=$('#m-output'),wasRel=wasRelativePath(i);i.value=p;if(wasRel)await convertPath(i,'relative');i._refreshPathControl?.()}};enhancePathInput($('#m-rne-path'),'file',()=>cfg.rne_folder||'.\\rne');enhancePathInput($('#m-output'),'folder');$('#m-rne-path').addEventListener('input',()=>{renderInspTarget();refreshTypeHint()});$('#m-name').addEventListener('input',()=>renderInspTarget());
/* 有効・無効は押した瞬間に効かせる。「設定を反映」を押し忘れて閉じると
   黙って元へ戻る、という切れ目を作らない。まだ保存していない新規の対象だけは
   一覧に行がないので、下書きに持たせて「設定を反映」で確定する。 */
if($('#m-enabled'))$('#m-enabled').addEventListener('change',e=>{
 let on=e.target.checked;
 if(editing)editing.enabled=on;
 if(editing&&cfg?.jobs?.some(j=>j.id===editing.id))setJobEnabled(editing.id,on);
});$('#add-rule').onclick=()=>openRule({id:uid(),enabled:true,name:'実行ルール',type:'daily',time:'06:00'},true);/* 編集中の内容を、対象の設定として確定する。
   「本番で使う」からもここを通す。測って選んだのに保存を押し忘れて効かない、
   という切れ目を作らないため（close=false なら画面は開いたまま）。 */
function collectJob(){
 syncOutputExtension();
 const f=normalizeFormat($('#m-format').value),file=canonicalOutputFile($('#m-output-file').value,f);
 return {...editing,name:$('#m-name').value.trim(),enabled:$('#m-enabled').checked,
  rne_path:$('#m-rne-path').value.trim(),rne:$('#m-rne-path').value.trim().split(/[\\/]/).pop(),
  output_folder:$('#m-output').value.trim(),output_format:f,output_file:file,extra_formats:alsoFormats(),
  skip_if_unchanged:!!$('#m-skip-unchanged')?.checked,index_columns:indexColumns(),
  table:$('#m-table').value.trim(),sheet:$('#m-sheet').value.trim(),type:$('#m-type').value,
  naming_mode:currentNamingMode(),output_pattern:$('#m-output-pattern').value.trim(),
  comment:($('#m-comment')?.value||'').trim(),
  group:normGroup($('#m-group')?.value||''),
  split_mode:($('#m-split-mode')?.value||'auto'),split_shape:($('#m-split-shape')?.value||'auto'),
  row_axis_mode:($('#m-axis-mode')?.value||'first'),row_axis_index:Number($('#m-axis-index')?.value||1)||1,
  row_axis_name:($('#m-axis-name')?.value||''),period:currentPeriod(),
  source:currentSource(),text_path:($('#m-text-path')?.value||'').trim(),
  layout_id:($('#m-layout')?.value||''),recipe_id:($('#m-recipe')?.value||''),query_id:($('#m-query')?.value||''),query_out:($('#m-query-out')?.value||''),folder:currentFolder(),variants:currentVariants(),post:currentPost()};
}
/* 条件の値ごとに分けて出す（2.1.0。2.1.1 でタブを「3」へ・取り方を入切の下に。案 K: タブ「値ごとに分ける」＝番号順に決めて右にできあがるファイル、上に1文、1ページ目に札）。
   RNE の条件欄の項目といまのキーを先に読み、項目と値を先回りして出す（RNE の中身を思い出させない）。
   出し先の決まり（名前・置き場・同じ名前の断り）はバックエンドの navi_variants が持ち、画面は見込みを受け取って並べるだけ。 */
let varValues=[],varPreviewTimer=0,varPreviewSeq=0,varLast=null,varCounting=null,varCountTimer=0;
/* 値の決め方（2.5.0）: listed＝指定した値だけ / all＝出てきた値すべて（値は問い合わせるまで分からないので、取り方はまとめて1回） */
const varAll=v=>(v&&v.scope)==='all';
const varOn=j=>!!(j&&j.variants&&j.variants.enabled&&j.variants.item&&(varAll(j.variants)||(j.variants.values||[]).length));
function variantBadge(j){
 if(!varOn(j))return '';
 let v=j.variants,all=varAll(v);
 return ` <span class="var-badge" title="${E(v.item)} = ${E(all?'出てきた値すべて':v.values.join('・'))}">値ごと ×${all?'すべて':v.values.length}</span>`;
}
/* 取り方（2.1.1）: 対象で選ぶか、共通設定の既定に従う。名前は画面のどこでも同じ言葉を使う */
const VAR_METHOD_NAME={combined:'まとめて1回',parallel:'値ごとに並列'};
const varDefaultMethod=()=>VAR_METHOD_NAME[cfg?.settings?.variant_method]?cfg.settings.variant_method:'combined';
const varMethodPicked=()=>document.querySelector('input[name="m-var-method"]:checked')?.value||'default';
const varMethodOf=(m,all)=>all?'combined':VAR_METHOD_NAME[m]?m:varDefaultMethod();
const varScopePicked=()=>document.querySelector('input[name="m-var-scope"]:checked')?.value==='all'?'all':'listed';
function currentVariants(){
 return {enabled:!!$('#m-var-enabled')?.checked,item:($('#m-var-item')?.value||'').trim(),scope:varScopePicked(),values:varValues.slice(),
  pattern:($('#m-var-pattern')?.value||'').trim(),folder:($('#m-var-folder')?.value||'').trim(),method:varMethodPicked()};
}
function fillVariants(job){
 let v=job.variants||{};
 $('#m-var-enabled').checked=!!v.enabled;$('#m-var-item').value=v.item||'';
 $('#m-var-pattern').value=v.pattern||'';$('#m-var-folder').value=v.folder||'';
 let m=VAR_METHOD_NAME[v.method]?v.method:'default';
 $$('input[name="m-var-method"]').forEach(r=>r.checked=r.value===m);
 $$('input[name="m-var-scope"]').forEach(r=>r.checked=r.value===(varAll(v)?'all':'listed'));
 varValues=(v.values||[]).map(String);varLast=null;varCountStop();renderVarChips();varPreview(true);varCountResume();
}
function renderVarChips(){
 let box=$('#m-var-values'),add=$('#m-var-add');if(!box)return;
 box.querySelectorAll('em').forEach(x=>x.remove());
 varValues.forEach((v,i)=>{let em=document.createElement('em');em.innerHTML=`${E(v)}<button type="button" aria-label="${E(v)} を外す">×</button>`;
  em.querySelector('button').onclick=()=>{varValues.splice(i,1);renderVarChips();varPreview()};box.insertBefore(em,add)});
}
function addVarValues(text){
 let got=String(text||'').split(/[,、，\s\t\r\n]+/).map(s=>s.trim()).filter(Boolean),added=0;
 got.forEach(s=>{if(!varValues.includes(s)&&varValues.length<50){varValues.push(s);added++}});
 if(added){renderVarChips();varPreview()}
 return added;
}
/* 見込みを取り直す。編集中の値をそのまま渡す（保存前に見せる）。入力の連打は 250ms まとめる */
function varBody(){
 let j=collectJob();
 return {id:j.id,job_id:j.id,job_name:j.name,rne:j.rne,rne_path:j.rne_path,name:j.name,table:j.table,output_format:j.output_format,output_file:j.output_file,
  naming_mode:j.naming_mode,output_pattern:j.output_pattern,output_folder:j.output_folder,period:j.period,variants:j.variants};
}
function varPreview(now){
 clearTimeout(varPreviewTimer);
 varPreviewTimer=setTimeout(async()=>{
  let seq=++varPreviewSeq;
  let d;try{d=await postJson('/api/variants/preview',varBody()).then(r=>r.json())}catch{d=null}
  if(seq!==varPreviewSeq)return;   // あとから頼んだ見込みが先に返っていれば、古いほうは捨てる
  varLast=d;paintVariants();
 },now?0:250);
}
/* 出てきた値を数える（2.5.0）: いまの条件で1回問い合わせ、値ごとの行数を数える（ファイルは作らない）。
   調べものの仕組みで裏で走るので、編集を閉じても続き、開き直すと追いかける。数えた結果はサーバーが対象ごとに控え、見込みが読む */
async function varCount(){
 if(varCounting&&!varCounting.error)return;
 let d;try{d=await postJson('/api/inspect-task/variants',varBody()).then(r=>r.json())}catch(x){d={ok:false,error:String(x)}}
 if(!d.ok){varCounting={error:d.error||'数え始められませんでした'};paintVariants();return}
 varCounting={elapsed:0};paintVariants();varCountWatch();
}
function varCountStop(){clearInterval(varCountTimer);varCountTimer=0;varCounting=null}
function varCountWatch(){clearInterval(varCountTimer);varCountTimer=setInterval(varCountPoll,1000)}
async function varCountPoll(){
 let st;try{st=await fetch('/api/inspect-task/variants',{cache:'no-store'}).then(r=>r.json())}catch{return}
 if(st.job_id&&String(st.job_id)!==String(editing?.id||'')){varCountStop();paintVariants();return}   // 別の対象を数えている
 if(st.running){varCounting={elapsed:st.elapsed||0};paintVariants();return}
 clearInterval(varCountTimer);varCountTimer=0;
 varCounting=st.result&&!st.result.ok?{error:st.result.error||st.error||'数えられませんでした'}:null;
 varPreview(true);
}
async function varCountResume(){
 try{let st=await fetch('/api/inspect-task/variants',{cache:'no-store'}).then(r=>r.json());
  if(st.running&&String(st.job_id||'')===String(editing?.id||'')){varCounting={elapsed:st.elapsed||0};varCountWatch();paintVariants()}}catch{}
}
const varWhen=t=>{let d=new Date(t);return isNaN(d)?'':`${d.getMonth()+1}/${d.getDate()} ${String(d.getHours()).padStart(2,'0')}:${String(d.getMinutes()).padStart(2,'0')}`};
/* 見込みの札（案 N）: 大きな数（数える前は ?）・何の数か・いつ数えたか・数えるボタン。下の表とひとまとまり */
function varEstHtml(v,d){
 let all=varAll(v),k=d.counted,fresh=k&&k.state==='fresh',n=k?k.values.length:0,btn=(label,main)=>`<button type="button" class="${main?'':'secondary'} var-count-go"${varCounting&&!varCounting.error?' disabled':''}>${label}</button>`;
 let num,t,sub,cls='';
 if(varCounting&&!varCounting.error){num='…';t=`数えています（経過 ${fmtSeconds(varCounting.elapsed)||'0.0秒'}）`;sub='ファイルは作りません。閉じても続きます';cls='is-none'}
 else if(all&&!k){num='?';t='まだ数えていません（数えなくても実行できます）';sub='いまの条件で1回問い合わせて数えます（ファイルは作りません）';cls='is-none'}
 else if(all){num=n;t=fresh?`いまの条件で ${Number(k.rows).toLocaleString()}件 · ${varWhen(k.taken_at)} に数えた`:`${varWhen(k.taken_at)} に数えたときの数です`;
  sub=fresh?'下の表が、値ごとにできあがるファイルです':'RNE か抽出期間が変わりました。数え直すと、いまの条件の数になります';cls=fresh?'':'is-stale'}
 else{num=v.values.length;t=fresh?`いまの条件で ${Number(v.values.reduce((a,x)=>a+Number((k.values.find(y=>y.value===x)||{}).rows||0),0)).toLocaleString()}件 · ${varWhen(k.taken_at)} に数えた`:'指定した値の数だけファイルを作ります';
  sub=fresh?'下の表に、値ごとの行数が並びます':'数えると、値ごとの行数と、ほかに出てきた値が分かります'}
 let x=[];
 if(varCounting?.error)x.push(`<p class="var-est-x is-ng">数えられませんでした: ${E(varCounting.error)}</p>`);
 if(k&&all&&n>Number(d.max_found||300))x.push(`<p class="var-est-x is-ng">出てきた値が ${n} あり、上限（${d.max_found}）を超えるため、実行は止まります。分ける項目を確かめてください。</p>`);
 if(k&&all&&!n)x.push(`<p class="var-est-x is-ng">値が1つも出てきませんでした。実行してもファイルはできません。</p>`);
 if(k&&k.relax_unsure)x.push(`<p class="var-est-x">RNE の条件のキーの値しか出てきませんでした。条件を外せていないかもしれません。</p>`);
 if(k&&k.blank)x.push(`<p class="var-est-x">値が空の行 ${Number(k.blank).toLocaleString()}件は、どのファイルにも入りません。</p>`);
 let more=k&&!all?k.values.filter(y=>!v.values.includes(y.value)):[];
 if(more.length)x.push(`<div class="var-est-more">ほかに出てきた値（押すと足す）: ${more.slice(0,30).map(y=>`<button type="button" class="var-pick var-add-found" data-v="${E(y.value)}">${E(y.value)}<small>${Number(y.rows).toLocaleString()}件</small></button>`).join('')}</div>`);
 return {cls,html:`<span class="var-est-n">${num}<small>ファイル</small></span><span class="var-est-t">${E(t)}</span>${btn(varCounting&&!varCounting.error?'数えています':k||varCounting?.error?'数え直す':'出てきた値を数える',all&&(!k||!fresh))}<span class="var-est-s">${E(sub)}</span>${x.join('')}`};
}
/* できあがるファイルの表: 置き場が全部同じなら名前だけを並べて置き場を1回だけ書く（違いは名前の末尾だけなので、見比べやすく） */
function varFilesHtml(files,v,d,cur){
 let k=d.counted,fresh=k&&k.state==='fresh',rows=!!k,one=files.every(f=>f.folder===files[0].folder);
 return `<table class="rel-table var-table"><thead><tr><th>値</th><th>できあがるファイル</th>${rows?'<th class="var-r">行数</th>':''}</tr></thead><tbody>${files.map(f=>{
   let r=f.rows==null?(fresh&&!varAll(v)?'<i class="rel-tag is-warn">出てきません</i>':'—'):Number(f.rows).toLocaleString();
   return `<tr><td><b>${E(f.value)}</b>${cur.includes(f.value)?'<i class="rel-tag is-here">RNE の今の値</i>':''}</td><td><code title="${E(f.path)}">${E(one?f.file:f.path)}</code></td>${rows?`<td class="var-r">${r}</td>`:''}</tr>`}).join('')}</tbody></table>`
  +(one?`<small class="var-where">置き場: <code>${E(files[0].folder)}</code></small>`:'');
}
/* 数える前の見本（出てきた値すべて）: RNE のいまの値を例に、どんな名前でできるかを先に見せる */
function varSampleHtml(sample){
 return `<table class="rel-table var-table var-sample"><caption>名前の見本（数えると、実際にできるファイルが並びます）</caption><thead><tr><th>値（例）</th><th>できあがるファイルの名前の形</th></tr></thead><tbody>${sample.map(f=>`<tr><td><b>${E(f.value)}</b><i class="rel-tag is-here">RNE の今の値</i></td><td><code title="${E(f.path)}">${E(f.file)}</code></td></tr>`).join('')}`
  +`<tr class="var-more"><td>…</td><td>ほかに出てきた値ごとに、同じ形の名前で作ります</td></tr></tbody></table><small class="var-where">置き場: <code>${E(sample[0].folder)}</code></small>`;
}
function paintVariants(){
 let d=varLast||{},v=currentVariants(),conds=(d.conditions||[]),all=varAll(v),on=v.enabled&&v.item&&(all||v.values.length);
 let src=currentSource();
 // 1 分ける項目: RNE の条件欄の項目を候補にし、いまのキーを添えて押せば入るようにする
 $('#suggest-var-item').innerHTML=conds.map(c=>`<option value="${E(c.name)}">${E(c.keys.length?'いま '+c.keys.join('・'):'条件なし')}</option>`).join('');
 let keyed=conds.filter(c=>c.keys.length);
 $('#m-var-detect').innerHTML=src!=='rne'?'':d.conditions==null?'RNE を読めないため、条件欄の項目を出せません。項目名を入れてください。'
  :!conds.length?'この RNE の条件欄にはデータ項目がありません。値ごとに分けるには、RNE の条件に項目を置いてください。'
  :'RNE の条件欄: '+conds.map(c=>`<button type="button" class="var-pick" data-name="${E(c.name)}">${E(c.name)}${c.keys.length?`<small>いま ${E(c.keys.join('・'))}</small>`:''}</button>`).join('');
 $$('#m-var-detect .var-pick').forEach(b=>b.onclick=()=>{$('#m-var-item').value=b.dataset.name;let c=conds.find(x=>x.name===b.dataset.name);if(c&&!all&&!varValues.length)addVarValues(c.keys.join(','));varPreview()});
 // 2 値: 指定した値だけのときだけ、値を足す欄を出す
 $('#m-var-values').hidden=all;
 $('#m-var-values-tip').textContent=all?'値は指定しません。実行のたびに、出てきた値ごとにファイルを作ります':'指定した値の数だけファイル。Enter・読点で足し、× で外します';
 // 3 ファイル名の拡張子と、空のときの型
 let fmt=normalizeFormat($('#m-format').value);$('#m-var-ext').textContent=expectedExt(fmt);
 let base=($('#m-output-file').value||'').replace(/\.[^.]+$/,'')||'出力';
 $('#m-var-pattern').placeholder=`${base}_{値}（空のときの名前）`;
 $('#m-var-folder').placeholder=`${$('#m-output').value||cfg.default_output_folder||''}（出力フォルダー）`;
 // 右: 見込みの札と、できあがるファイル
 let files=d.files||[],cur=(conds.find(c=>c.name===v.item)||{}).keys||[];
 let est=on||(v.enabled&&v.item)?varEstHtml(v,d):{cls:'',html:''};
 let box=$('#m-var-est');box.className='var-est '+est.cls;box.innerHTML=est.html;
 box.querySelector('.var-count-go')?.addEventListener('click',varCount);
 box.querySelectorAll('.var-add-found').forEach(b=>b.onclick=()=>addVarValues(b.dataset.v));
 $('#m-var-count').textContent=files.length&&!est.html?`（${files.length}）`:'';
 $('#m-var-files').innerHTML=d.error?`<p class="var-error">${E(d.error)}</p>`
  :!v.item?'<p class="var-empty">分ける項目を決めると、ここに値ごとのファイルの名前と置き場が並びます。</p>'
  :!all&&!v.values.length?'<p class="var-empty">値を足すと、ここに値ごとのファイルの名前と置き場が並びます。</p>'
  :files.length?varFilesHtml(files,v,d,cur)
  :all&&(d.sample||[]).length?varSampleHtml(d.sample):'';
 // 上の1文: いまの設定を読める形で（入っていないときは、入れると何が起きるか）
 let how=varMethodOf(v.method,all),lines=Math.max(1,Math.min(v.values.length||1,Number(d.parallel_lines||cfg.settings?.api_parallel_lines||12)));
 let k=d.counted,kn=k&&k.state==='fresh'?k.values.length:null;
 $('#m-var-method-default').textContent=`いまは ${VAR_METHOD_NAME[all?'combined':varDefaultMethod()]}`;
 $('#m-var-method-parallel').textContent=all?'値を指定したときだけ':`値ごとに同時に問い合わせ · 最大${lines}本`;
 // 出てきた値すべてでは値が先に分からないので、並列にできない（選んでいても、まとめて1回で動く。戻せば元の選択が効く）
 $$('input[name="m-var-method"]').forEach(r=>r.disabled=all&&r.value==='parallel');
 $$('.var-method-seg label').forEach(l=>{let r=l.querySelector('input');if(!r)return;
  let m=r.name==='m-var-method',off=all&&m&&r.value==='parallel',picked=varMethodPicked();
  l.classList.toggle('on',all&&m&&picked==='parallel'?r.value==='combined':!!r.checked);l.classList.toggle('is-off',off)});
 $('#m-var-say').innerHTML=on?(all
   ?`<b>${E(v.item)}</b> の絞り込みを外して<b>まとめて1回</b>で問い合わせ、<b>出てきた値すべて</b>で値ごとのファイルを作ります${kn!=null?`（いまの条件では <b>${kn}ファイル</b>）`:''}。`
   :how==='parallel'
   ?`<b>${E(v.item)}</b> の <b>${v.values.map(E).join('・')}</b> を<b>値ごとに並列</b>で問い合わせ（${v.values.length}回・同時に最大${lines}本）、<b>${v.values.length}ファイル</b>を作ります。`
   :`<b>${E(v.item)}</b> の <b>${v.values.map(E).join('・')}</b> を<b>まとめて1回</b>で問い合わせ、受け取ってから値ごとに分けて <b>${v.values.length}ファイル</b>を作ります。`)
  :v.enabled?'項目と値を決めると、値ごとのファイルができます。':`切っています。入れると、${E(v.item||'条件の項目')}の値ごとに別のファイルを作ります（いまは1ファイル）。`;
 $('#m-var-say').classList.toggle('is-off',!on);
 let warn=src!=='rne'?'値ごとに分けて出せるのは RNE の対象だけです。'
  :(on&&!all&&d.conditions&&d.side_has_item===false?`RNE の表側に「${v.item}」が無いため、サーバー側では指定の値に絞れません。全部の値を受け取ってから分けるので、ファイルは正しくできますが遅くなります（表側に「${v.item}」を置くと速くなります）。`:'');
 $('#m-var-warn').hidden=!warn;$('#m-var-warn').textContent=warn;
 let cnt=$('#etab-variant-count');cnt.hidden=!on;cnt.textContent=(all?(kn!=null?kn:'全'):v.values.length)+'値';
 // 1ページ目の札: 入なら何ファイルできるか、切ってあっても RNE が条件で絞っていれば先回りして知らせる
 let card=$('#m-var-card'),hint=keyed[0];
 card.hidden=src!=='rne'||!(on||hint);
 card.innerHTML=on?`<span class="var-card-t"><span class="var-card-k">値ごとに分けて出す</span><b>入 · ${all?(kn!=null?`出てきた値すべて（いまの条件で ${kn}ファイル）`:'出てきた値すべて'):`${v.values.length}ファイル`} · ${VAR_METHOD_NAME[how]}</b></span><span class="var-card-v">${E(v.item)} = ${all?'出てきた値すべて':v.values.map(E).join('・')}</span><button type="button" class="textbtn var-open">設定を開く ›</button>`
  :hint?`<span class="var-card-t"><span class="var-card-k">値ごとに分けて出せます</span><b>この RNE は「${E(hint.name)} = ${E(hint.keys.join('・'))}」で絞っています</b></span><span class="var-card-v">ほかの値の分も、値ごとに別のファイルで作れます</span><button type="button" class="textbtn var-open">設定を開く ›</button>`:'';
 card.classList.toggle('is-on',!!on);
 card.querySelector('.var-open')?.addEventListener('click',()=>setEditorTab('variant'));
}
$$('input[name="m-var-scope"]').forEach(r=>r.addEventListener('change',()=>varPreview(true)));
$$('input[name="m-var-method"]').forEach(r=>r.addEventListener('change',()=>varPreview(true)));

if($('#m-var-add')){
 let add=$('#m-var-add');
 add.addEventListener('keydown',e=>{
  if((e.key==='Enter'||e.key===','||e.key==='、')&&add.value.trim()){e.preventDefault();addVarValues(add.value);add.value=''}
  else if(e.key==='Backspace'&&!add.value&&varValues.length){varValues.pop();renderVarChips();varPreview()}
 });
 add.addEventListener('paste',e=>{let t=e.clipboardData?.getData('text')||'';if(/[,、\s]/.test(t.trim())){e.preventDefault();addVarValues(t)}});
 add.addEventListener('blur',()=>{if(add.value.trim()){addVarValues(add.value);add.value=''}});
 $('#m-var-values').addEventListener('click',e=>{if(e.target===e.currentTarget)add.focus()});
 // 入にしたとき項目も値も空なら、RNE がいま絞っている条件（例: BOX実績_設備名 = LS4）から始める（探させない）
 $('#m-var-enabled').addEventListener('change',()=>{
  let c=((varLast||{}).conditions||[]).find(x=>x.keys.length);
  if($('#m-var-enabled').checked&&c&&!$('#m-var-item').value.trim()&&!varValues.length&&varScopePicked()==='listed'){$('#m-var-item').value=c.name;addVarValues(c.keys.join(','));$('#m-var-add').focus()}
 });
 ['#m-var-enabled','#m-var-item','#m-var-pattern','#m-var-folder'].forEach(s=>{$(s).addEventListener('input',()=>varPreview());$(s).addEventListener('change',()=>varPreview())});
 // 名前・形式・出力先・RNE を変えたら、値ごとの見込みも変わる
 ['#m-rne-path','#m-output','#m-output-file','#m-output-pattern','#m-format','#m-name'].forEach(s=>$(s)?.addEventListener('change',()=>varPreview()));
 $('#m-var-folder-pick').onclick=async()=>{let p=await browse('folder',$('#m-var-folder').value||$('#m-output').value,undefined,'出力先のフォルダー');if(p){$('#m-var-folder').value=p;varPreview()}};
}
async function applyJob(close=true,quiet=false){
 const updated=collectJob();
 let i=cfg.jobs.findIndex(j=>j.id===updated.id),before=cfg.jobs[i];
 if(i<0)cfg.jobs.unshift(updated);else cfg.jobs[i]=updated;
 // 保存できなかったら一覧は元のまま。直した内容は編集画面に残っている（キャンセルで捨てられる）
 const putBack=()=>{let k=cfg.jobs.findIndex(j=>j.id===updated.id);if(k>=0)cfg.jobs.splice(k,1,...(before?[before]:[]))};
 editing=structuredClone(updated);
 if(!quiet)showWaiting('設定を保存中',`${formatName(updated.output_format)} / ${updated.output_file}`);
 try{
  let r=await putConfig(editingFrom);
  if(!r.ok)throw Error(r.error);
  editingFrom=structuredClone(cfg.jobs.find(j=>j.id===updated.id)||null);
  if(close){$('#editor').close();await init();toast(`保存完了: ${formatName(updated.output_format)} / ${updated.output_file}`)}
  else{render();saveState('対象の設定を保存しました','is-ok');
   // 保存して初めて「保存済みの対象」になる。測れるものを聞き直さないと、
   // 「先に『設定を反映』で対象を保存してください」のままになる。
   if(typeof tmLoadOptions==='function')tmLoadOptions(true)}
  return true;
 }catch(x){putBack();toast(x.message);return false}
 finally{if(!quiet)hideWaiting()}
}
$('#apply').onclick=async e=>{e.preventDefault();await applyJob(true)};

/* V35: dynamic output filename builder */
let namePreviewTimer=null;
function currentNamingMode(){return document.querySelector('.naming-tab.on')?.dataset.mode||'fixed'}
function setNamingMode(mode){$$('.naming-tab').forEach(b=>b.classList.toggle('on',b.dataset.mode===mode));$('#naming-fixed')?.classList.toggle('on',mode==='fixed');$('#naming-template')?.classList.toggle('on',mode==='template');if(mode==='template')refreshNamePreview()}
function initNaming(job){if($('#m-output-pattern'))$('#m-output-pattern').value=job.output_pattern||'';setNamingMode(job.naming_mode==='template'?'template':'fixed')}
function insertToken(tok){let i=$('#m-output-pattern');if(!i)return;let s=i.selectionStart??i.value.length,e=i.selectionEnd??i.value.length;i.value=i.value.slice(0,s)+tok+i.value.slice(e);let pos=s+tok.length;i.focus();i.setSelectionRange(pos,pos);refreshNamePreview();dirty()}
function refreshNamePreview(){let el=$('#m-name-preview'),meta=$('#m-name-preview-meta');if(!el)return;let pattern=$('#m-output-pattern')?.value||'';if(!pattern.trim()){el.textContent='—';if(meta)meta.textContent='パターンを入力すると実ファイル名を試算します';return}clearTimeout(namePreviewTimer);namePreviewTimer=setTimeout(async()=>{try{let r=await fetch('/api/preview-filename',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({pattern,rne_path:$('#m-rne-path').value,name:$('#m-name').value,table:$('#m-table').value,format:normalizeFormat($('#m-format').value),output_file:$('#m-output-file').value})}),d=await r.json();if(!d.ok){el.textContent='(命名エラー)';if(meta)meta.textContent=d.error||'';return}if(d.segments&&d.segments.length)el.innerHTML=segmentHtml(d.segments);else el.textContent=d.filename;if(meta)meta.textContent=(d.is_variable?'色付き部分が変数です。':'変数は使われていません（固定文字）。')+(d.rne_found?` 対象RNE 更新日 ${d.rne_mtime} / 作成日 ${d.rne_ctime}`:' 対象RNEが未検出のため更新日・作成日は空になります')+` / 実行日時 ${d.now}`;renderAlsoFormats()}catch{el.textContent='(プレビュー取得失敗)';if(meta)meta.textContent=''}},250)}
$$('.naming-tab').forEach(b=>b.onclick=()=>{setNamingMode(b.dataset.mode);dirty()});
function setPattern(p){let i=$('#m-output-pattern');if(!i)return;i.value=p;refreshNamePreview();dirty();i.focus();i.setSelectionRange(i.value.length,i.value.length)}
$$('#naming-template [data-token]').forEach(b=>b.onclick=()=>insertToken(b.dataset.token));
$$('#naming-template .chip-preset[data-pattern]').forEach(b=>b.onclick=()=>setPattern(b.dataset.pattern));
if($('#m-digit-insert'))$('#m-digit-insert').onclick=()=>{let v=($('#m-digit-pattern')?.value||'').trim();if(!v)return toast('YYYYMD などの桁数パターンを入力してください');let tok=/[:]/.test(v)?`{time:${v}}`:`{date:${v}}`;insertToken(tok)};
if($('#m-digit-pattern'))$('#m-digit-pattern').addEventListener('keydown',e=>{if(e.key==='Enter'){e.preventDefault();$('#m-digit-insert')?.click()}});
/* 日付・時刻の変数タグビルダー: 使う部分と桁(Y/M/D/h/m/s の数)を選び {now:...} タグを1つ生成する。Excelの書式設定に近い操作感。 */
const VTB_ORDER=['year','month','day','hour','min','sec'],VTB_LETTER={year:'Y',month:'M',day:'D',hour:'h',min:'m',sec:'s'};
/* 日付の対象(現在日時 / 対象ファイル更新日 / 対象ファイル作成日)を、日付の計算(年月日のずらし)と桁数(Y/M/Dの数)の指定とセットで1つの変数タグに組み立てる。 */
const VTB_SOURCES={now:'現在日時',rne_mtime:'対象ファイル更新日',rne_ctime:'対象ファイル作成日'};
let vtbWidth={year:4,month:2,day:2,hour:0,min:0,sec:0},vtbSep='',vtbSource='now',vtbOffset={y:0,m:0,d:0};
function vtbFormat(){let parts=[];VTB_ORDER.forEach(k=>{let w=vtbWidth[k]||0;if(w>0)parts.push(VTB_LETTER[k].repeat(w))});return parts.join(vtbSep)}
/* 日付の計算をタグへ埋め込むオフセット文字列(例: +2Y-1M-7D)。0の単位は省略。年→月→日の順。 */
function vtbOffsetText(){return [['Y',vtbOffset.y|0],['M',vtbOffset.m|0],['D',vtbOffset.d|0]].filter(([u,n])=>n).map(([u,n])=>(n>0?'+':'')+n+u).join('')}
function vtbToken(){let f=vtbFormat();return f?`{${vtbSource}${vtbOffsetText()}:${f}}`:''}
/* 例示用: 基準日へ年月日のずらしを適用する。月末を跨ぐ場合はExcelのEDATE同様に月末へ丸める。 */
function applyVtbOffset(d){let nd=new Date(d),om=(vtbOffset.y|0)*12+(vtbOffset.m|0);if(om){let total=nd.getFullYear()*12+nd.getMonth()+om,y=Math.floor(total/12),m=((total%12)+12)%12,last=new Date(y,m+1,0).getDate();nd=new Date(y,m,Math.min(nd.getDate(),last),nd.getHours(),nd.getMinutes(),nd.getSeconds())}if(vtbOffset.d|0)nd.setDate(nd.getDate()+(vtbOffset.d|0));return nd}
function formatCustomLocal(fmt,d){d=d||new Date();let out='',re=/(Y+|M+|D+|h+|m+|s+|[^YMDhms]+)/g,mm;while((mm=re.exec(fmt))){let run=mm[0],ch=run[0],n=run.length;if(ch==='Y')out+=(n<4?String(d.getFullYear()%(10**n)).padStart(n,'0'):String(d.getFullYear()));else if(ch==='M')out+=String(d.getMonth()+1).padStart(n,'0');else if(ch==='D')out+=String(d.getDate()).padStart(n,'0');else if(ch==='h')out+=String(d.getHours()).padStart(n,'0');else if(ch==='m')out+=String(d.getMinutes()).padStart(n,'0');else if(ch==='s')out+=String(d.getSeconds()).padStart(n,'0');else out+=run}return out}
function vtbOffsetLabel(){let p=[];if(vtbOffset.y|0)p.push(`${Math.abs(vtbOffset.y)}年${vtbOffset.y>0?'後':'前'}`);if(vtbOffset.m|0)p.push(`${Math.abs(vtbOffset.m)}ヶ月${vtbOffset.m>0?'後':'前'}`);if(vtbOffset.d|0)p.push(`${Math.abs(vtbOffset.d)}日${vtbOffset.d>0?'後':'前'}`);return p.join('・')}
function vtbSyncOffsetInputs(){$$('#naming-template .vtb-offbox').forEach(box=>{let k=box.dataset.off,inp=box.querySelector('.vtb-offnum');if(inp)inp.value=Math.trunc(Number(vtbOffset[k])||0)})}
function vtbMarkOffsetPreset(){$$('#naming-template .vtb-offchip').forEach(b=>b.classList.toggle('on',Number(b.dataset.y)===(vtbOffset.y|0)&&Number(b.dataset.m)===(vtbOffset.m|0)&&Number(b.dataset.d)===(vtbOffset.d|0)))}
function vtbRefresh(){let tok=vtbToken(),f=vtbFormat();if($('#vtb-token'))$('#vtb-token').textContent=tok||'（対象と部分を選択）';vtbMarkOffsetPreset();
 let ex=$('#vtb-example');if(ex){if(!f){ex.textContent='—';}else{let sample=formatCustomLocal(f,applyVtbOffset(new Date())),calc=vtbOffsetLabel(),srcNote=vtbSource==='now'?'':`${VTB_SOURCES[vtbSource]}基準`,note=[srcNote,calc?`計算: ${calc}`:''].filter(Boolean).join(' / ');ex.textContent=note?`${sample}（${note}）`:sample}}}
function bindVarTagBuilder(){
 $$('#naming-template .vtb-srcbtn').forEach(b=>b.onclick=()=>{$$('#naming-template .vtb-srcbtn').forEach(x=>x.classList.remove('on'));b.classList.add('on');vtbSource=b.dataset.src||'now';vtbRefresh()});
 $$('#naming-template .vtb-offbox').forEach(box=>{let k=box.dataset.off,inp=box.querySelector('.vtb-offnum');box.querySelectorAll('button[data-step]').forEach(b=>b.onclick=()=>{vtbOffset[k]=(Math.trunc(Number(vtbOffset[k])||0))+Number(b.dataset.step);vtbSyncOffsetInputs();vtbRefresh()});if(inp)inp.addEventListener('input',()=>{vtbOffset[k]=Math.trunc(Number(inp.value)||0);vtbRefresh()})});
 $$('#naming-template .vtb-offchip').forEach(b=>b.onclick=()=>{vtbOffset={y:Number(b.dataset.y)||0,m:Number(b.dataset.m)||0,d:Number(b.dataset.d)||0};vtbSyncOffsetInputs();vtbRefresh()});
 $$('#naming-template .vtb-part').forEach(part=>{let key=part.dataset.part;part.querySelectorAll('.vtb-opts button').forEach(b=>b.onclick=()=>{part.querySelectorAll('.vtb-opts button').forEach(x=>x.classList.remove('on'));b.classList.add('on');vtbWidth[key]=Number(b.dataset.w)||0;vtbRefresh()})});
 $$('#naming-template .vtb-sepbtn').forEach(b=>b.onclick=()=>{$$('#naming-template .vtb-sepbtn').forEach(x=>x.classList.remove('on'));b.classList.add('on');vtbSep=b.dataset.sep||'';vtbRefresh()});
 let ins=$('#vtb-insert');if(ins)ins.onclick=()=>{let tok=vtbToken();if(!tok)return toast('日付・時刻の部分を1つ以上選んでください');insertToken(tok)};
 vtbSyncOffsetInputs();vtbRefresh();
}
bindVarTagBuilder();
if($('#m-output-pattern'))$('#m-output-pattern').addEventListener('input',()=>{refreshNamePreview();dirty()});
if($('#m-output-file'))$('#m-output-file').addEventListener('input',()=>{updateFixedNameNote();renderAlsoFormats();dirty()});
if($('#m-skip-unchanged'))$('#m-skip-unchanged').addEventListener('change',()=>{editing.skip_if_unchanged=$('#m-skip-unchanged').checked});
if($('#m-index-columns'))$('#m-index-columns').addEventListener('input',()=>{editing.index_columns=indexColumns()});
/* v1.0.0: editor modal tabs (基本・入出力 / 自動実行) for a scroll-less layout */
function setEditorTab(tab){$$('.editor-tab').forEach(b=>b.classList.toggle('on',b.dataset.etab===tab));$$('.editor-pane').forEach(p=>p.classList.toggle('on',p.dataset.etab===tab))}
function currentEditorTab(){return document.querySelector('.editor-tab.on')?.dataset.etab||'basic'}
$$('.editor-tab').forEach(b=>b.onclick=()=>{setEditorTab(b.dataset.etab);if(b.dataset.etab==='inspect')inspTaskResume()});   // 調べものが走っていれば途中から追いかける
function updatePeriodBadge(){let b=$('#etab-period-on');if(b)b.hidden=!$('#m-period-enabled')?.checked}
function updateRuleCount(){let n=(editing?.schedules||[]).length,active=(editing?.schedules||[]).filter(r=>r.enabled).length,badge=$('#etab-rule-count');if(!badge)return;badge.hidden=n===0;badge.textContent=active?'ON':'OFF';badge.classList.toggle('is-off',!active);badge.title=`登録ルール ${n}件 / 有効 ${active}件`}
let ruleCalYM=null;
function detailRender(){let t=$('#r-type').value,d=$('#r-detail');
 $('#r-time-wrap').style.display=t==='interval'?'none':'grid';
 $$('#r-type-seg .pattern-card').forEach(c=>c.classList.toggle('on',c.dataset.type===t));
 if(t==='daily')d.innerHTML='<div class="rule-detail-note"><b>毎日実行</b><span>上で指定した時刻に毎日実行します。</span></div>';
 if(t==='weekdays'){let sel=editingRule.weekdays||[];d.innerHTML=`<span class="rule-section-label">実行する曜日</span><div class="weekday-chips">${['月','火','水','木','金','土','日'].map((x,i)=>`<label class="wchip ${sel.includes(i)?'on':''} ${i===5?'sat':''} ${i===6?'sun':''}"><input type="checkbox" value="${i}" ${sel.includes(i)?'checked':''}><span>${x}</span></label>`).join('')}</div><div class="chip-quick"><button type="button" class="mini-btn" data-wd="weekday">平日</button><button type="button" class="mini-btn" data-wd="weekend">週末</button><button type="button" class="mini-btn" data-wd="all">毎日</button><button type="button" class="mini-btn" data-wd="none">解除</button></div><p class="hint">選択した曜日に、上で指定した時刻で実行します。</p>`;$$('#r-detail .wchip input').forEach(cb=>cb.onchange=()=>cb.closest('.wchip').classList.toggle('on',cb.checked));$$('#r-detail .chip-quick .mini-btn').forEach(b=>b.onclick=()=>{let map={weekday:[0,1,2,3,4],weekend:[5,6],all:[0,1,2,3,4,5,6],none:[]}[b.dataset.wd]||[];$$('#r-detail .wchip input').forEach(cb=>{cb.checked=map.includes(Number(cb.value));cb.closest('.wchip').classList.toggle('on',cb.checked)})})}
 if(t==='monthly'){let sel=editingRule.month_days||[1];d.innerHTML=`<span class="rule-section-label">実行する日（毎月）</span><div class="monthday-grid">${Array.from({length:31},(_,k)=>k+1).map(n=>`<button type="button" class="mday ${sel.includes(n)?'on':''}" data-day="${n}">${n}</button>`).join('')}<button type="button" class="mday mday-last ${sel.includes(-1)?'on':''}" data-day="-1">月末</button></div><input id="r-monthdays" type="hidden" value="${E(sel.join(','))}"><p class="hint">選択した日に毎月実行します。「月末」はその月の最終日です。</p>`;$$('#r-detail .mday').forEach(b=>b.onclick=()=>{b.classList.toggle('on');$('#r-monthdays').value=$$('#r-detail .mday.on').map(x=>Number(x.dataset.day)).join(',')})}
 if(t==='interval'){let mins=editingRule.interval_minutes||60;d.innerHTML=`<span class="rule-section-label">実行間隔</span><div class="interval-field"><input id="r-interval" type="number" min="1" value="${mins}"><em>分ごと</em></div><div class="chip-quick">${[15,30,60,120,240].map(v=>`<button type="button" class="mini-btn" data-min="${v}">${v>=60?(v/60)+'時間':v+'分'}</button>`).join('')}</div><p class="hint">アプリ起動中、指定間隔ごとに実行します（時刻指定なし）。</p>`;$$('#r-detail .chip-quick .mini-btn').forEach(b=>b.onclick=()=>{$('#r-interval').value=b.dataset.min})}
 if(t==='specific_dates'){let sel=(editingRule.dates||[]).slice();d.innerHTML=`<span class="rule-section-label">実行する特定日</span><div class="mini-cal"><div class="mini-cal-head"><button type="button" class="iconnav mc-prev" aria-label="前の月">‹</button><b class="mc-title"></b><button type="button" class="iconnav mc-next" aria-label="次の月">›</button></div><div class="mini-cal-week"><span class="wk-sun">日</span><span>月</span><span>火</span><span>水</span><span>木</span><span>金</span><span class="wk-sat">土</span></div><div class="mini-cal-grid"></div></div><div class="picked-dates" id="r-picked"></div><input id="r-dates" type="hidden" value="${E(sel.join(','))}"><p class="hint">カレンダーの日付をクリックして複数選択できます。選択済みはタグの×からも解除できます。</p>`;let base=sel.length?new Date(sel[0]+'T00:00:00'):new Date();if(isNaN(base))base=new Date();ruleCalYM={y:base.getFullYear(),m:base.getMonth()+1};renderMiniCal()}}
function renderMiniCal(){let hid=$('#r-dates');if(!hid||!ruleCalYM)return;let sel=hid.value.split(',').map(x=>x.trim()).filter(Boolean),{y,m}=ruleCalYM;let start=new Date(y,m-1,1).getDay(),days=new Date(y,m,0).getDate();let title=$('#r-detail .mc-title');if(title)title.textContent=`${y}年${m}月`;let grid=$('#r-detail .mini-cal-grid');if(!grid)return;let cells='';for(let i=0;i<start;i++)cells+='<span class="mc-empty"></span>';for(let dn=1;dn<=days;dn++){let iso=`${y}-${String(m).padStart(2,'0')}-${String(dn).padStart(2,'0')}`,dow=new Date(y,m-1,dn).getDay();cells+=`<button type="button" class="mc-day ${sel.includes(iso)?'on':''} ${dow===0?'sun':''} ${dow===6?'sat':''}" data-iso="${iso}">${dn}</button>`}grid.innerHTML=cells;$$('#r-detail .mc-day').forEach(b=>b.onclick=()=>{let iso=b.dataset.iso,cur=hid.value.split(',').map(x=>x.trim()).filter(Boolean),i=cur.indexOf(iso);if(i<0)cur.push(iso);else cur.splice(i,1);cur.sort();hid.value=cur.join(',');renderMiniCal()});let pv=$('#r-detail .mc-prev'),nx=$('#r-detail .mc-next');if(pv)pv.onclick=()=>{ruleCalYM.m--;if(ruleCalYM.m<1){ruleCalYM.m=12;ruleCalYM.y--}renderMiniCal()};if(nx)nx.onclick=()=>{ruleCalYM.m++;if(ruleCalYM.m>12){ruleCalYM.m=1;ruleCalYM.y++}renderMiniCal()};renderPickedDates()}
function renderPickedDates(){let hid=$('#r-dates'),box=$('#r-picked');if(!hid||!box)return;let sel=hid.value.split(',').map(x=>x.trim()).filter(Boolean);box.innerHTML=sel.length?sel.map(x=>`<span class="date-tag" data-iso="${E(x)}">${E(x)}<i>×</i></span>`).join(''):'<span class="picked-empty">未選択</span>';$$('#r-picked .date-tag i').forEach(ic=>ic.onclick=()=>{let iso=ic.parentElement.dataset.iso,cur=hid.value.split(',').map(x=>x.trim()).filter(Boolean).filter(x=>x!==iso);hid.value=cur.join(',');renderMiniCal()})}
function currentRuleFromForm(){let r={type:$('#r-type')?.value||'daily',time:$('#r-time')?.value||'06:00'};if(r.type==='weekdays')r.weekdays=$$('#r-detail input:checked').map(x=>Number(x.value));if(r.type==='monthly')r.month_days=($('#r-monthdays')?.value||'').split(',').map(Number).filter(Number.isFinite);if(r.type==='interval')r.interval_minutes=Math.max(1,Number($('#r-interval')?.value)||60);if(r.type==='specific_dates')r.dates=($('#r-dates')?.value||'').split(',').map(x=>x.trim()).filter(Boolean);return r}
function updateRuleLiveSummary(){let el=$('#r-live-summary');if(!el)return;let s=scheduleSummary(currentRuleFromForm());el.textContent=s||'条件を選択してください'}
/* v1.4.0: 自動実行スケジュールのおすすめプリセット(サジェスト)。
   実務でよく使う組み合わせをワンクリックで一括入力し、その後に個別調整できる。
   icon: パターン種別の識別記号 / sub: 実行タイミングの短い説明。*/
const RULE_PRESETS=[
 {label:'平日 始業前',sub:'月〜金 8:30',icon:'週',type:'weekdays',time:'08:30',weekdays:[0,1,2,3,4],name:'平日始業前更新'},
 {label:'平日 昼休み',sub:'月〜金 12:00',icon:'週',type:'weekdays',time:'12:00',weekdays:[0,1,2,3,4],name:'平日昼休み更新'},
 {label:'平日 終業後',sub:'月〜金 17:30',icon:'週',type:'weekdays',time:'17:30',weekdays:[0,1,2,3,4],name:'平日終業後更新'},
 {label:'毎日 夜間',sub:'毎日 22:00',icon:'毎',type:'daily',time:'22:00',name:'夜間更新'},
 {label:'毎日 早朝',sub:'毎日 6:00',icon:'毎',type:'daily',time:'06:00',name:'早朝更新'},
 {label:'1時間ごと',sub:'稼働中 60分間隔',icon:'間',type:'interval',interval_minutes:60,name:'1時間ごと更新'},
 {label:'30分ごと',sub:'稼働中 30分間隔',icon:'間',type:'interval',interval_minutes:30,name:'30分ごと更新'},
 {label:'月初 更新',sub:'毎月1日 6:00',icon:'月',type:'monthly',time:'06:00',month_days:[1],name:'月初更新'},
 {label:'月末 更新',sub:'毎月末 22:00',icon:'月',type:'monthly',time:'22:00',month_days:[-1],name:'月末更新'},
];
function sameSet(a,b){let x=[...new Set((a||[]).map(Number))].sort((m,n)=>m-n),y=[...new Set((b||[]).map(Number))].sort((m,n)=>m-n);return x.length===y.length&&x.every((v,i)=>v===y[i])}
function presetMatches(p){let r=currentRuleFromForm();if(r.type!==p.type)return false;if(p.type!=='interval'&&(r.time||'')!==(p.time||''))return false;if(p.type==='weekdays')return sameSet(r.weekdays,p.weekdays);if(p.type==='monthly')return sameSet(r.month_days,p.month_days);if(p.type==='interval')return Number(r.interval_minutes)===Number(p.interval_minutes);return true}
function markActivePreset(){$$('#r-presets .preset-chip').forEach((b,i)=>b.classList.toggle('on',presetMatches(RULE_PRESETS[i])))}
function renderPresets(){let box=$('#r-presets');if(!box)return;box.innerHTML=RULE_PRESETS.map((p,i)=>`<button type="button" class="preset-chip" role="option" data-i="${i}" title="${E(p.label)}（${E(p.sub)}）"><i class="preset-ic pi-${p.type}">${E(p.icon)}</i><span class="preset-tx"><b>${E(p.label)}</b><small>${E(p.sub)}</small></span></button>`).join('');box.querySelectorAll('.preset-chip').forEach(b=>b.onclick=()=>applyPreset(RULE_PRESETS[Number(b.dataset.i)]));markActivePreset()}
function applyPreset(p){if(!editingRule)return;editingRule.type=p.type;editingRule.time=p.time||editingRule.time||'06:00';if(p.type==='weekdays')editingRule.weekdays=(p.weekdays||[]).slice();if(p.type==='monthly')editingRule.month_days=(p.month_days||[1]).slice();if(p.type==='interval')editingRule.interval_minutes=p.interval_minutes||60;if($('#r-type'))$('#r-type').value=p.type;if($('#r-time'))$('#r-time').value=editingRule.time;let nm=$('#r-name');if(nm&&(!nm.value.trim()||RULE_PRESETS.some(x=>x.name===nm.value.trim())))nm.value=p.name;detailRender();updateRuleLiveSummary();markActivePreset();toast(`「${p.label}」の条件を入力しました。個別に調整できます`)}
function onRuleFormChange(){updateRuleLiveSummary();markActivePreset()}
function openRule(r,isNew=false){editingRule=structuredClone(r);editingRule._new=isNew;$('#r-id').value=r.id;$('#r-name').value=r.name;$('#r-enabled').checked=r.enabled;$('#r-type').value=r.type;$('#r-time').value=r.time||'06:00';detailRender();updateRuleLiveSummary();renderPresets();$('#rule-editor').showModal()}$('#r-type').onchange=()=>{editingRule.type=$('#r-type').value;detailRender();onRuleFormChange()};
$$('#r-type-seg .pattern-card').forEach(c=>c.onclick=()=>{$('#r-type').value=c.dataset.type;if(editingRule)editingRule.type=c.dataset.type;detailRender();onRuleFormChange()});
$$('#r-time-wrap .time-chip').forEach(b=>b.onclick=()=>{if($('#r-time'))$('#r-time').value=b.dataset.time;onRuleFormChange()});
if($('#rule-editor')){$('#rule-editor').addEventListener('input',onRuleFormChange);$('#rule-editor').addEventListener('change',onRuleFormChange)}
$('#rule-apply').onclick=e=>{e.preventDefault();editingRule.name=$('#r-name').value.trim();editingRule.enabled=$('#r-enabled').checked;editingRule.type=$('#r-type').value;editingRule.time=$('#r-time').value;if(editingRule.type==='weekdays')editingRule.weekdays=$$('#r-detail input:checked').map(x=>Number(x.value));if(editingRule.type==='monthly')editingRule.month_days=$('#r-monthdays').value.split(',').map(Number).filter(Number.isFinite);/* 空欄は Number('')===0 になり、0分は「毎分（＝終わるたび）」として走り続ける。
   画面の表示は interval_minutes||60 なので「60分ごと」と出たまま食い違っていた。 */
if(editingRule.type==='interval')editingRule.interval_minutes=Math.max(1,Number($('#r-interval').value)||60);if(editingRule.type==='specific_dates')editingRule.dates=$('#r-dates').value.split(',').map(x=>x.trim()).filter(Boolean);delete editingRule._new;let i=editing.schedules.findIndex(r=>r.id===editingRule.id);if(i<0)editing.schedules.push(editingRule);else editing.schedules[i]=editingRule;$('#rule-editor').close();rulesRender()};
/* ==== このPCでの実際の場所 ==================================================
   設定はBOXのマスターを通じて全PCへ配られる。絶対パスで特定の利用者の
   フォルダーを書くと、別のPCでは他人のフォルダーを指して実行できない。
   実際に走らせるまで気づけなかったので、設定の画面でそのまま見せる。 */
/* 実体が無いだけで赤くすると、本当に直すべきものが埋もれる。いまの構成で要るか
   （required / fallback / unused）はサーバーが決め、画面はその重みどおりに並べる。 */
const MP_STATE={ok:['使えます','ok'],warn:['注意','warn'],ng:['要対応','ng']};
const MP_ROLE={required:['','',0],fallback:['予備','fb',1],unused:['いまは不要','un',2]};
function mpWord(x){
 if(x.state!=='ok')return MP_STATE[x.state]||MP_STATE.ok;
 let r=MP_ROLE[x.role]||MP_ROLE.required;
 return r[0]?[r[0],r[1]]:MP_STATE.ok;
}
/* 設定の入力欄と「このPCでの状態」は、以前は別々の一覧だった。同じ symnavim.conf が
   画面に2回出て、しかも役割の説明は片方にしか付いていない。1つの設定は1か所にまとめ、
   入力欄そのものに役割・実体・状態を添える。 */
/* ==== 共通設定（2.1.2 で作り直し。案 H: tests/ui-proposals/2026-10-settings） ==============
   2.1.3: 横幅の使い方を案 J に（tests/ui-proposals/2026-10-settings-width）。項目は表の行「項目｜設定｜説明と推奨」、
   区分の見出しの下に帯（推奨と違う所・直すところ）。
   残す設定を1つの一覧（SETTING_FIELDS）にまとめ、欄の作成・値の反映・推奨と違うかの判定・まとめと左の欄の札を、
   すべてここから作る。推奨（既定値）の出どころはサーバーの SETTING_DEFAULTS（/api/config の setting_defaults）。
   設定を足すときは、サーバーの SETTING_DEFAULTS とこの一覧に1行ずつ足す。 */
const SF=(key,type,o={})=>({key,type,...o});
const SETTING_FIELDS=[
 {cat:'run',label:'同時実行ライン',hint:'いくつの対象を同時に取るか（1 直列 · 2〜11 軽め · 12 推奨 · 13〜24 環境しだい）',parts:[SF('api_parallel_lines','int',{min:1,max:24,unit:'ライン'})]},
 {cat:'run',label:'値ごとに分けて出すときの既定の取り方',hint:'対象の設定で「既定に従う」を選んだ対象が、この取り方で動きます。どちらでも出るファイルは同じです',
  parts:[SF('variant_method','choice',{options:[['combined','まとめて1回','問い合わせ1回 · 受け取ってから分ける'],['parallel','値ごとに並列','値ごとに同時に問い合わせ · 大きいと速いことがある']]})]},
 {cat:'run',label:'失敗したときの取り直し',hint:'自動実行が失敗したとき、失敗した対象だけを待ってから取り直します（手動の実行は取り直しません）',
  parts:[SF('retry_enabled','bool',{text:'自動実行が失敗したら取り直す'}),SF('retry_delay_minutes','int',{min:1,max:180,unit:'分後',when:s=>s.retry_enabled!==false}),SF('retry_max','int',{min:0,max:5,unit:'回まで',when:s=>s.retry_enabled!==false})]},
 {cat:'run',label:'自動実行の取りこぼし',hint:'予定の時刻にほかの処理が動いていたとき、この時間内なら手が空いてから実行します（0 なら実行しない）',parts:[SF('schedule_catchup_minutes','int',{min:0,max:720,step:5,unit:'分以内なら遅れて実行'})]},
 {cat:'run',adv:true,label:'ライン起動の間隔',hint:'一斉に起動すると接続が混み合うので、少しずつずらします（0 なら一斉）',parts:[SF('api_worker_stagger_ms','int',{min:0,max:5000,step:100,unit:'ミリ秒'})]},
 {cat:'run',adv:true,label:'手元の処理のライン',hint:'テキストと結合を同時に流す数。0 なら自動（同時実行ラインに合わせて最大4）',parts:[SF('local_parallel_lines','int',{min:0,max:12,unit:'ライン'})]},
 {cat:'run',adv:true,label:'結合の待ち合わせ',hint:'材料を作る対象が作成中・まもなく作成なら、それが済んでから結合します',
  parts:[SF('join_wait_enabled','bool',{text:'材料がそろうのを待ってから結合する'}),SF('join_wait_lookahead_seconds','int',{min:0,max:3600,unit:'秒先の予定まで見る',when:s=>s.join_wait_enabled!==false}),SF('join_wait_max_seconds','int',{min:0,max:86400,unit:'秒まで待つ',when:s=>s.join_wait_enabled!==false})]},
 {cat:'run',adv:true,label:'ログの大きさ',hint:'app.log がこの大きさを超えたら次のファイルへ送り、古いものは世代数を超えたぶんから消します',parts:[SF('log_max_mb','int',{min:1,max:500,unit:'MB で次へ'}),SF('log_keep','int',{min:0,max:20,unit:'世代残す'})]},
 {cat:'safe',label:'0件なら公開しない',hint:'取れた行が0件のとき、いまのファイルを差し替えずに残します',parts:[SF('reject_zero_rows','bool',{text:'0件なら、いまのファイルを残す'})]},
 {cat:'safe',label:'差し替える前の控え',hint:'控えは「場所」の控えの置き場へ取ります',after:()=>refreshMachinePaths(),
  parts:[SF('backup_enabled','bool',{text:'差し替える前に控えを取る'}),SF('backup_mode','choice',{options:[['generations','世代で残す'],['days','日数で残す'],['both','両方で残す']],when:s=>s.backup_enabled!==false}),
         SF('backup_generations','int',{min:1,max:9999,unit:'世代',when:s=>s.backup_enabled!==false&&s.backup_mode!=='days'}),
         SF('backup_retention_days','int',{min:1,max:3650,unit:'日',when:s=>s.backup_enabled!==false&&(s.backup_mode==='days'||s.backup_mode==='both')})]},
];
const settingDefaults=()=>cfg?.setting_defaults||{};
const partShown=(p,st)=>!p.when||p.when(st);
function partText(p,v){
 if(p.type==='bool')return v===false?'切':'入';
 if(p.type==='choice')return (p.options.find(o=>o[0]===v)||[,String(v??'')])[1];
 return `${Number(v)}${p.unit||''}`;
}
const partSame=(p,a,b)=>p.type==='int'?Number(a)===Number(b):p.type==='bool'?(a!==false)===(b!==false):String(a)===String(b);
/* 推奨と違うか。見えている部品だけで比べる（切ってある取り直しの「分後」は比べない） */
function fieldDev(f){let st=cfg.settings,d=settingDefaults();return f.parts.some(p=>partShown(p,st)&&p.key in d&&!partSame(p,st[p.key],d[p.key]))}
const fieldRec=f=>{let d=settingDefaults();return f.parts.filter(p=>partShown(p,d)&&p.key in d).map(p=>partText(p,d[p.key])).join(' · ')};
const fieldNow=f=>f.parts.filter(p=>partShown(p,cfg.settings)).map(p=>partText(p,cfg.settings[p.key])).join(' · ');
function partHtml(p){
 let v=cfg.settings[p.key],id='sf-'+p.key;
 if(p.type==='bool')return `<label class="sf-tog"><input id="${id}" type="checkbox" ${v===false?'':'checked'}><i aria-hidden="true"></i><span>${E(p.text)}</span></label>`;
 if(p.type==='choice')return `<div class="var-method-seg sf-seg${p.options.length===2?' is-two':''}" role="radiogroup">${p.options.map(([k,b,sm])=>`<label class="${k===v?'on':''}"><input type="radio" name="${id}" value="${E(k)}" ${k===v?'checked':''}><b>${E(b)}</b>${sm?`<small>${E(sm)}</small>`:''}</label>`).join('')}</div>`;
 return `<label class="sf-num"><input id="${id}" type="number" min="${p.min}" max="${p.max}" step="${p.step||1}" value="${E(v)}"><em>${E(p.unit||'')}</em></label>`;
}
function fieldHtml(f,i){
 let first=f.parts[0],rest=f.parts.slice(1);
 return `<div class="sf" data-f="${i}"><div class="sf-l"><b>${E(f.label)}</b></div>`
  +`<div class="sf-c"><div class="sf-p" data-k="${first.key}">${partHtml(first)}</div>`
  +(rest.length?`<div class="sf-row">${rest.map(p=>`<div class="sf-p" data-k="${p.key}">${partHtml(p)}</div>`).join('')}</div>`:'')+`</div>`
  +`<div class="sf-d"><i class="sf-rec"></i><small>${E(f.hint||'')}</small><button type="button" class="textbtn sf-reset" hidden></button></div></div>`;
}
function paintField(row){
 let f=SETTING_FIELDS[Number(row.dataset.f)],st=cfg.settings,dev=fieldDev(f);
 f.parts.forEach(p=>{let w=row.querySelector(`.sf-p[data-k="${p.key}"]`);if(w)w.hidden=!partShown(p,st)});
 row.classList.toggle('is-dev',dev);
 let rec=row.querySelector('.sf-rec');rec.textContent=dev?'推奨と違う':'推奨 '+fieldRec(f);
 let rs=row.querySelector('.sf-reset');rs.hidden=!dev;rs.textContent=`推奨（${fieldRec(f)}）に戻す`;
 row.querySelectorAll('.sf-seg label').forEach(l=>l.classList.toggle('on',!!l.querySelector('input')?.checked));
}
function setSetting(f,p,value){
 if(p.type==='int'){let n=Math.round(Number(value));if(!Number.isFinite(n))n=Number(settingDefaults()[p.key]??p.min);value=Math.max(p.min,Math.min(p.max,n))}
 cfg.settings[p.key]=value;
}
function renderSettingFields(){
 [['#sf-run',x=>x.cat==='run'&&!x.adv],['#sf-run-adv',x=>x.cat==='run'&&x.adv],['#sf-safe',x=>x.cat==='safe']].forEach(([sel,want])=>{
  let box=$(sel);if(!box)return;
  box.innerHTML=SETTING_FIELDS.map((f,i)=>want(f)?fieldHtml(f,i):'').join('');
 });
 $$('.sf[data-f]').forEach(row=>{
  let f=SETTING_FIELDS[Number(row.dataset.f)];
  f.parts.forEach(p=>{
   let apply=v=>{setSetting(f,p,v);paintAfterSettingChange(f)};
   if(p.type==='choice')row.querySelectorAll(`input[name="sf-${p.key}"]`).forEach(r=>r.onchange=()=>apply(r.value));
   else{let inp=row.querySelector('#sf-'+p.key);if(!inp)return;
    inp.onchange=()=>{apply(p.type==='bool'?inp.checked:inp.value);if(p.type==='int')inp.value=cfg.settings[p.key]}}
  });
  row.querySelector('.sf-reset').onclick=()=>{let d=settingDefaults();f.parts.forEach(p=>{if(p.key in d)cfg.settings[p.key]=d[p.key]});
   renderSettingFields();paintAfterSettingChange(f);toast(`「${f.label}」を推奨に戻しました`)};
 });
 let adv=$('#sf-adv');if(adv&&!adv.dataset.bound){adv.dataset.bound='1';adv.addEventListener('toggle',()=>{adv.dataset.touched='1'})}
 paintSettings();
}
function paintAfterSettingChange(f){dirty();paintSettings();f.after?.()}
function paintSettings(){if(!cfg?.settings)return;$$('.sf[data-f]').forEach(paintField);paintSettingsStatus()}
/* 区分ごとの状態（まとめ・左の欄の札・区分の見出し）。接続と場所はサーバーの判定（接続情報・API・置き場）をそのまま使う */
let apiReadinessLast=null,machinePathsLast=null;
function settingsStatus(){
 let st={},devOf=cat=>SETTING_FIELDS.filter(f=>f.cat===cat&&fieldDev(f));
 let lx=loginState,ar=apiReadinessLast;
 let loginOk=!!(lx&&lx.ok&&(lx.saved||lx.source==='conf'||!lx.needed));
 st.conn={tone:!lx||!ar?'n':loginOk&&ar.ok?'ok':'ng',chip:!lx||!ar?'確認中':loginOk&&ar.ok?'使えます':'要対応',
  items:[['接続情報',lx?(lx.saved?'登録済み':lx.source==='conf'?'共有のファイルから':lx.needed?'未登録':'未登録（いまは不要）'):'確認中',!!lx&&!loginOk],['API',ar?(ar.ok?'使えます':'使えません'):'確認中',!!ar&&!ar.ok]]};
 st.conn.text=st.conn.items.map(([n,v])=>`${n} ${v}`).join(' · ');
 let rows=(machinePathsLast?.rows||[]).filter(x=>x.key in paths&&!PATH_HOME[x.key]);
 let ng=rows.filter(x=>x.state==='ng'),off=rows.filter(x=>x.role==='unused'||(x.role==='fallback'&&x.state!=='ok')),used=rows.filter(x=>!off.includes(x)&&x.state!=='ng');
 st.place={tone:!machinePathsLast?'n':ng.length?'ng':'ok',chip:!machinePathsLast?'確認中':ng.length?'要対応':`${used.length}か所OK`,
  text:!machinePathsLast?'確認中':[ng.length?`${ng.map(x=>paths[x.key][0]).join('・')} が使えません`:'',used.length?ng.length?`ほか ${used.length}か所は使えます`:`${used.map(x=>paths[x.key][0]).join('・')} OK`:'',off.length?`${off.length}か所は使っていません`:''].filter(Boolean).join(' · '),
  items:!machinePathsLast?[['置き場','確認中']]:[...ng.map(x=>[paths[x.key][0],'使えません',true]),...used.map(x=>[paths[x.key][0],'使えます']),...off.map(x=>[paths[x.key][0],'使っていません'])]};
 ['run','safe'].forEach(cat=>{let dev=devOf(cat),main=SETTING_FIELDS.filter(f=>f.cat===cat&&!f.adv);
  st[cat]={tone:dev.length?'warn':'ok',chip:dev.length?`推奨と違う ${dev.length}`:'推奨どおり',dev,
   items:main.map(f=>[f.label.replace(/^値ごとに分けて出すときの既定の/,'値ごとの'),fieldNow(f)])}});
 return st;
}
// 直すところがあるときの、まとめのボタンの言い方
const SS_FIX={conn:'接続を設定する',place:'場所を直す'};
const SS_ORDER=[['conn','接続'],['place','場所'],['run','動かし方'],['safe','守り']];
/* 区分の見出しの下の帯。直すところ・推奨と違う所があるかを、区分を開いた最初に言う */
function settingsBanner(k,x){
 if(x.tone==='n')return ['n','確認しています',''];
 if(k==='run'||k==='safe')return (x.dev||[]).length?['warn',`推奨と違う所が ${x.dev.length} つあります`,`${x.dev.map(f=>f.label).join('・')}（行の右の「推奨に戻す」で戻せます）`]:['ok','推奨と違う所はありません','推奨と違う値にすると、その行に黄色の印と「推奨に戻す」が出ます'];
 return x.tone==='ng'?['ng','直すところがあります',x.text]:['ok','直すところはありません',x.text];
}
function paintSettingsStatus(){
 if(!cfg?.settings||!$('#ss-cards'))return;
 let st=settingsStatus(),ng=SS_ORDER.filter(([k])=>st[k].tone==='ng'),dev=SS_ORDER.reduce((a,[k])=>a+(st[k].dev||[]).length,0);
 $$('[data-st]').forEach(el=>{let k=el.dataset.st,x=k==='summary'?(ng.length?{tone:'ng',chip:'要対応'}:dev?{tone:'warn',chip:`推奨と違う ${dev}`}:null):st[k];
  el.className='sn-st'+(x?' is-'+x.tone:'');el.textContent=x?x.chip:''});
 $$('[data-st-pill]').forEach(el=>{let x=st[el.dataset.stPill];if(!x)return;el.className='pill sn-pill is-'+x.tone;el.textContent=x.chip});
 $$('[data-st-banner]').forEach(el=>{let x=st[el.dataset.stBanner];if(!x)return;let [tone,b,t]=settingsBanner(el.dataset.stBanner,x);el.className='sf-banner is-'+tone;el.innerHTML=`<b>${E(b)}</b>${t?`<span>${E(t)}</span>`:''}`});
 $('#ss-lead').textContent=ng.length?`直すところがあります: ${ng.map(x=>x[1]).join('・')}`:dev?`直すところはありません · 推奨と違う項目が ${dev} つあります`:'直すところはありません · すべて推奨どおりです';
 $('#ss-cards').innerHTML=SS_ORDER.map(([k,t])=>{let x=st[k];
  return `<button type="button" class="ss-card is-${x.tone}" data-go="${k}"><span class="sn-st is-${x.tone}">${E(x.chip)}</span><b>${t}</b><span class="ss-items">${x.items.map(([n,v,ng])=>`<span${ng?' class="is-ng"':''}><small>${E(n)}</small>${E(v)}</span>`).join('')}</span>`
   +((x.dev||[]).length?`<em>推奨と違う: ${x.dev.map(f=>E(f.label)).join('・')}</em>`:'')+`<i class="ss-go">${x.tone==='ng'&&SS_FIX[k]||'開く ›'}</i></button>`}).join('');
 $$('#ss-cards .ss-card').forEach(b=>b.onclick=()=>document.querySelector(`#settings-nav .settings-navbtn[data-cat="${b.dataset.go}"]`)?.click());
 let adv=SETTING_FIELDS.filter(f=>f.adv),advDev=adv.filter(fieldDev);
 let as=$('#sf-adv-sum');if(as)as.textContent=advDev.length?`推奨と違う: ${advDev.map(f=>f.label).join('・')}`:'すべて推奨どおり';
 let ad=$('#sf-adv');if(ad&&advDev.length&&!ad.dataset.touched)ad.open=true;
}
/* 置き場の欄（接続情報の取り込み元は「接続」へ、ほかは「場所」へ） */
function pathRowsHtml(want){
 return Object.entries(paths).filter(([k])=>want(k)).map(([k,a])=>`<label class="pf-row" id="pf-${k}"><div class="pf-top"><b>${a[0]}</b><i class="pf-badge">確認中</i></div><div class="browse"><input id="${k}" value="${E(cfg[k]||'')}"><div class="path-actions">${['symnavim_conf','accdb_template'].includes(k)?`<button class="pathcheck verify-btn" data-k="${k}" type="button">確認</button>`:''}<button class="pathpick browse-btn" data-k="${k}" type="button">参照</button></div></div><div class="pf-note"></div></label>`).join('');
}
let mpTimer=null;
async function loadMachinePaths(){
 let box=$('#pathform');if(!box)return;
 try{
  let d=await fetch('/api/machine-paths',{cache:'no-store'}).then(r=>r.json());
  let who=$('#mp-who');
  if(who)who.textContent=`このPC: ${d.host||''}${d.user?' / '+d.user:''}${d.profile?'（'+d.profile+'）':''}`;
  let st=$('#mp-state');
  if(st){st.textContent=d.summary||'';st.className='pill '+(d.ok?'pill-ok':'pill-ng')}
  // 直すべきものが上、いま使わないものが下。読む順がそのまま優先順になる。
  let order=x=>(x.state==='ng'?-2:x.state==='warn'?-1:(MP_ROLE[x.role]||MP_ROLE.required)[2]);
  let sorted=(d.rows||[]).map((x,i)=>[order(x),i,x]).sort((a,b)=>a[0]-b[0]||a[1]-b[1]).map(x=>x[2]);
  let shown=0,firstUnused=null;
  sorted.forEach(x=>{
   let row=$('#pf-'+x.key);if(!row)return;
   let [word,tone]=mpWord(x);
   row.style.order=(++shown)*2;
   row.className='pf-row is-'+tone+(x.role==='unused'?' is-off':'');
   if(x.role==='unused'&&firstUnused===null)firstUnused=shown;
   let b=row.querySelector('.pf-badge');if(b){b.textContent=word;b.title=x.why||''}
   let n=row.querySelector('.pf-note');
   if(n)n.innerHTML=`<code class="pf-real" title="${E(x.resolved)}">実体: ${E(x.resolved)}</code>`
    +(x.note?`<small>${E(x.note)}</small>`:(x.why?`<small>${E(x.why)}</small>`:''))
    +(x.foreign?`<button type="button" class="secondary mp-fix" data-k="${E(x.key)}">このPCの場所へ直す</button>`:'');
  });
  // 区切りは1本だけ。ここから下は、いまの登録では読まれない。
  let div=$('#pf-divider');
  if(div){
   if(firstUnused===null)div.hidden=true;
   else{div.hidden=false;div.style.order=firstUnused*2-1}
  }
  machinePathsLast=d;paintSettingsStatus();
  let fb=$('#mp-fixed');
  if(fb)fb.innerHTML=(d.fixed||[]).map(x=>`<div class="mp-row is-fix"><i>固定</i><div class="mp-main">`
    +`<b>${E(x.label)}</b><code class="mp-real" title="${E(x.path)}">${E(x.path)}</code>`
    +`<small>${E(x.note)}</small></div></div>`).join('');
  $$('.mp-fix').forEach(b=>b.onclick=()=>{
   let k=b.dataset.k,inp=$('#'+k);
   let v=k==='backup_folder'?'<PC>\\backup':'<PC>\\'+k;
   cfg[k]=v;if(inp){inp.value=v;inp._refreshPathControl?.()}
   dirty();toast(`${k} をこのPCの場所（${v}）へ直しました`);refreshMachinePaths(900);
  });
 }catch{let st=$('#mp-state');if(st){st.textContent='確認できませんでした';st.className='pill pill-ng'}}
}
/* 「もう一度調べる」を押さないと現状が分からない、という状態を無くす。設定を触った直後・
   保存した直後に、まとめて1回だけ調べ直す。 */
function refreshMachinePaths(delay){clearTimeout(mpTimer);mpTimer=setTimeout(loadMachinePaths,delay||400)}
if($('#mp-reload'))$('#mp-reload').onclick=()=>{clearTimeout(mpTimer);loadMachinePaths()};
/* 設定の保存。送った内容で全体を置き換えるので、版を持ち回り、食い違いはサーバーに断ってもらう（409）。
   断られたら、読み込んだとき（cfgBase）・自分の分（cfg）・いまの設定の 3 つを比べ、直した所だけを合わせて送り直す
   （config-merge.js）。同じ所を両方で直していたときだけ、どちらを残すかを聞く（askClashes）。
   保存は 1 つずつ順に行い、送る中身は順番が来たときの cfg から作る（並んで送ると、自分の保存どうしが食い違うため）。
   from … 編集画面で開いたときの対象。開いているあいだに、ほかの画面の変更が一覧へ入っていても気づけるようにする。 */
let cfgBase=null,cfgTurn=Promise.resolve();
async function readConfig(){
 let c=await fetch('/api/config').then(r=>r.json());
 c.jobs.forEach(j=>{j.id=j.id||uid();j.name=j.name||j.rne.replace(/\.RNE$/i,'');j.schedules=j.schedules||[]});
 return c;
}
/* 読み直し。保存と入れ違いにならないよう、同じ順番の列に並べる */
function loadConfig(){
 let done=cfgTurn.then(readConfig).then(c=>{cfg=c;cfgBase=structuredClone(c)});
 cfgTurn=done.catch(()=>{});return done;
}
function putConfig(from){
 let answer=cfgTurn.then(()=>sendConfig(from));
 // 保存すると、サーバーが形をそろえる（拡張子など）。そろえた後の中身を、次に比べる元にしてから次の保存へ進む
 cfgTurn=answer.then(async d=>{if(!d.ok)return;let c=await readConfig();if(c.settings_revision===cfgBase.settings_revision){takeIn(cfgBase,c);cfgBase=c}if(d.joined){render();fillSuggestions()}}).catch(()=>{});
 return answer;
}
async function sendConfig(from){
 let sent=structuredClone(cfg),body=sent,base=cfgBase,joined=false,r=null;
 let send=()=>fetch('/api/config',{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
 let known=from&&base.jobs.find(j=>j.id===from.id);
 if(from&&!DRMerge.same(known,from))base={...base,jobs:base.jobs.filter(j=>j!==known).concat(from)};
 else r=await send();
 for(let n=0;(!r||r.status===409)&&n<5;n++){
  let now=await readConfig(),m=DRMerge.merge(base,body,now);
  if(m.clashes.length){
   let picks=await askClashes(m.clashes);
   if(!picks)return {ok:false,later:m.clashes.length,error:'まだ保存していません。保存するときに、残すほうを選べます'};
   m=DRMerge.merge(base,body,now,picks);
  }
  joined=joined||m.joined;body=m.value;base=now;r=await send();
 }
 let d=await r.json().catch(()=>({}));
 if(!r.ok)return {ok:false,error:d.error||'HTTP '+r.status};
 body.settings_revision=d.settings_revision;
 takeIn(sent,body);cfgBase=structuredClone(body);
 if(joined)toast('ほかの画面の変更と合わせて保存しました');
 return {ok:true,joined};
}
/* 食い違いを、利用者の言葉で見せるための呼び名。ここに無い項目は「そのほかの設定」にまとめる */
const JOB_WORD={source:'入力の種類',rne_path:'RNEファイル',text_path:'テキストファイル',sheet:'読込シート',type:'読込形式',output_folder:'出力先',output_format:'出力形式',output_file:'ファイル名',
 output_pattern:'命名パターン',extra_formats:'同時に出す形式',table:'テーブル名',skip_if_unchanged:'前回と同じなら更新しない',index_columns:'索引の列',period:'期間',variants:'値ごとの出力',folder:'調べるフォルダー',post:'出力のあとの処理',
 layout_id:'読取マスタ',recipe_id:'結合マスタ',query_id:'クエリ',query_out:'出すクエリ',name:'名前',enabled:'有効・無効',group:'グループ',comment:'コメント',viewer:'データビュワーの見せ方',schedules:'自動実行'};
/* 利用者に見せて意味が通る値。番号や入れ子の設定は、値ではなく「変えた」とだけ言う */
const JOB_PLAIN=['rne_path','text_path','sheet','type','output_folder','output_format','output_file','output_pattern','extra_formats','table','skip_if_unchanged','index_columns','name','enabled','group','comment'];
function clashValue(k,v){
 if(k==='enabled')return v===false?'無効':'有効';
 if(k==='output_format')return formatName(normalizeFormat(v));
 if(k==='extra_formats')v=(v||[]).map(formatName);
 if(Array.isArray(v))v=v.join('・');
 return v===true?'する':v===false?'しない':v===''||v==null?'（なし）':String(v);
}
const CLASH_SKIP=['output_plan','output_is_variable','rne'];       // 直した所に数えない項目（サーバーが付ける物・RNEファイルから決まる物）
const clashRule=r=>r?`${scheduleSummary(r)}${r.enabled===false?'（止めている）':''}`:'（なし）';
/* 1 件の食い違い → 直した所の呼び名と、項目ごとの「元・あなた・ほかの画面」 */
function clashRows(c){
 let {was,mine,theirs}=c,pick=(k,name,f)=>({k:name,was:f(was),me:f(mine),you:f(theirs),meNew:!DRMerge.same(was?.[k],mine?.[k]),youNew:!DRMerge.same(was?.[k],theirs?.[k])});
 if(c.unit==='gone'){
  let thing=c.rule!=null?'この予定':'この対象',left=mine||theirs,ks=c.rule!=null?['']:Object.keys({...was,...left}).filter(k=>!CLASH_SKIP.includes(k)&&!DRMerge.same(was[k],left[k]));
  // 値で言える物から 3 つまで。残りは数だけ言う
  ks.sort((a,b)=>JOB_PLAIN.includes(b)-JOB_PLAIN.includes(a));
  let lines=ks.slice(0,3).map(k=>k===''?['',clashRule(was),`「${clashRule(left)}」に変えた`]:JOB_PLAIN.includes(k)?[JOB_WORD[k],clashValue(k,was[k]),`「${clashValue(k,left[k])}」に変えた`]:[JOB_WORD[k]||'そのほかの設定','','変えた']);
  if(ks.length>3)lines.push(['',"",`ほか ${ks.length-3} か所を変えた`]);
  // 左右で行数が違うので、消した側は 1 行だけにする
  return lines.map(([k,old,now],n)=>({k,was:old,me:mine?now:n?null:thing+'を消した',you:theirs?now:n?null:thing+'を消した',meNew:true,youNew:true,meGone:!mine,youGone:!theirs}));
 }
 if(c.unit==='schedule')return [{k:'',was:clashRule(was),me:clashRule(mine),you:clashRule(theirs),meNew:true,youNew:true}];
 if(c.unit==='setting'){let plain=x=>x===null||typeof x!=='object',f=x=>plain(x)?clashValue('',x):null;
  return [plain(mine)&&plain(theirs)?{k:'',was:f(was),me:f(mine),you:f(theirs),meNew:true,youNew:true}:{k:'',was:'',me:'変えた',you:'変えた',meNew:true,youNew:true}]}
 if(c.unit!=='content')return JOB_PLAIN.includes(c.unit)?[{...pick('',"",x=>clashValue(c.unit,x)),meNew:true,youNew:true}]:[{k:'',was:'',me:'変えた',you:'変えた',meNew:true,youNew:true}];
 let out=[],rest=[false,false];
 for(let k of Object.keys({...was,...mine,...theirs})){
  let a=!DRMerge.same(was?.[k],mine[k]),b=!DRMerge.same(was?.[k],theirs[k]);
  if(!a&&!b||CLASH_SKIP.includes(k))continue;
  if(!JOB_WORD[k]){rest=[rest[0]||a,rest[1]||b];continue}
  let show=JOB_PLAIN.includes(k),f=(x,on)=>show?clashValue(k,x?.[k]):on?'変えた':'元のまま';
  out.push({k:JOB_WORD[k],was:show?f(was):'',me:f(mine,a),you:f(theirs,b),meNew:a,youNew:b});
 }
 if(rest[0]||rest[1])out.push({k:'そのほかの設定',was:'',me:rest[0]?'変えた':'元のまま',you:rest[1]?'変えた':'元のまま',meNew:rest[0],youNew:rest[1]});
 return out;
}
function clashName(c){
 if(c.unit!=='setting')return [c.name||'（名前なし）',c.rule!=null?`自動実行「${c.rule}」`:c.unit==='gone'?'対象そのもの':c.unit==='content'?'':JOB_WORD[c.unit]];
 let f=SETTING_FIELDS.find(f=>f.parts.some(p=>p.key===c.name));
 return ['共通設定',f?.label||paths[c.name]?.[0]||'そのほかの設定'];
}
/* 同じ所を両方で直していたときに、どちらを残すかを聞く。答えは {食い違いの鍵: 'mine'|'theirs'}。「あとで決める」は null */
function askClashes(list){
 let dlg=$('#clash-dialog'),picks=Object.fromEntries(list.map(c=>[c.key,'mine'])),many=list.length>1;
 let side=(c,i,who)=>{let me=who==='mine';
  return `<td><label class="cl-pick"><input type="radio" name="clash-${i}" value="${who}" data-i="${i}" ${me?'checked':''}><span>${clashRows(c).filter(x=>(me?x.me:x.you)!=null).map(x=>{let on=me?x.meNew:x.youNew,gone=me?x.meGone:x.youGone;
   return `<span class="cl-v${on?' is-new':''}${gone?' is-gone':''}">${x.k&&!gone?`<small>${E(x.k)}</small>`:''}<b>${E(me?x.me:x.you)}</b></span>`}).join('')}</span></label></td>`};
 let all=who=>many?`<button type="button" class="cl-all" data-all="${who}">すべてこちら</button>`:'';
 $('#clash-body').innerHTML=`<table class="cl-table"><thead><tr><th>直した所</th><th>あなたの変更${all('mine')}</th><th>ほかの画面の変更${all('theirs')}</th></tr></thead><tbody>${list.map((c,i)=>{
  let [who,what]=clashName(c),was=clashRows(c).filter(x=>x.was);
  return `<tr><th scope="row"><b>${E(who)}</b>${what?`<span>${E(what)}</span>`:''}${was.length?`<small class="cl-was">${was.map(x=>`<span>元の${x.k?E(x.k):'内容'} ${E(x.was)}</span>`).join('')}</small>`:''}</th>${side(c,i,'mine')}${side(c,i,'theirs')}</tr>`}).join('')}</tbody></table>`;
 $('#clash-note').textContent=`${list.length} 件あります。残すほうを選んで「この内容で保存する」を押してください。ぶつかっていない変更は、両方ともそのまま残ります`;
 let paint=()=>dlg.querySelectorAll('.cl-all').forEach(b=>b.setAttribute('aria-pressed',String(Object.values(picks).every(v=>v===b.dataset.all))));
 $('#clash-body').onchange=e=>{picks[list[e.target.dataset.i].key]=e.target.value;paint()};
 dlg.querySelectorAll('.cl-all').forEach(b=>b.onclick=()=>{dlg.querySelectorAll(`input[value="${b.dataset.all}"]`).forEach(x=>{x.checked=true;picks[list[x.dataset.i].key]=x.value});paint()});
 paint();
 return new Promise(done=>{
  let end=v=>{dlg.close();done(v)};
  $('#clash-save').onclick=()=>end(picks);$('#clash-later').onclick=()=>end(null);
  dlg.oncancel=e=>{e.preventDefault();end(null)};
  dlg.showModal();$('#clash-save').focus();
 });
}
/* ほかの画面が保存した分を、開いたままの画面へ取り込む。まだ保存していない自分の変更は残す。
   自分の変更と重なっているときは何もしない（保存するときに、どちらを残すかを聞く） */
function catchUp(rev){
 let done=cfgTurn.then(async()=>{
  if(cfgBase.settings_revision===rev)return;
  let now=await readConfig(),m=DRMerge.merge(cfgBase,cfg,now);
  if(m.clashes.length)return;
  DRMerge.settle(cfg,m.value);cfgBase=now;
  if(!m.joined)return;
  render();fillSuggestions();showSettings();
  if(!saveTimer)saveState('ほかの画面の変更を取り込みました '+clockText(),'is-ok');
 });
 cfgTurn=done.catch(()=>{});return done;
}
/* 共通設定の欄を、いまの cfg の値にする。入力の途中の欄には触らない */
function showSettings(){
 if(document.activeElement?.closest('.settings-pane'))return;
 Object.keys(paths).forEach(k=>{let i=$('#'+k);if(i){i.value=cfg[k]||'';i._refreshPathControl?.()}});
 renderSettingFields();
}
/* 保存しているあいだに直した分を残したまま、cfg を next の中身にする */
function takeIn(sent,next){DRMerge.settle(cfg,DRMerge.merge(sent,cfg,next,DRMerge.MINE).value)}
async function init(){await loadConfig();$('#pathform').innerHTML=pathRowsHtml(k=>!PATH_HOME[k])+'<p class="pf-divider" id="pf-divider" hidden>いまは使っていない場所</p>';if($('#pathform-conn'))$('#pathform-conn').innerHTML=pathRowsHtml(k=>PATH_HOME[k]==='#pathform-conn');
// 参照ボタンは .pathpick で名指しする。data-k だけで拾うと、確認ボタンが先に居る4件で
// 参照の代わりに確認へ結びついてしまい、参照が何も起きなくなる。
Object.entries(paths).forEach(([k,a])=>{$('#'+k).onchange=e=>{cfg[k]=e.target.value;dirty();refreshMachinePaths()};document.querySelector(`.pathpick[data-k="${k}"]`).onclick=async()=>{let p=await browse(a[1],cfg[k],a[2],a[0]);if(p){cfg[k]=p;$('#'+k).value=p;$('#'+k)._refreshPathControl?.();dirty();refreshMachinePaths()}}});
renderSettingFields();Object.keys(paths).forEach(k=>enhancePathInput($('#'+k),paths[k][1]));let dllInput=$('#navigator-api-dll');if(dllInput){dllInput.value=cfg.navigator_api_dll===OLD_BUNDLED_DLL?'':cfg.navigator_api_dll||'';dllInput.oninput=()=>{cfg.navigator_api_dll=dllInput.value;dirty();
   let v=$('#api-readiness');if(v)v.className='api-readiness is-stale';};}let dllPick=$('#api-dll-pick');if(dllPick)dllPick.onclick=async()=>{let q=await browse('file',dllInput.value,paths.navigator_api_dll[2]);if(q){dllInput.value=q;cfg.navigator_api_dll=q;dirty();await testNavigatorApi()}};let dllCheck=$('#api-dll-check');if(dllCheck)dllCheck.onclick=()=>testNavigatorApi();if(!Array.isArray(cfg.navigator_api_search_roots))cfg.navigator_api_search_roots=DLL_DEFAULT_ROOTS.slice();renderDllRoots();loadDllRequirement();fillSuggestions();loadColumns();render();loadMachinePaths();loadFreshness();saveState('設定を読み込みました／変更は自動で保存されます（対象の編集だけは「設定を反映」で保存）','');$$('.pathcheck').forEach(b=>b.onclick=()=>checkConfiguredPath(b.dataset.k))}
['search','filter-schedule'].forEach(k=>$('#'+k).addEventListener(k==='search'?'input':'change',render));
$('#sort').onchange=()=>{sortDir=1;try{localStorage.setItem('datarelay-jobs-sort',$('#sort').value)}catch{}render()};
$('#job-tabs').onclick=e=>{let b=e.target.closest('[data-view]');if(b){jobView=b.dataset.view;render()}};
$('#jobs-body').addEventListener('click',e=>{let b=e.target.closest('[data-sec-act]');if(b){e.stopPropagation();secActs[b.dataset.secAct].go(secs[b.closest('tr').dataset.sec])}});
$('#fi-path').oninput=fixNote;$('#fi-save').onclick=()=>saveInputFix(false);$('#fi-run').onclick=()=>saveInputFix(true);
$$('#fi-close,#fi-cancel').forEach(b=>b.onclick=()=>$('#input-fix').close());
$('#fi-pick').onclick=async()=>{let folder=fixJobs[0]?.source==='folder',p=await browse(folder?'folder':'file',$('#fi-path').value,folder?undefined:[['すべてのファイル','*.*']]);if(p){$('#fi-path').value=p;fixNote()}};
try{let v=localStorage.getItem('datarelay-jobs-sort');if([...$('#sort').options].some(o=>o.value===v))$('#sort').value=v}catch{}
$$('.sortable').forEach(h=>h.onclick=()=>{$('#sort').value=h.dataset.sort;sortDir*=-1;render()});$('#add').onclick=()=>openEditor(null);groupDialogInit();$('#select-visible').onclick=()=>{closeJobPops();setAllSelected(true)};$('#clear-selection').onclick=()=>{setAllSelected(false)};if($('#export-selected'))$('#export-selected').onclick=()=>exportJobs($$('#jobs-body tr.selected').map(tr=>tr.dataset.id));
$('#filter-open').onclick=e=>toggleJobPop(e.currentTarget,$('#search'));
$('#search-open').onclick=()=>toggleJobPop($('#filter-open'),$('#search'));
$('#view-open').onclick=e=>toggleJobPop(e.currentTarget);
// 共通設定（読取マスタ・ファイル結合・Power Query）の道具の段も、対象ファイルと同じ小窓の仕組みで開け閉めする（2.10.0）
$$('.mbar [aria-controls]').forEach(b=>b.onclick=()=>toggleJobPop(b,$('#'+b.getAttribute('aria-controls'))?.querySelector('input')));
$$('.mbar .mio [role="menuitem"]').forEach(b=>b.addEventListener('click',()=>closeJobPops()));
$('#filter-reset').onclick=()=>{$('#search').value='';$('#filter-schedule').value='all';jobView='';$('#sort').value='state';$('#sort').onchange()};
document.addEventListener('mousedown',e=>{if(!e.target.closest('.jb-anchor'))closeJobPops()});
document.addEventListener('keydown',e=>{
 if(e.key==='Escape'&&$$('.jobbar .jb-pop').some(p=>!p.hidden)){closeJobPops();return}
 // Ctrl+F: 対象ファイルの画面では、一覧の検索を開く（WebView の「ページ内検索」の代わり）
 if((e.ctrlKey||e.metaKey)&&!e.shiftKey&&!e.altKey&&e.key.toLowerCase()==='f'&&document.body.dataset.pane==='jobs'&&!document.querySelector('dialog[open]')){
  e.preventDefault();let pop=$('#filter-pop');if(pop.hidden)toggleJobPop($('#filter-open'),$('#search'));else $('#search').focus();
  return;
 }
 // 共通設定の一覧でも Ctrl+F で検索を開く
 let mb=(e.ctrlKey||e.metaKey)&&!e.shiftKey&&!e.altKey&&e.key.toLowerCase()==='f'&&!document.querySelector('dialog[open]')
  &&document.querySelector(`#${CSS.escape(document.body.dataset.pane||'')} .mbar [data-search-btn]`);
 if(mb){e.preventDefault();let pop=$('#'+mb.getAttribute('aria-controls'));if(pop.hidden)toggleJobPop(mb,pop.querySelector('input'));else pop.querySelector('input')?.focus()}
});function resetProgressView(){let q=$('#queue-summary');if(q){q.hidden=true;q.innerHTML=''}let pr=$('#p-results');if(pr){pr.hidden=true;pr.innerHTML=''}let b=$('#p-parallel-lines');if(b){b.hidden=true;b.innerHTML=''}document.querySelector('.current-box')?.classList.remove('parallel-hidden');$('#p-steps')?.classList.remove('parallel-hidden');$('#p-count').textContent='全体 0 / 0';$('#p-percent').textContent='0%';$('#p-bar').style.width='0%';$('#p-job').textContent='準備中';$('#p-output').textContent='';}/* 実行ボタンを押してからの応え（2.202.0。案の比べ方は tests/ui-proposals/2026-12-run-response）。
   何も走っていないときに押したら、押した瞬間に押した行と右上を「開始中」にする（実際は約 40 ms で始まる。次の巡回の 1 秒後まで
   「待ち」や「待機中」のままだった）。押した応答のすぐあとに状態を取り直し、実際の実行が見えるまで 100 ms 間隔で取り直す。
   「前の実行が終わってから始まります」の知らせは、実際に待つときだけ出す。 */
let runPend=null;const RUN_PEND_MS=4000,RUN_BURST_MS=100,RUN_BURST_SLOW_MS=500,RUN_BURST_FAST_FOR_MS=3000,RUN_BURST_MAX_MS=60000;
/* 2.219.0: 「開始中」を外す上限（RUN_PEND_MS）は、サーバーがまだ受け付けた知らせを返していない間（押してから /api/run の応答が戻るまで）にだけ掛ける。
   受け付けた応答（acc）が戻ったあとは、サーバーの状態（run_pending＝受け付けたが実行中になる前）が続く間は上限なしで「開始中」を出し続ける。
   ワーカーの起動や設定読みが数秒以上かかっても、4 秒で「待機中」へ戻って、しばらくして処理中へ変わる、ということが起きない。 */
function runPendOn(){return !!(runPend&&!runPend.seen&&(runPend.acc||Date.now()-runPend.t<RUN_PEND_MS))}
function runPendRow(id){return runPendOn()&&runPend.ids.has(id)?{cls:'is-running',state:'開始中',detail:'実行を始めています',elapsed:0,percent:0}:null}
/* 「全件実行」ボタン自体で受け付けを見せる。押した直後は「開始中」（押せない・淡い色）、始まったら「完了 n/N」（完了の割合だけ濃く塗る）。終わったら元に戻す。 */
function paintRunBtn(s){let b=$('#run-all');if(!b)return;if(b.dataset.lbl==null)b.dataset.lbl=b.textContent;
 let mode='',p=0,t=b.dataset.lbl;
 if(runPendOn()&&!s.running){mode='busy';t='開始中'}
 else if(runPend&&runPend.seen&&s.running){let tot=(s.batch_job_ids||[]).length||runPend.ids.size,d=['completed','failed','stopped'].reduce((n,k)=>n+(s[`queue_${k}_ids`]||[]).length,0);mode='prog';p=Math.round(d/Math.max(1,tot)*100);t='完了 '+d+'/'+tot}
 b.disabled=mode==='busy';if(b.textContent!==t)b.textContent=t;b.classList.toggle('run-busy',mode==='busy');b.classList.toggle('run-prog',mode==='prog');b.style.setProperty('--run-p',p+'%')}
/* 押した後の表示は、待機 → 開始中 → 処理中 → 終わり の一方向にだけ進む（2.203.0。実機で、実行後の表示になったあと一瞬だけ前の表示へ戻って見えた）。
   戻る原因は、押す前や途中に出した状態の応答が、押したあとに遅れて届いて画面を上書きすることだった。進める・戻すのはこの 2 つだけ:
   (1) gateAdmit … 応答を受け入れるか。後に出した要求の応答がすでに反映済みなら捨てる（追い越された古い応答）。押す前に出した応答は、
       実際の実行が見えるまで捨てる（押した後の状態を語らない）。状態と実行キューの取得は、それぞれ別の通し番号で数える。
   (2) runPendSeen … 「開始中」の段を進める・外す唯一の場所。実際の実行（run_id が押す前と違う）が見えたら「処理中」の段へ進め、
       その実行が終わった応答、または上限（RUN_PEND_MS）の秒数で外す。外す以外の途中の戻しは無い。 */
const respGate={status:{sent:0,applied:0},queue:{sent:0,applied:0}};
function gateSend(kind){return{k:kind,seq:++respGate[kind].sent,at:Date.now()}}
function gateAdmit(g){let x=respGate[g.k];
 if(g.seq<x.applied)return false;
 if(runPend&&!runPend.seen&&g.at<(runPend.acc||runPend.t))return false;
 x.applied=g.seq;return true}
function runPendSeen(s){
 /* 画面を開き直した・予定で始まったなど、押していなくても、サーバーが受け付けた指令を持っているあいだは同じ「開始中」を出す */
 if(!runPend&&s.run_pending&&!s.running){runPend={t:Date.now(),acc:Date.now(),ids:new Set(s.run_pending_ids||[]),rid0:s.run_id,seen:false}}
 if(!runPend)return;
 if(!runPend.seen){
  if(Date.now()-runPend.t>=RUN_PEND_MS&&!(runPend.acc&&s.run_pending!==undefined))runPend=null;/* 上限は、サーバーが受付済みを返している間は掛けない */
  else if(s.run_id&&s.run_id!==runPend.rid0){if(s.running)runPend.seen=true;else runPend=null}
  else if(runPend.acc&&s.run_pending===false)runPend=null
 }else if(!s.running)runPend=null}
async function runBurstPoll(){let t0=Date.now();while(runPendOn()&&Date.now()-t0<RUN_BURST_MAX_MS){await new Promise(r=>setTimeout(r,Date.now()-t0<RUN_BURST_FAST_FOR_MS?RUN_BURST_MS:RUN_BURST_SLOW_MS));await poll()}}
async function runJobs(ids){
 resetProgressView();
 let was=latestStatus||{},idle=!was.running&&!Object.keys(rowQueue).length;
 if(idle){runPend={t:Date.now(),ids:new Set(ids||(cfg.jobs||[]).filter(j=>j.enabled!==false).map(j=>j.id)),rid0:was.run_id,seen:false};paintRuntimeChip(was);paintRunBtn(was);paintRowProgress();loadCommandQueue()}
 let r,d;
 try{r=await fetch('/api/run',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({job_ids:ids,parallel_lines:Math.max(1,Math.min(24,Number(cfg?.settings?.api_parallel_lines)||12))})});d=await r.json()}
 catch(e){runPend=null;paintRuntimeChip(was);paintRunBtn(was);paintRowProgress();toast('実行を頼めませんでした');return}
 if(!r.ok){runPend=null;paintRuntimeChip(was);paintRunBtn(was);paintRowProgress();toast(d.error);return}
 if(runPend&&idle&&!d.joined)runPend.acc=Date.now();/* 受け付けた。ここから先は、サーバーの run_pending が「開始中」の根拠 */
 if(d.joined||!idle||d.position>1)toast(d.joined?`実行中の処理に加えて、空いているラインですぐ実行します（${(d.job_names||[]).slice(0,3).join('・')}）`:`実行キュー ${d.position}番へ追加しました（前の実行が終わってから始まります）`);
 await Promise.all([poll(),loadCommandQueue()]);
 runBurstPoll()}
$('#run-all').onclick=()=>runJobs(null);$('#run-selected').onclick=()=>{let ids=$$('#jobs-body tr.selected').map(tr=>tr.dataset.id);if(ids.length)runJobs(ids)};/* 保存ボタンの代わりに、値が変わったところで保存する。数値欄は打っている途中に
   何度も飛ばさないよう、まとめて少し待ってから送る（scheduleSave）。 */
$('#validate').onclick=async()=>{showWaiting('実行前診断中','実際の設定値と配置を統合して確認しています...','engine');try{let r=await fetch('/api/validate',{method:'POST'}),d=await r.json();if(!r.ok)throw Error(d.error||'診断に失敗しました');renderDiagnostics(d);let dlg=$('#diagnostic-dialog');if(dlg&&!dlg.open)dlg.showModal()}catch(e){toast(e.message)}finally{hideWaiting()}};function renderDiagnostics(d){paintDiagChip(d);$('#check-scope').textContent=d.search_scope||'';let state=$('#diagnostic-state');state.textContent=d.summary||'';state.className='diag-state '+(d.ok?'is-ok':'is-ng');let c=d.counts||{};$('#diagnostic-counts').innerHTML=`<span class="dc-ok">正常 ${c.ok||0}</span><span class="dc-warn">注意 ${c.warning||0}</span><span class="dc-ng">要修正 ${c.error||0}</span>`;let groups={};(d.checks||[]).forEach((x,i)=>(groups[x.group]||(groups[x.group]=[])).push({...x,_i:i}));$('#checks').innerHTML=Object.entries(groups).map(([g,items])=>`<section class="diag-group"><h3>${E(g)}<small>${items.length}項目</small></h3>${items.map(x=>`<div class="diag-row ${E(x.level)}"><i>${x.level==='ok'?'OK':x.level==='warning'?'注意':'要修正'}</i><div><b>${E(x.label)}</b><span>${E(x.detail)}</span></div>${x.candidates?.length?`<button class="fix secondary" data-i="${x._i}">候補 ${x.candidates.length}件</button>`:''}${x.item==='login'&&x.level!=='ok'?'<button class="login-go secondary" type="button">接続情報を開く</button>':''}</div>`).join('')}</section>`).join('');$$('#checks .fix').forEach(b=>b.onclick=()=>showPathResult(d.checks[Number(b.dataset.i)]));$$('#checks .login-go').forEach(b=>b.onclick=()=>{$('#diagnostic-dialog')?.close();openLoginDialog(false)})}if($('#diagnostic-close'))$('#diagnostic-close').onclick=()=>$('#diagnostic-dialog').close();if($('#diagnostic-close-foot'))$('#diagnostic-close-foot').onclick=()=>$('#diagnostic-dialog').close();let commandQueueOpen=false;async function loadCommandQueue(){let g=gateSend('queue');try{let d=await fetch('/api/execution-queue',{cache:'no-store'}).then(r=>r.json()),list=$('#cq-list'),summary=$('#cq-summary');if(!gateAdmit(g))return;applyRowQueueProgress(d);if(!list||!summary)return;
 let st=latestStatus||{},running=!!st.running;
 // 実行中バッチの対象(job)単位の実状態。バッジ件数を実進捗に連動させる。
 let jobDone=running?(st.queue_completed_ids||[]).length:0,jobFail=running?(st.queue_failed_ids||[]).length:0;
 let jobRun=running?(st.execution_mode==='parallel'?(st.queue_running_ids||[]).length:(st.current_job_id?1:0)):0;
 let batchLen=running?((st.batch_job_ids||[]).length):0;
 let jobStop=running?(st.queue_stopped_ids||[]).length:0;
 let batchFinished=jobDone+jobFail+jobStop,batchWait=Math.max(0,batchLen-batchFinished-jobRun),batchPct=batchLen?Math.round(batchFinished/batchLen*100):0;
 // 実行待ちキュー（未開始の実行指令）に含まれる対象数。
 let queuedJobs=d.items.filter(x=>x.state==='waiting').reduce((s,x)=>s+(x.count||1),0);
 /* 実行キュー全体（実行中バッチ＋待機予約すべて）の進捗。個別キューの進捗バーと同じデータバー表現で全体像を示す。 */
 /* 押した直後で、実際の状態がまだ届いていない間は、実行キューの欄を「開始中 N件」にする（「待機 0件・全体 0/0」の古い表示や、欄の出入りで表が動くのを防ぐ。待機の予約がすでにあれば、その数をそのまま出す。件数は押した対象の数だけで、作り物の進み具合は出さない） */
 let pendN=!running&&runPendOn()&&!d.items.some(x=>x.state==='waiting')?runPend.ids.size:0;
 let overallTotal=batchLen+queuedJobs+pendN,overallDone=batchFinished,overallRun=jobRun,anyQueue=running||d.items.length>0||pendN>0;
 let {donePct,runPct,pct:overallPct}=overallShare(st,overallTotal,overallDone,overallRun);
 let cqBox=$('#command-queue');if(cqBox)cqBox.hidden=!anyQueue;let cs=$('#cq-stop');if(cs){cs.hidden=!running&&!d.items.length;cs.disabled=stopping.size>0&&busyIds().every(id=>stopping.has(id))}let qo=$('#cq-overall');if(qo){qo.hidden=!anyQueue;$('#cq-progress-label').textContent=`全体 ${overallDone} / ${overallTotal} ${jobStop?'済み':'完了'}`+(overallRun?` ・ 実行中 ${overallRun}`:'');$('#cq-progress-percent').textContent=overallPct+'%';$('#cq-progress-bar').style.width=donePct.toFixed(1)+'%';let rb=$('#cq-progress-run');if(rb){rb.style.width=runPct.toFixed(1)+'%';rb.hidden=runPct<=0}let qt=qo.querySelector('.cq-progress-track');if(qt)qt.title=`完了 ${overallDone} / 実行中 ${overallRun} / 待機 ${Math.max(0,overallTotal-overallDone-overallRun)} / 全体 ${overallTotal}`;}
 let totalWait=batchWait+queuedJobs;
 let isSched=x=>String(x.trigger||'').startsWith('schedule');
 let schedJobs=d.items.filter(isSched).reduce((s,x)=>s+(x.count||1),0),manualJobs=d.items.filter(x=>!isSched(x)).reduce((s,x)=>s+(x.count||1),0);
 if(pendN){summary.innerHTML=`<span class="cq-badge cq-run">開始中 ${pendN}件</span>`}
 else if(!running&&!d.items.length){summary.innerHTML='<span class="cq-badge cq-idle">待機なし</span>';}
 else{summary.innerHTML=
  `<span class="cq-badge cq-run">処理中 ${jobRun}件</span>`+
  `<span class="cq-badge cq-done">完了 ${jobDone}件</span>`+
  (jobFail?`<span class="cq-badge cq-fail">失敗 ${jobFail}件</span>`:'')+
  (jobStop?`<span class="cq-badge cq-idle">止めた ${jobStop}件</span>`:'')+
  `<span class="cq-badge cq-wait">待機 ${totalWait}件</span>`+
  `<span class="cq-badge cq-sep" aria-hidden="true"></span>`+
  `<span class="cq-badge cq-auto">定期 ${schedJobs}件</span>`+
  `<span class="cq-badge cq-manual">即実行 ${manualJobs}件</span>`;}
 list.innerHTML=d.items.length?d.items.map(x=>{
  let stateInfo=x.state==='running'?(running?`処理中 ${jobRun} / 完了 ${jobDone}${jobFail?' / 失敗 '+jobFail:''} / 待機 ${batchWait}`:'処理中'):`${x.position}番目に実行予定`;
  return `<div class="cq-row ${x.state}"><span class="cq-pos">${x.state==='running'?'実行中':x.position+'番'}</span><div class="cq-main"><b>${E((x.job_names||[]).join(' / '))}</b><small>${x.state==='running'?E(stateInfo):('登録 '+E(x.enqueued_at||'')+' / '+(x.count||0)+'対象')}</small></div><span class="cq-mode">${x.parallel_lines>1?x.parallel_lines+'ライン':'1ライン'}</span><div class="cq-actions">${x.state==='waiting'?`<button class="secondary cq-up" data-id="${E(x.id)}">上へ</button><button class="secondary cq-down" data-id="${E(x.id)}">下へ</button><button class="danger cq-delete" data-id="${E(x.id)}">解除</button>`:'<span>処理中は変更不可</span>'}</div></div>`}).join(''):'<div class="cq-empty">実行待ちのキューはありません</div>';list.hidden=!commandQueueOpen;$$('.cq-up,.cq-down').forEach(b=>b.onclick=async()=>{await fetch(`/api/execution-queue/${b.dataset.id}/move`,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({direction:b.classList.contains('cq-up')?'up':'down'})});loadCommandQueue()});$$('.cq-delete').forEach(b=>b.onclick=async()=>{let r=await fetch(`/api/execution-queue/${b.dataset.id}`,{method:'DELETE'});if(r.ok)toast('実行キューから解除しました');loadCommandQueue()})}catch{}}{const cqToggle=$('#cq-toggle');if(cqToggle)cqToggle.onclick=()=>{commandQueueOpen=!commandQueueOpen;cqToggle.textContent=commandQueueOpen?'閉じる':'一覧';loadCommandQueue()};}
/* ログの大きさと、いま読んでいる範囲を出す。全文を読まなくなったので、
   「これで全部なのか」が分からないままにしない。 */
function renderLogSize(d){
 let el=$('#log-size');if(!el)return;
 let older=(d.older||[]),n=older.length;
 el.textContent=`${d.size_mb??0}MB`+(d.clipped?`（末尾${d.window_mb}MBを表示）`:'（全体を表示）')
  +(n?` / 前のログ ${n}本`:'');
 el.title=(d.clipped?`ログ全体は${d.size_mb}MBあり、画面には末尾${d.window_mb}MBぶんを読み込んでいます。`
   :`ログ全体（${d.size_mb}MB）を読み込んでいます。`)
  +(n?`\n前のログ: ${older.map(x=>x.name+' '+x.mb+'MB').join(' / ')}`:'');
 el.className='log-size'+(d.clipped?' is-clipped':'');
}
if($('#rotate-log'))$('#rotate-log').onclick=async()=>{
 if(!confirm('いまのログを区切り、新しいログを始めますか？\n（これまでのぶんは app.1.log として残ります）'))return;
 let r=await fetch('/api/log/rotate',{method:'POST'}),d=await r.json().catch(()=>({}));
 if(!r.ok)return toast(d.error||'区切れませんでした');
 toast(d.rotated?`ログを区切りました（${d.size_mb}MB）`:'区切るほど溜まっていません');
 await loadLog();
};/* コピーするログから「省略の印」を取り除く。
   ログには「｜ LOG_DEDUP 同じ内容を14行省略（28.2秒間・これが最後の1行）」が付くことがある。
   これは画面で読むための注記で、貼り付け先では邪魔にしかならない。
   行そのものは残す（何が起きたかは消さない）。消すのは印だけ。 */
function stripLogNoise(text){
 return String(text||'').split(/\r?\n/)
  .map(x=>x.replace(/\s*｜\s*LOG_DEDUP [^\n]*$/,''))
  .join('\n');
}
function textToClipboard(text,msg){text=stripLogNoise(text);if(!text?.trim())return toast('コピー対象のログがありません');toClipboard(text).then(ok=>toast(ok?msg:'クリップボードへコピーできませんでした'))}
let lastRunning=false,activeRunId='',activeExecutionMode='serial';
/* 画面を開いた最初の1回。ページを開いた時点ですでに走っていた実行だけ、進捗を畳んだ
   状態から始める（自分で押した実行まで畳むと、終わったときの結果が出てこない）。 */
/* 実際に流れる順番と同じ並びにする。ここが実行順とずれていると、進捗が
   「ファイル生成・安定確認」から「抽出画面を閉じる」へ戻ったように見える。 */
/* 全体の割合（実行キューの帯と進捗の窓で同じ数字にする）。完了件数だけで測ると、重い対象を6本並列で処理している最中はずっと0%のままになり、
   動いていることが伝わらない。実行中の各ラインの進捗を持ち分として足し、連続して動くようにする。 */
function overallShare(st,total,done,run){
 let part=(st.parallel_lines||[]).filter(l=>l.job&&l.percent>0&&l.percent<100).reduce((a,l)=>a+Math.min(1,l.percent/100),0);
 if(!part&&run)part=run*0.05;
 part=Math.min(part,Math.max(0,total-done));
 let donePct=total?done/total*100:0,runPct=total?part/total*100:0;
 return {donePct,runPct,pct:Math.min(100,Math.round(donePct+runPct))};
}
const stepOrder=['prepare','launch','connect','ready','open','save','wait','close','export','publish','complete'];function showProgress(){let d=$('#progress-dialog');if(!d.open)d.showModal()}
/* 終わった対象の結果をその場で出す。ログを開かないと件数も所要も分からない、という状態にしない。
   ライン表示が無いとき（ラインへ入る前）は、ここが唯一の途中経過になる。 */
function renderRunResults(list){
 let box=$('#p-results');if(!box)return;
 if(!list.length){box.hidden=true;box.innerHTML='';return}
 let ok=list.filter(x=>x.status!=='failed').length,ng=list.length-ok;
 box.hidden=false;
 box.innerHTML=`<div class="pres-head"><b>できあがったファイル ${ok}件</b>${ng?`<span class="pres-ng">失敗 ${ng}件</span>`:''}</div>`+
  list.map(x=>`<div class="pres-row ${x.status==='failed'?'is-error':'is-ok'}"><i>${x.status==='failed'?'×':'✓'}</i><b title="${E(x.job||'')}">${E(x.job||'')}</b><span>${E(x.detail||'')}</span>${x.target&&!x.variants?`<small title="${E(x.target)}">${E(String(x.target).split(/[\\/]/).pop())}</small>`:''}</div>`
   // 値ごとに分けて出した対象は、値ごとのファイルと成否を下に並べる（どの値が失敗したかを探させない）
   +(x.variants?`<ul class="pres-vars">${x.variants.map(v=>`<li class="${v.ok?'is-ok':'is-error'}"><i>${v.ok?'✓':'×'}</i><b>${E(v.value)}</b><span title="${E(v.target||v.error||'')}">${E(v.ok?String(v.target).split(/[\\/]/).pop()+` · ${Number(v.rows||0).toLocaleString()}件`+(v.checked===false?'（絞れたかは確かめられません）':''):v.error)}</span></li>`).join('')}</ul>`:'')).join('');
}
/* ラインの札。中身（時間・割合）は毎秒変わるので、対象と状態が同じ間は部品を作り直さず文字だけ替える
   （作り直すと、押している途中の「止める」が消えて、押したことにならない）。返すのは、いつもより長い対象の名前。 */
function paintLanes(box,lanes){
 let slow=[];
 while(box.children.length>lanes.length)box.lastChild.remove();
 lanes.forEach((x,i)=>{
  let raw=String(x.state||'待機'),cls=!x.job||raw.includes('待機')||raw.includes('終了')?'is-wait':jobStateClass(raw),busy=cls==='is-running'&&!!x.job_id;
  let v=busy?liveView(x.job_id,{...x,cls,state:raw}):cls==='is-stopped'?{...x,state:ROW_STOPPED.state,detail:ROW_STOPPED.detail}:{...x,state:raw},vs=x.variants&&x.variants.length?x.variants:null,sig=[x.line,x.job_id||'',cls,!!vs].join('|'),el=box.children[i];
  if(!el||el.dataset.sig!==sig){
   let n=document.createElement('article');n.dataset.sig=sig;n.className='pline '+cls;
   n.innerHTML=`<header><b>${E(x.line)}</b><span></span>${busy?STOP_BTN('stop-one','止める',`data-jobid="${E(x.job_id)}"`):''}</header><strong title="${E(x.job||'')}">${E(x.job||'予約待ち')}</strong><div class="${vs?'lane-vars':'lane-progress'}">${vs?'':'<i></i>'}</div><footer><small></small><time></time></footer>`;
   el?el.replaceWith(n):box.append(n);el=n}
  el.classList.toggle('is-slow',!!v.slow);if(v.slow)slow.push(x.job);
  el.querySelector('header span').textContent=v.state;let sm=el.querySelector('footer small');sm.textContent=sm.title=v.detail||'';el.querySelector('time').textContent=liveTime(x.elapsed);
  let sb=el.querySelector('.stop-one');if(sb)sb.disabled=stopping.has(x.job_id);
  if(vs)el.querySelector('.lane-vars').innerHTML=variantSegHtml(vs);else el.querySelector('.lane-progress i').style.width=Math.max(0,Math.min(100,Number(x.percent||0)))+'%';
 });
 return slow;
}
function laneColumns(n){return n<=4?n:n<=12?4:6}function updateProgress(s){if(activeRunId&&s.run_id!==activeRunId)return;let isParallel=(s.execution_mode==='parallel');$('#progress-dialog .progress-modal').classList.toggle('serial-mode',!isParallel);$('#progress-dialog .progress-modal').classList.toggle('parallel-mode',isParallel);let overall=s.total_jobs?Math.round(((Math.max(0,s.current_index-1)+(s.step_percent||0)/100)/s.total_jobs)*100):(s.step_percent||0);if(s.step==='complete'||s.step==='error')overall=100;$('#p-title').textContent=s.step_label||'処理中';$('#p-count').textContent=`全体 ${s.completed_jobs||0} / ${s.total_jobs||0}`;$('#p-percent').textContent=overall+'%';$('#p-bar').style.width=overall+'%';$('#p-job').textContent=s.current_job_name||'準備中';let j=cfg?.jobs?.find(x=>x.id===s.current_job_id),fmt=s.output_format||j?.output_format,file=s.output_file||j?.output_file,target=s.output_target||(j?`${j.output_folder||cfg.default_output_folder}\\${file}`:'');$('#p-output').textContent=fmt?`${formatName(fmt)} → ${target}`:'';let liveElapsed=s.started_at?Math.max(Number(s.elapsed_seconds)||0,Math.floor((Date.now()-new Date(s.started_at).getTime())/1000)):(s.elapsed_seconds||0);$('#p-elapsed').textContent='経過時間 '+liveTime(liveElapsed);$('#p-activity span').textContent=[s.activity_detail,s.activity_value].filter(Boolean).join(' / ')||'処理を継続しています';$('#p-engine').textContent=`Navigator API 並列 ${s.requested_lines||1}ライン`+' / '+(s.running?'処理中':'終了');let box=document.querySelector('#p-parallel-lines');if(!box){box=document.createElement('div');box.id='p-parallel-lines';box.className='parallel-lines fixed-lanes';document.querySelector('.current-box')?.after(box)}let pls=(s.parallel_lines||[]).slice().sort((a,b)=>Number(String(a.line).match(/\d+/)?.[0]||0)-Number(String(b.line).match(/\d+/)?.[0]||0));let total=Number(s.queue_total||0),waiting=Number(s.queue_waiting||0),active=Number(s.queue_active||0),completed=Number(s.queue_completed||0),lineCount=Number(s.parallel_max_lines||pls.length||0),parallel=(s.execution_mode==='parallel'&&s.run_id===activeRunId);if(lineCount)box.style.setProperty('--lane-cols',laneColumns(lineCount));let queue=$('#queue-summary');if(queue){queue.hidden=!parallel;
 /* 数値だけでは全体のどこまで進んだか掴みにくいため、実行キュー一覧の帯へデータバーを併記する。 */
 let stopped=(s.queue_stopped_ids||[]).length,qPct=overallShare(s,total,completed+stopped,active).pct;
 queue.innerHTML=parallel?`<div><small>予約総数</small><strong>${total}</strong></div><div class="queue-arrow">→</div><div class="q-active"><small>実行中</small><strong>${active}</strong><span>${lineCount}ライン</span></div><div class="q-wait"><small>待機</small><strong>${waiting}</strong></div><div class="q-done"><small>完了</small><strong>${completed}</strong>${stopped?`<span>止めた ${stopped}</span>`:''}</div><div class="q-overall" title="完了 ${completed} / 実行中 ${active} / 待機 ${waiting} / 全体 ${total}"><small>実行キュー全体 ${completed} / ${total} 完了${active?`（実行中 ${active}）`:''}</small><b>${qPct}%</b><div class="q-overall-track"><i style="width:${qPct}%"></i></div></div>`:'';}document.querySelector('.current-box')?.classList.toggle('parallel-hidden',parallel);$('#p-steps')?.classList.toggle('parallel-hidden',parallel);box.hidden=!parallel;$('#progress-dialog .overall').hidden=parallel;if(parallel){let byLine=new Map(pls.map(x=>[x.line,x]));let stable=[];for(let n=1;n<=lineCount;n++)stable.push(byLine.get(`ライン ${n}`)||{line:`ライン ${n}`,job:'',state:'待機',percent:0,detail:'次の予約を待機',elapsed:0});let slow=paintLanes(box,stable);$('#p-slow').hidden=!slow.length;$('#p-slow-names').textContent=slow.map(n=>`「${n}」`).join('');}else{box.innerHTML='';$('#p-slow').hidden=true}let current=stepOrder.indexOf(s.step);$$('#p-steps li').forEach(li=>{let i=stepOrder.indexOf(li.dataset.step);li.className=s.step==='error'&&i===Math.max(0,current)?'error':i<current?'done':i===current?'active':''});let failed=s.step==='error',cancelled=s.step==='cancelled',done=s.step==='complete'||cancelled;$('#p-state').textContent=failed?'失敗':cancelled?'中断済み':done?'完了':'実行中';$('#p-state').classList.toggle('running',!failed&&!done);$('#p-activity i').style.display=(failed||done)?'none':'block';$('#p-state').style.background=failed?'#fff0ee':cancelled?'#f3eee0':done?'#e5f5ef':'#e6f4f6';renderRunResults(s.job_results||[]);$('#p-error').hidden=!failed;if(failed){let errs=s.job_errors||[];$('#p-error').innerHTML=errs.length?`<div class="perr-head">失敗した対象 ${errs.length}件</div>`+errs.map(x=>`<div class="perr-item"><b>${E(x.job||'対象')}</b><span>${E(x.error||'')}</span></div>`).join('')+`<div class="perr-foot">詳しい経過は「ログ・診断」で確認できます。</div>`:E(s.error_detail||s.last_result||'処理を完了できませんでした')}else $('#p-error').textContent='';$('#p-stop').hidden=!s.running;$('#p-background').hidden=failed||done;$('#p-close').hidden=!(failed||done);/* 終わっても進捗の窓は開かない（1.99.0）。成否は一覧の各行と上の状態に出ているので、毎回窓で遮らない。見たいときは上の状態を押す */}$('#p-background').onclick=()=>{$('#progress-dialog').close();toast('上部の処理インジケータから進捗を再表示できます')};$('#p-close').onclick=()=>{$('#progress-dialog').close();resetProgressView()};/* 実行中でなくても開けるようにする。終わった実行の結果を見る手段がこれしかない。 */
async function openProgressModal(){try{let s=await fetch('/api/status',{cache:'no-store'}).then(r=>r.json());if(s.run_id){activeRunId=s.run_id;activeExecutionMode=s.execution_mode||'serial';updateProgress(s);showProgress()}}catch{toast('進捗情報を取得できませんでした')}}$('.runtime').onclick=openProgressModal;/* 右上の実行状態の札。押した直後（runPend）は、実際の状態が見えるまで「開始中」と出す。最終完了の時刻は「前回 12/18 03:05」の形（2026-12-18T03:05:31 のまま出していた）。 */
function lastDoneLabel(t){let m=String(t||'').match(/^\d{4}-(\d\d)-(\d\d)[T ](\d\d:\d\d)/);return m?`前回 ${Number(m[1])}/${Number(m[2])} ${m[3]}`:(t||'')}
function paintRuntimeChip(s){let go=!s.running&&runPendOn();$('#st').textContent=s.running?'処理中':go?'開始中':s.step==='cancelled'?'中断済み':'待機中';$('#sub').textContent=s.running?s.step_label:go?'実行を始めています':(schedPause&&schedPause.paused?'手動の実行だけ':(lastDoneLabel(s.last_finished_at)||'実行待ち'));$('#dot').style.background=s.running||go?'#f0b429':'#94a9b5';$('.runtime').classList.toggle('processing',s.running)}
async function poll(){if(appExiting)return;let g=gateSend('status');try{let s=await fetch('/api/status',{cache:'no-store'}).then(r=>r.json());statusFailCount=0;hideServerLost();if(!gateAdmit(g))return;latestStatus=s;lastRunning=s.running;runPendSeen(s);/* activeRunId を空のときにしか入れ替えていなかったため、1回目の実行が終わっても
    その run_id を握ったままになり、2回目以降は進捗が1回目の最終状態で止まっていた。
    新しい実行を見たら必ず張り替える。 */
 if(s.running&&s.run_id&&s.run_id!==activeRunId){activeRunId=s.run_id;activeExecutionMode=s.execution_mode||'serial'}if(!$('#st'))return;paintRuntimeChip(s);paintRunBtn(s);updateSelCount();loadCommandQueue();applyRowLiveProgress(s);if(activeRunId&&s.run_id===activeRunId&&(s.running||s.step==='complete'||s.step==='error'||s.step==='cancelled'))updateProgress(s)}catch{if(!$('#st'))return;$('#st').textContent='接続エラー';statusFailCount++;if(statusFailCount>=3)showServerLost()}}

/* ==== SymNaviA.dll の探索 ==================================================
   別のPCで環境を作るとき、いちばん詰まるのがこのDLL。必要な条件（bit数）、探す範囲、
   見つからないときの手動指定を、この順番で1か所にまとめる。 */
const DLL_DEFAULT_ROOTS=['C:\\NAVIAP','.\\Config\\NAVIAP','.\\NAVIAP'];
/* 2.236 まで同梱していた DLL の場所。前の既定として設定に残っているだけで、利用者の指定ではないので、手動の指定の欄には出さない（空＝自動で選ぶ） */
const OLD_BUNDLED_DLL='.\\Config\\NAVIAP\\debugdllVC14x64\\SymNaviA.dll';
function dllRoots(){let v=cfg&&cfg.navigator_api_search_roots;return Array.isArray(v)?v:[]}
function setDllRoots(list){if(cfg)cfg.navigator_api_search_roots=list;renderDllRoots()}
/* ==== Navigator API が使えるか ==============================================
   これまでは「必要なDLL」「探す範囲」「手動で指定」「DLL診断」の4か所が、
   それぞれ別の言い方で状態を出していた。同じ画面に「そろっています」と
   「不足しています」が並び、どちらが本当なのか読み取れなかった。
   判定はサーバーの api_readiness ひとつが行い、ここはその結果を出すだけ。 */
const AR_MARK={ok:['OK','is-ok'],ng:['要対応','is-ng'],warn:['注意','is-warn'],unknown:['未確認','is-unknown']};
function renderApiReadiness(r,note){
 let box=$('#api-readiness');if(!box)return;
 if(!r){box.className='api-readiness';box.textContent='確認中';return}
 box.className='api-readiness '+(r.ok?'is-ok':'is-ng');
 let items=r.items||[];
 box.innerHTML=`<div class="ar-verdict"><i>${r.ok?'使えます':'使えません'}</i>`
  +`<div><b>${E(r.headline||'')}</b><span>${E(r.detail||'')}</span></div>`
  +`<em>${r.ready}/${r.total} 項目</em></div>`
  +`<div class="ar-items">${items.map(x=>{
     let [word,tone]=AR_MARK[x.state]||AR_MARK.unknown;
     return `<div class="ar-item ${tone}"><i>${word}</i><div><b>${E(x.label)}</b>`
      +`<span>${E(x.have||'—')}</span><small>要件: ${E(x.need||'')}</small>`
      +(x.fix?`<small class="ar-fixnote">対処: ${E(x.fix)}</small>`:'')+`</div></div>`}).join('')}</div>`
  +(note?`<p class="ri-note">${E(note)}</p>`:'');
 // 足りないときだけ、直し方を開いておく。そろっているのに開くと、何が問題なのか紛れる。
 let fix=$('#api-fix');if(fix)fix.open=!r.ok;
 let det=$('#api-detail');if(det&&r.ok)det.open=false;
 apiReadinessLast=r;paintSettingsStatus();
}
function renderDllRequirement(req,extra){
 let box=$('#dll-requirement');if(!box)return;
 if(!req||!req.required_bits){box.textContent='必要なDLLの条件を取得できませんでした。';return}
 let miss=req.runtime_missing||[],folders=(req.folders||[]);
 box.innerHTML=`<div class="dll-req-main"><b>${req.required_bits}bit版 ${E(req.file_name)}</b><span>${E(req.reason||'')}</span></div>`+
  `<div class="dll-req-grid">`+
  `<div><small>そのまま使えるフォルダー</small><b>${E((req.preferred_folders||[]).join(' / ')||'—')}</b></div>`+
  `<div><small>bit数が合わないフォルダー</small><b class="dim">${E((req.rejected_folders||[]).join(' / ')||'—')}</b></div>`+
  `<div><small>Visual C++ ランタイム（${req.required_bits}bit）</small><b class="${miss.length?'ng':'ok'}">${miss.length?'不足: '+E(miss.join(', ')):'揃っています'}</b></div>`+
  `<div><small>いま探している範囲</small><b>${E((req.search_roots||[]).join('  /  ')||'—')}</b></div>`+
  `</div>`+
  (folders.length?`<div class="dll-req-folders">${folders.map(f=>`<span class="${f.bits===req.required_bits?'fits':'unfits'}" title="${E(f.vc||'')}">${E(f.folder)}<em>${E(f.label)}</em></span>`).join('')}</div>`:'')+
  (extra?`<p class="hint">${E(extra)}</p>`:'');
}
async function loadDllRequirement(){
 try{let d=await fetch('/api/navigator-api/requirement',{cache:'no-store'}).then(r=>r.json());
  renderDllRequirement(d.requirement);
  if($('#dll-depth')&&d.depth)$('#dll-depth').value=String(d.depth);
  if(cfg&&!Array.isArray(cfg.navigator_api_search_roots))cfg.navigator_api_search_roots=DLL_DEFAULT_ROOTS.slice();
  renderDllRoots();
 }catch{}
}
function renderDllRoots(){
 let box=$('#dll-roots');if(!box)return;
 let roots=dllRoots();
 box.innerHTML=roots.length?roots.map((r,i)=>`<div class="dll-root"><span class="dll-root-no">${i+1}</span><input class="dll-root-input" data-i="${i}" value="${E(r)}" placeholder="例: C:\\NAVIAP"><div class="dll-root-btns"><button type="button" class="secondary dll-root-up" data-i="${i}"${i?'':' disabled'}>上へ</button><button type="button" class="secondary dll-root-pick" data-i="${i}">参照</button><button type="button" class="secondary danger-lite dll-root-del" data-i="${i}">削除</button></div></div>`).join(''):'<div class="dll-root-empty">検索するフォルダーがありません。「フォルダーを追加」で指定してください。</div>';
 $$('.dll-root-input').forEach(x=>x.onchange=()=>{let l=dllRoots().slice();l[Number(x.dataset.i)]=x.value.trim();setDllRoots(l);saveDllRoots()});
 $$('.dll-root-up').forEach(b=>b.onclick=()=>{let i=Number(b.dataset.i),l=dllRoots().slice();if(i<1)return;[l[i-1],l[i]]=[l[i],l[i-1]];setDllRoots(l);saveDllRoots('探す順番を変更しました')});
 $$('.dll-root-del').forEach(b=>b.onclick=()=>{let l=dllRoots().slice();l.splice(Number(b.dataset.i),1);setDllRoots(l);saveDllRoots('検索するフォルダーを削除しました')});
 $$('.dll-root-pick').forEach(b=>b.onclick=async()=>{let q=await browse('folder',dllRoots()[Number(b.dataset.i)]||'');if(!q)return;let l=dllRoots().slice();l[Number(b.dataset.i)]=q;setDllRoots(l);saveDllRoots('検索するフォルダーを変更しました')});
}
async function saveDllRoots(msg){
 try{
  let r=await fetch('/api/navigator-api/search-roots',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({roots:dllRoots().filter(Boolean),depth:Number($('#dll-depth')?.value||3)})});
  let d=await r.json();
  if(r.ok){if(cfg)cfg.navigator_api_search_roots=d.roots;renderDllRoots();if(msg)toast(msg);await loadDllRequirement()}
  else toast(d.error||'検索範囲を保存できませんでした');
 }catch{toast('検索範囲を保存できませんでした')}
}
function dllFoundHtml(d){
 let found=d.found||[],scanned=d.roots||[];
 let head=`<div class="dll-found-head"><b>見つかったDLL ${found.length}件</b><span>そのまま使える ${(d.usable||[]).length}件 / 探した深さ ${d.max_depth}階層 / ${Number(d.elapsed||0).toFixed(1)}秒</span></div>`;
 let roots=`<div class="dll-scan-roots">${scanned.map(x=>`<span class="${x.exists?(x.files?'hit':'none'):'missing'}">${E(x.root)}<em>${x.error?E(x.error):x.exists?(x.files?x.files+'件':'0件'):'フォルダーがありません'}</em></span>`).join('')}</div>`;
 if(!found.length)return head+roots+'<p class="dll-found-empty">この範囲にSymNaviA.dllはありませんでした。フォルダーを追加するか、深さを増やして再検索してください。見つからない場合は下の「手動で指定」からファイルを直接選べます。</p>';
 return head+roots+found.map(x=>`<div class="dll-hit ${x.usable?'is-ok':'is-ng'}"><i>${x.usable?'使える':'使えない'}</i><div class="dll-hit-main"><code title="${E(x.path)}">${E(x.path)}</code><span>${E(x.reason)}</span><small>${E(x.label||x.folder||'')}${x.siblings>0?` / 同じフォルダーに依存DLL ${x.siblings}件`:' / 同じフォルダーに依存DLLなし'}${x.modified?' / '+E(x.modified):''}</small></div>${x.usable?`<button type="button" class="dll-use" data-path="${E(x.path)}">これを使う</button>`:''}</div>`).join('');
}
async function scanDlls(){
 let box=$('#dll-found'),btn=$('#dll-scan');if(!box)return;
 btn.disabled=true;showWaiting('DLLを検索中','指定された範囲を実際に開いて SymNaviA.dll を探しています...','api');
 try{
  let r=await fetch('/api/navigator-api/scan',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({roots:dllRoots().filter(Boolean),depth:Number($('#dll-depth')?.value||3)})}),d=await r.json();
  if(!d.ok){box.hidden=false;box.innerHTML=`<p class="dll-found-empty">検索できませんでした: ${E(d.error||'')}</p>`;return}
  renderDllRequirement(d.requirement);
  box.hidden=false;box.innerHTML=dllFoundHtml(d);
  $$('.dll-use').forEach(b=>b.onclick=()=>useDllPath(b.dataset.path));
  toast(`${(d.found||[]).length}件のDLLが見つかりました（使える ${(d.usable||[]).length}件）`);
 }finally{hideWaiting();btn.disabled=false}
}
async function useDllPath(path){
 let r=await fetch('/api/navigator-api/select',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({path})}),d=await r.json();
 let state=$('#dll-manual-state');
 if(!d.ok){if(state){state.hidden=false;state.className='dll-manual-state ng';state.textContent=d.error||'指定できませんでした'}return toast(d.error||'指定できませんでした')}
 if(cfg)cfg.navigator_api_dll=d.path;
 let inp=$('#navigator-api-dll');if(inp)inp.value=d.path;
 if(state){state.hidden=false;state.className='dll-manual-state '+(d.match?'ok':'ng');
  state.textContent=d.match?`使用するDLLに設定しました（${d.dll_bits}bit / アプリ ${d.python_bits}bit・一致）: ${d.path}`:d.warning}
 toast(d.match?'このDLLを使用する設定にしました':'指定しましたが、bit数が一致していません');
 await testNavigatorApi();
}
if($('#dll-scan'))$('#dll-scan').onclick=scanDlls;
if($('#dll-root-add'))$('#dll-root-add').onclick=async()=>{let q=await browse('folder','');if(!q)return;setDllRoots(dllRoots().concat([q]));await saveDllRoots('検索するフォルダーを追加しました')};
if($('#dll-root-reset'))$('#dll-root-reset').onclick=async()=>{setDllRoots(DLL_DEFAULT_ROOTS.slice());await saveDllRoots('検索するフォルダーを標準へ戻しました')};
if($('#dll-depth'))$('#dll-depth').onchange=()=>saveDllRoots();
async function testNavigatorApi(){
 let b=$('#api-test'),box=$('#api-attempts'),inp=$('#navigator-api-dll');
 if(inp&&cfg){cfg.navigator_api_dll=inp.value.trim();await putConfig();}
 if(b)b.disabled=true;
 renderApiReadiness(null);
 showWaiting('Navigator APIを確認中','探す範囲の候補・bit数・依存ランタイムを順に確かめています...','api');
 try{
  let d=await fetch('/api/navigator-api-status?full=1',{cache:'no-store'}).then(r=>r.json());
  renderDllRequirement(d.requirement);
  renderApiReadiness(d.readiness,d.cached?'前回の確認結果です。':'');
  let attempts=d.attempts||[];
  if(box){
   let visible=attempts.filter(x=>x.exists||x.error),
       problem=x=>x.result==='loaded'?'これを使用しています':x.result==='bit_mismatch'?`bit数が合いません（DLL ${x.dll_bits}bit / アプリ ${x.python_bits}bit）`
         :x.error?'読み込めません（依存DLLまたはランタイムを確認）':'ファイルはあります';
   box.innerHTML=`<div class="api-attempt-head"><b>候補ごとの確認結果</b><span>探した ${attempts.length}件 / 実在 ${attempts.filter(x=>x.exists).length}件</span></div>`
    +(visible.length?visible.map(x=>`<div class="api-attempt ${x.result==='loaded'?'chosen':'found'}">`
      +`<i>${x.result==='loaded'?'使用':'候補'}</i><code title="${E(x.path)}">${E(x.path)}</code>`
      +`<span>${E(problem(x))}</span></div>`).join(''):'<p>実在する候補はありません。</p>');
  }
 }finally{hideWaiting();if(b)b.disabled=false}
}
$('#api-test').onclick=testNavigatorApi;setInterval(poll,1000);init().then(async()=>{poll();loadCommandQueue();loadLogin(true).then(()=>setTimeout(checkDefaultsOffer,400));try{
 let d=await fetch('/api/navigator-api-status',{cache:'no-store'}).then(r=>r.json());
 renderDllRequirement(d.requirement);
 renderApiReadiness(d.readiness,d.cached?'前回の確認結果です。「いま確認する」で取り直せます。':'');
}catch{renderApiReadiness(null)}})

$('#suggest-close').onclick=()=>$('#path-suggestion').close();
async function waitUntilNotRunning(timeoutMs){let start=Date.now();while(Date.now()-start<timeoutMs){try{let s=await fetch('/api/status',{cache:'no-store'}).then(r=>r.json());if(!s.running)return true}catch{return false}await new Promise(r=>setTimeout(r,500))}return false}
/* 終わり方は2通りある。押す場所は1つのまま、右の▾で選び直す。
     quit … 後始末（実行中の中断・設定の書き出し）をしてから窓を閉じる。タスクバー（通知領域）にも残らない
     tray … 窓を通知領域に隠す。中身はそのまま動き、予定した自動実行も続く
   どちらも窓（DataRelay.exe）が受け持つ。通知領域のアイコンは窓が持つので、いつでも引き受けられる。 */
let appExiting=false;
let exitMode=(localStorage.getItem('navi-exit-mode')==='tray')?'tray':'quit';
const EXIT_LABEL={quit:'終了',tray:'タスクバーへ'};
const EXIT_TITLE={quit:'アプリを終了します（後始末をしてから窓を閉じます）',
                  tray:'窓を通知領域に隠します。予定した自動実行はそのまま動きます'};
function exitPage(title,body){
 /* 画面を差し替える前に、周期処理を止める合図を立てる。立てないと、参照先を失った
    poll が毎秒 TypeError を投げ続ける。 */
 appExiting=true;
 document.body.innerHTML='<main style="max-width:680px;margin:80px auto;padding:24px">'
  +`<article class="panel"><h2>${E(title)}</h2><p>${E(body)}</p></article></main>`;
}
async function doExitQuit(){
 if(lastRunning){
  if(!confirm('スケジュール実行が進行中です。中断してアプリを終了しますか？\n実行中の1件は安全な区切りまで進めてから停止し、以降の予約は開始しません。'))return;
  toast('実行を中断しています…');
  try{await fetch('/api/run/cancel',{method:'POST'})}catch{}
  await waitUntilNotRunning(20000);
 }else if(!confirm('DataRelayを終了しますか？\nタスクバー（通知領域）には残らないので、自動実行の予定が残っていても、次に起動するまで動きません。')){
  return;
 }
 appExiting=true;
 try{await fetch('/api/shutdown-app',{method:'POST'})}catch{}
 exitPage('終了しています','後始末（実行中の中断・設定の書き出し）をしてから窓を閉じます。');
}
async function doExitToTray(){
 // 窓が隠れるだけで、画面はそのまま残る（通知領域のアイコンから開くと、同じ画面に戻る）。
 let r=null;
 try{r=await fetch('/api/stay-resident',{method:'POST'}).then(x=>x.json())}catch{}
 if(!r||!r.ok)toast((r&&r.error)||'タスクバーへ入れられませんでした');
}
function runExit(mode){return (mode==='tray')?doExitToTray():doExitQuit()}
function paintExitMode(){
 let b=$('#app-exit-label'),m=$('#app-exit');
 if(b)b.textContent=EXIT_LABEL[exitMode];
 if(m)m.title=EXIT_TITLE[exitMode];
 $$('#exit-menu button[data-mode]').forEach(x=>x.setAttribute('aria-checked',String(x.dataset.mode===exitMode)));
}
function openExitMenu(on){
 let menu=$('#exit-menu'),more=$('#app-exit-more');
 if(!menu||!more)return;
 menu.hidden=!on;more.setAttribute('aria-expanded',String(!!on));
 if(!on)return;
}
if($('#app-exit'))$('#app-exit').onclick=()=>runExit(exitMode);
if($('#app-exit-more'))$('#app-exit-more').onclick=e=>{e.stopPropagation();openExitMenu($('#exit-menu')?.hidden)};
$$('#exit-menu button[data-mode]').forEach(b=>b.onclick=e=>{
 e.stopPropagation();
 exitMode=b.dataset.mode;
 try{localStorage.setItem('navi-exit-mode',exitMode)}catch(err){}
 paintExitMode();openExitMenu(false);runExit(exitMode);
});
document.addEventListener('click',e=>{if(!e.target.closest('.exit-split'))openExitMenu(false)});
document.addEventListener('keydown',e=>{if(e.key==='Escape')openExitMenu(false)});
paintExitMode();

function resetEditorState(){editing=null;editingFrom=null;editingRule=null;$('#editor form')?.reset();$('#rule-editor form')?.reset();if($('#m-rules'))$('#m-rules').innerHTML='';if($('#r-detail'))$('#r-detail').innerHTML=''}$('#editor').addEventListener('close',resetEditorState);$('#rule-editor').addEventListener('close',()=>{editingRule=null;$('#rule-editor form')?.reset();if($('#r-detail'))$('#r-detail').innerHTML=''});$('#path-suggestion').addEventListener('close',()=>{$('#suggest-content').innerHTML=''});window.addEventListener('pageshow',()=>{$$('dialog').forEach(d=>{if(d.open)d.close()});resetEditorState()});



/* ==== ログ・診断（2.1.3 案 K。tests/ui-proposals/2026-10-logs） ====================================
   左に実行の記録（日ごと・失敗だけ）、右に選んだ実行のログ。上の帯にアプリ監視と事前診断。
   ログの読み解き（logparse）は画面に触らない関数だけで書き、tests/test_frontend.py が node で確かめる。 */
/* ---- logparse begin ---- */
const LOG_HEAD=/^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)(?:,(\d{3}))? \[(\w+)\](?: \[pid (\d+)\])? ?([\s\S]*)$/;
const LOG_TRIGGER={manual:'手動','manual-single':'手動（1件）','schedule-batch':'自動','schedule-retry':'自動の取り直し'};
function logLevel(line){return line.includes('[ERROR]')?'error':line.includes('[WARNING]')?'warning':'info'}
/* 1件の記録（行）にする。時刻で始まらない行（例外の続きなど）は、直前の記録の続きとしてまとめる */
function parseLogEntries(text){
 let out=[];
 for(const raw of String(text||'').split(/\r?\n/)){
  if(!raw)continue;
  let m=raw.match(LOG_HEAD);
  if(m)out.push({ts:m[1],ms:m[2]||'',level:m[3].toUpperCase(),pid:m[4]||'',msg:m[5],raw:[raw]});
  else if(out.length){let e=out[out.length-1];e.msg+='\n'+raw;e.raw.push(raw)}
  else out.push({ts:'',ms:'',level:'INFO',pid:'',msg:raw,raw:[raw]});
 }
 return out;
}
const logKV=(msg,key)=>{let m=String(msg).match(new RegExp('(?:^|\\s)'+key+'=([^\\s]+)'));return m?m[1]:null};
const logIsIssue=e=>e.level==='ERROR'||e.level==='WARNING'||/^異常終了/.test(e.msg);
function logTriggerName(t){let k=String(t||'').split(':')[0];return LOG_TRIGGER[k]||t||'不明'}
/* 実行のまとまりにする。「処理開始」から「正常終了／異常終了／RUN_CANCELLED（中断）」まで。その外の行（起動・設定の保存など）は「その他」へ */
function buildLogRuns(entries){
 let runs=[],cur=null,other=null,n=0;
 const close=()=>{cur=null};
 for(const e of entries){
  if(/^処理開始 trigger=/.test(e.msg)){
   other=null;n++;
   cur={kind:'run',no:n,ts:e.ts,end:e.ts,trigger:logKV(e.msg,'trigger')||'',jobCount:Number(logKV(e.msg,'jobs')||0),targets:[...(e.msg.split(' 対象=')[1]||'').matchAll(/'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)"/g)].map(m=>(m[1]??m[2]).replace(/\\(.)/g,'$1')),entries:[],jobs:[],state:'running',variants:0};
   runs.push(cur);
  }
  if(!cur){if(!other){other={kind:'other',no:0,ts:e.ts,end:e.ts,entries:[],jobs:[],state:'other',settings:0};runs.push(other)}
   other.entries.push(e);if(e.ts)other.end=e.ts;if(/^設定保存 /.test(e.msg))other.settings++;continue}
  cur.entries.push(e);if(e.ts)cur.end=e.ts;
  let job=logKV(e.msg,'job'),find=name=>{let j=cur.jobs.find(x=>x.name===name);if(!j){j={name,state:'running',rows:null,elapsed:null,error:''};cur.jobs.push(j)}return j};
  if(job&&/^(PIPELINE|WORKER_START|VARIANTS_START|PARALLEL_JOB_RESULT|PARALLEL_JOB_ERROR|JOB_RESULT|LOCAL_JOB_FAILED) /.test(e.msg)){
   let j=find(job);
   if(/^(PARALLEL_JOB_RESULT|JOB_RESULT) /.test(e.msg)){j.state='ok';j.rows=Number(logKV(e.msg,'rows'));j.elapsed=parseFloat(logKV(e.msg,'elapsed'))}
   else if(/^(PARALLEL_JOB_ERROR|LOCAL_JOB_FAILED) /.test(e.msg)){j.state='ng';j.elapsed=parseFloat(logKV(e.msg,'elapsed'))||null;
    let m=e.msg.match(/error=([^\n]*)/);j.error=m?m[1]:e.msg.split('\n')[0]}
   else if(/^VARIANTS_START /.test(e.msg)){let vs=logKV(e.msg,'values')||'';cur.variants=vs==='all'?'すべて':vs.split(',').filter(Boolean).length+'値'}   // all = 出てきた値すべて（2.5.0）
  }
  // 自分の結果を残せずに落ちたワーカー（DLL の異常終了など）は、親が残す終わりの行で失敗と分かる
  if(job&&/^WORKER_END /.test(e.msg)&&logKV(e.msg,'ok')==='False'){let j=find(job);if(j.state==='running')j.state='ng'}
  if(/^正常終了/.test(e.msg)){cur.state='ok';close()}
  else if(/^RUN_CANCELLED /.test(e.msg)){cur.state='cancelled';cur.reason=e.msg.replace(/^RUN_CANCELLED (中断されました:\s*)?/,'').split('\n')[0];close()}
  else if(/^異常終了/.test(e.msg)){cur.state=/中断/.test(e.msg)?'cancelled':'ng';cur.reason=e.msg.replace(/^異常終了:\s*/,'').split('\n')[0];close()}
 }
 let lastRun=[...runs].reverse().find(r=>r.kind==='run');
 for(const r of runs){
  if(r.kind==='run'&&r.state==='running'&&r!==lastRun)r.state='stopped';
  r.issues=r.entries.filter(logIsIssue).length;
  r.failed=r.jobs.filter(j=>j.state==='ng').length;
  if(r.kind==='run'&&r.state==='ng'&&!r.failed&&r.jobs.length===1)r.jobs[0].state='ng';
  r.rows=r.jobs.reduce((a,j)=>a+(Number.isFinite(j.rows)?j.rows:0),0);
  r.seconds=logSeconds(r.ts,r.end);
  r.key=`${r.ts}|${r.kind}|${r.entries.length?r.entries[0].raw[0]:''}`;
 }
 return runs.reverse();
}
function logSeconds(a,b){let t=s=>s?Date.parse(s.replace(' ','T')):NaN,d=(t(b)-t(a))/1000;return Number.isFinite(d)&&d>=0?Math.round(d):null}
/* 実行の名前（左の一覧と見出し）。1件なら対象の名前、値ごとなら値の数、何件もなら件数と頭の2件 */
function logRunTitle(r){
 if(r.kind==='other')return r.settings?`起動・設定の保存など（設定の保存 ${r.settings}回）`:'起動・設定の保存など';
 let names=r.jobs.length?r.jobs.map(j=>j.name):r.targets||[];   // 始まる前に止まった実行は、流すはずだった対象
 if(names.length===1)return names[0]+(r.variants?`（値ごと ${r.variants}）`:'');
 if(!names.length)return `${r.jobCount||'?'}件`;
 return `${names.length}件（${names.slice(0,2).join('・')}${names.length>2?' ほか':''}）`;
}
/* 失敗の理由（対象ごとの理由が全部同じなら1つ。違えば ''。分からなければ null） */
function logRunWhy(r){
 if(r.kind!=='run'||!(r.state==='ng'||r.failed))return null;
 let whys=[...new Set(r.failed?r.jobs.filter(j=>j.state==='ng').map(j=>j.error).filter(Boolean):[r.reason].filter(Boolean))];
 return whys.length>1?'':whys[0]??null;
}
function logRunState(r){
 if(r.kind==='other')return ['n','その他'];
 if(r.state==='running')return ['run','実行中'];
 if(r.state==='stopped')return ['warn','終わりの記録なし'];
 if(r.state==='cancelled')return ['warn','中断'];
 if(r.state==='ng'||r.failed)return ['ng',r.failed?`失敗 ${r.failed}`:'失敗'];
 return r.issues?['warn','成功（注意あり）']:['ok','成功'];
}
/* 報告用の文。要約（結果・時間・対象ごと）、環境、エラーと注意の行（前後 ctx 行）、全文を選んで組む */
function logReportText(r,parts,env,ctx=3){
 let out=[],head=`${r.kind==='run'?`実行指令 ${r.no}`:'その他'} · ${r.ts}${r.kind==='run'?` · ${logTriggerName(r.trigger)}`:''} · ${logRunTitle(r)}`;
 out.push(`■ ${head}`);
 if(parts.summary){
  let [,state]=logRunState(r);
  out.push(`結果: ${state}${r.seconds!=null?` / ${r.seconds}秒`:''}${r.rows?` / ${r.rows.toLocaleString()}行`:''}`+(r.reason?` / 理由: ${r.reason}`:''));
  r.jobs.forEach(j=>out.push(`  - ${j.name}: ${j.state==='ok'?'成功':j.state==='ng'?'失敗':'途中'}${Number.isFinite(j.rows)?` ${j.rows.toLocaleString()}行`:''}${Number.isFinite(j.elapsed)?` ${j.elapsed.toFixed(1)}秒`:''}${j.error?` / ${j.error}`:''}`));
 }
 if(parts.env&&env)out.push('■ 環境',...Object.entries(env).filter(([,v])=>v!=null&&v!=='').map(([k,v])=>`  ${k}: ${v}`));
 if(parts.issues){
  let idx=r.entries.map((e,i)=>logIsIssue(e)?i:-1).filter(i=>i>=0),keep=new Set();
  idx.forEach(i=>{for(let k=Math.max(0,i-ctx);k<=Math.min(r.entries.length-1,i+ctx);k++)keep.add(k)});
  out.push('■ エラーと注意の行'+(idx.length?`（${idx.length}件・前後${ctx}行）`:'（ありません）'));
  let last=-2;[...keep].sort((a,b)=>a-b).forEach(k=>{if(k!==last+1&&last>=0)out.push('  …');out.push(...r.entries[k].raw);last=k});
 }
 if(parts.full)out.push('■ この実行のログの全文',...r.entries.flatMap(e=>e.raw));
 return out.join('\n');
}
/* ---- logparse end ---- */

function logKind(line){if(line.includes('[ERROR]')||line.includes('異常終了')||line.includes('FAILED')||line.includes('失敗'))return'error';if(line.includes('設定保存'))return'setting';if(line.includes('COMMAND_QUEUE'))return'queue';if(/PUBLISH_|phase=publish/.test(line))return'publish';if(/STARTUP_PHASE|STEP_END|elapsed=|SQLITE_|INTERMEDIATE_VALIDATION|PARALLEL_BATCH_END|JOB_RESULT|JOB_PROFILE|RUN_ENVIRONMENT|WORKER_READY/.test(line))return'performance';return'execution'}
function logMatches(e){let line=e.raw.join('\n'),q=($('#log-filter-text')?.value||'').trim().toLowerCase(),k=$('#log-filter-kind')?.value||'all',lv=$('#log-filter-level')?.value||'all';
 return(!q||line.toLowerCase().includes(q))&&(k==='all'||logKind(line)===k)&&(lv==='all'||logLevel(line)===lv)}
let latestLogText='',logRuns=[],logSelKey='',logIssueAt=-1;
const logRunSel=()=>logRuns.find(r=>r.key===logSelKey)||null;
async function loadLog(){
 let d=await fetch('/api/log',{cache:'no-store'}).then(r=>r.json()).catch(()=>({text:''}));
 latestLogText=d.text||'';logRuns=buildLogRuns(parseLogEntries(latestLogText));
 if(!logRunSel())logSelKey=(logRuns.find(r=>r.kind==='run')||logRuns[0]||{}).key||'';
 paintLogRuns();paintLogRun();renderLogSize(d);
}
function paintLogRuns(){
 let box=$('#log-runs');if(!box)return;
 let bad=$('#log-only-bad')?.checked,shown=logRuns.filter(r=>!bad||(r.kind==='run'&&(r.state==='ng'||r.failed||r.state==='cancelled')));
 $('#log-runs-count').textContent=`${logRuns.filter(r=>r.kind==='run').length}件・新しい順`;
 let day='',now=new Date(),today=`${now.getFullYear()}-${String(now.getMonth()+1).padStart(2,'0')}-${String(now.getDate()).padStart(2,'0')}`;
 box.innerHTML=shown.length?shown.map(r=>{let d=(r.ts||'').slice(0,10),sep='';if(d!==day){day=d;sep=`<em class="lg-day">${d===today?'今日 ':''}${E(d.slice(5).replace('-','/')||'時刻なし')}</em>`}
  let [tone,label]=logRunState(r);
  return sep+`<button type="button" role="option" class="lg-run is-${tone}${r.key===logSelKey?' on':''}" data-key="${E(r.key)}" aria-selected="${r.key===logSelKey}">`
   +`<span class="lg-rt"><time>${E((r.ts||'').slice(11,16))}</time><em>${r.kind==='run'?E(logTriggerName(r.trigger)):'記録'}</em><span class="pill is-${tone}">${E(label)}</span></span>`
   +`<b>${E(logRunTitle(r))}</b>${logRunWhy(r)?`<small title="${E(logRunWhy(r))}">${E(causeBrief(splitCause(logRunWhy(r))))}</small>`:r.kind==='run'?`<small>${r.seconds!=null?`${r.seconds}秒`:''}${r.rows?` · ${r.rows.toLocaleString()}行`:''}${r.issues?` · エラー・注意 ${r.issues}`:''}</small>`:`<small>${r.entries.length}行</small>`}</button>`}).join('')
  :`<div class="lg-empty">${bad?'失敗した実行はありません':'ログはまだありません'}</div>`;
 box.querySelectorAll('.lg-run').forEach(b=>b.onclick=()=>{logSelKey=b.dataset.key;logIssueAt=-1;paintLogRuns();paintLogRun()});
}
/* 失敗した実行の上に、何が起きたかと、直す画面へのボタンを出す（一覧の「失敗」の帯と同じ形・同じ決まり）。理由が1つにまとまったら true */
function paintLogWhy(r){
 let box=$('#log-run-why'),why=logRunWhy(r);box.hidden=why===null;
 if(why===null)return false;
 let names=r.jobs.length?r.jobs.filter(j=>j.state==='ng').map(j=>j.name):r.targets,jobs=(cfg?.jobs||[]).filter(j=>names.includes(j.name));
 let c=why&&splitCause(why),fix=c?causeFix(c,jobs):'';
 if(fix==='login'&&loginState?.saved)fix='';      // もう登録してある（この実行のあとで直した）
 box.innerHTML=`${gsvg(SEC_ICON.failed,16)}<b>失敗${names.length?` ${names.length}件`:''}</b><span class="sec-note" title="${E(why)}">${c?causeHtml(c,!!fix):'原因は対象ごとに違います（下に書いてあります）'}</span>`
  +(fix?`<button type="button" class="tbtn add">${secActs[fix].text(jobs.length)}</button>`:'');
 if(fix)box.querySelector('button').onclick=()=>secActs[fix].go({jobs});
 return !!c;
}
function paintLogRun(){
 let r=logRunSel(),box=$('#log');if(!box)return;
 ['log-report-open','log-copy-run','log-delete-run'].forEach(id=>{let b=$('#'+id);if(b)b.disabled=!r});
 if(!r){$('#log-run-why').hidden=true;$('#log-run-title').textContent='ログはまだありません';$('#log-run-sub').textContent='';$('#log-run-state').className='pill';$('#log-run-state').textContent='';$('#log-run-jobs').innerHTML='';box.innerHTML='';$('#log-filter-summary').textContent='';$('#log-next-issue').hidden=true;return}
 let [tone,label]=logRunState(r);
 $('#log-run-title').textContent=r.kind==='run'?`実行指令 ${r.no}`:'その他の記録';
 $('#log-run-sub').textContent=[r.ts,r.kind==='run'?logTriggerName(r.trigger):'',logRunTitle(r),r.seconds!=null&&r.kind==='run'?`${r.seconds}秒`:''].filter(Boolean).join(' · ');
 $('#log-run-state').className='pill is-'+tone;$('#log-run-state').textContent=label;
 let why=paintLogWhy(r);
 $('#log-run-jobs').innerHTML=r.jobs.map(j=>`<span class="lg-job is-${j.state}" title="${E(j.error||'')}"><i class="pill is-${j.state==='ok'?'ok':j.state==='ng'?'ng':'run'}">${j.state==='ok'?'成功':j.state==='ng'?'失敗':'途中'}</i><b>${E(j.name)}</b>${j.state==='ng'?why?'':`<small>${E(j.error)}</small>`:Number.isFinite(j.rows)?`<small>${j.rows.toLocaleString()}行</small>`:''}</span>`).join('');
 $('#log-run-jobs').hidden=!r.jobs.length;
 let shown=0;
 box.innerHTML=r.entries.map((e,i)=>{let hit=logMatches(e);if(hit)shown++;let lv=e.level==='ERROR'?'error':e.level==='WARNING'?'warning':'info';
  return `<div class="lg-ln is-${lv}${logIsIssue(e)?' is-issue':''}${e.msg.includes('LOG_DEDUP')?' dedup':''}" data-i="${i}"${hit?'':' hidden'}><time>${E((e.ts||'').slice(11))}${e.ms?','+e.ms:''}</time><b>${e.level==='INFO'?'':E(e.level)}</b><span>${logSay(r,e)}</span></div>`}).join('');
 $('#log-filter-summary').textContent=`${shown.toLocaleString()} / ${r.entries.length.toLocaleString()}行`;
 let nb=$('#log-next-issue');nb.hidden=!r.issues;nb.textContent=`↓ エラー・注意へ（${r.issues}）`;
 box.scrollTop=0;
}
/* 始まりの行だけ、読む言葉で出す（名前の途中では折り返さない）。写す文と検索は元の行のまま */
function logSay(r,e){return r.kind==='run'&&e===r.entries[0]&&r.targets.length?`処理開始 ${E(logTriggerName(r.trigger))} · ${r.jobCount||r.targets.length}件: `+r.targets.map(n=>`<span class="nb">${E(n)}</span>`).join('、'):E(e.msg)}
/* 「エラー・注意へ」: 押すたびに次のエラー・注意の行へ移り、その行を光らせる */
function gotoNextIssue(){let rows=[...$$('#log .lg-ln.is-issue:not([hidden])')];if(!rows.length)return;logIssueAt=(logIssueAt+1)%rows.length;let el=rows[logIssueAt];
 $$('#log .lg-ln.is-focus').forEach(x=>x.classList.remove('is-focus'));el.classList.add('is-focus');el.scrollIntoView({block:'center'})}
function logEnv(){
 let st=mon.last||{},s=cfg?.settings||{};
 let ar=apiReadinessLast;
 return {'版':st.version||$('#version-badge')?.textContent||'','PC':machinePathsLast?.host||'','exe の置き場':MON_PLACE[st.place]||st.place||'',
  'Navigator API':ar?(ar.headline||(ar.ok?'使えます':'使えません'))+(ar.detail?`（${ar.detail}）`:''):'','同時実行ライン':s.api_parallel_lines,'値ごとの既定の取り方':VAR_METHOD_NAME[s.variant_method]||s.variant_method};
}
const logReportParts=()=>Object.fromEntries($$('#log-report-pop input[data-part]').map(x=>[x.dataset.part,x.checked]));
function paintReportSize(){let r=logRunSel(),el=$('#log-report-size');if(!el)return;let t=r?logReportText(r,logReportParts(),logEnv()):'';el.textContent=t?`約 ${(new Blob([t]).size/1024).toFixed(1)}KB`:''}
async function deleteLogRows(lines,message){if(!lines.length)return toast('対象のログがありません');let r=await fetch('/api/log/delete-lines',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({lines})});if(r.ok){toast(message);await loadLog()}else toast('ログを消せませんでした')}
const logVisibleLines=()=>{let r=logRunSel();return r?r.entries.filter(logMatches).flatMap(e=>e.raw):[]};
/* 小窓（報告用にコピー・その他・アプリ監視の詳細・集計結果の出力）。開くボタンと中身の組で、外を押すと閉じる */
function bindPopover(btn,pop,onOpen){btn=$(btn);pop=$(pop);if(!btn||!pop)return;
 const set=on=>{pop.hidden=!on;btn.setAttribute('aria-expanded',String(!!on));if(on)onOpen?.()};
 btn.onclick=e=>{e.stopPropagation();set(pop.hidden)};pop.addEventListener('click',e=>e.stopPropagation());
 document.addEventListener('click',()=>{if(!pop.hidden)set(false)});document.addEventListener('keydown',e=>{if(e.key==='Escape'&&!pop.hidden)set(false)});
 return set}
function bindLogWorkspace(){
 ['log-filter-text','log-filter-kind','log-filter-level'].forEach(id=>$('#'+id)?.addEventListener(id==='log-filter-text'?'input':'change',()=>{logIssueAt=-1;paintLogRun()}));
 $('#log-only-bad')?.addEventListener('change',paintLogRuns);
 $('#log-next-issue').onclick=gotoNextIssue;
 const report=bindPopover('#log-report-open','#log-report-pop',paintReportSize);
 $$('#log-report-pop input[data-part]').forEach(x=>x.onchange=paintReportSize);
 $('#log-report-copy').onclick=()=>{let r=logRunSel();if(!r)return;textToClipboard(logReportText(r,logReportParts(),logEnv()),'報告用にまとめて写しました。そのまま貼り付けて送れます');report(false)};
 $('#log-copy-run').onclick=()=>{let r=logRunSel();if(r)textToClipboard(r.entries.flatMap(e=>e.raw).join('\n'),'この実行のログを写しました')};
 $('#log-delete-run').onclick=()=>{let r=logRunSel();if(r&&confirm(`「${$('#log-run-title').textContent}」のログ（${r.entries.length}行）を消しますか？`))deleteLogRows(r.entries.flatMap(e=>e.raw),'この実行のログを消しました')};
 const more=bindPopover('#log-more-open','#log-more-pop');
 const menu=(id,fn)=>{let b=$('#'+id);if(b)b.onclick=async()=>{more(false);await fn()}};
 menu('reload',loadLog);
 menu('copy-all-log',async()=>{await loadLog();textToClipboard(latestLogText,'ログ全体を写しました')});
 menu('copy-filtered-log',()=>textToClipboard(logVisibleLines().join('\n'),'表示中の行を写しました'));
 menu('delete-filtered-log',()=>{let x=logVisibleLines();if(x.length&&confirm(`表示中の${x.length}行を消しますか？`))return deleteLogRows(x,'表示中の行を消しました')});
 menu('delete-old-log',async()=>{let days=Number($('#log-retention-days')?.value||30);if(!confirm(`${days}日より古いログを消しますか？`))return;let r=await fetch('/api/log/delete-old',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({days})}),d=await r.json();if(r.ok){toast(`${d.removed}行の古いログを消しました`);await loadLog()}else toast(d.error||'古いログを消せませんでした')});
 menu('clear-log',async()=>{if(!confirm('ログをすべて消しますか？'))return;let r=await fetch('/api/log/clear',{method:'POST'});if(r.ok){toast('ログを消しました');await loadLog()}});
 bindPopover('#mon-more-open','#mon-more');
 $('#log-more-pop')?.querySelector('select')?.addEventListener('click',e=>e.stopPropagation());
}
bindLogWorkspace();
/* 対象の「ログを見る」: その対象が入った最新の実行を選び、対象の名前で絞る */
async function showJobLogRun(name){await loadLog();let r=logRuns.find(x=>x.jobs.some(j=>j.name===name));if(r)logSelKey=r.key;let q=$('#log-filter-text');if(q)q.value=name;paintLogRuns();paintLogRun()}

/* V30: categorized settings navigation and in-app version management */
function bindSettingsNav(){$$('#settings-nav .settings-navbtn').forEach(b=>b.onclick=()=>{$$('#settings-nav .settings-navbtn').forEach(x=>x.classList.remove('on'));b.classList.add('on');$$('.settings-pane').forEach(x=>x.classList.remove('on'));document.querySelector(`.settings-pane[data-cat="${b.dataset.cat}"]`)?.classList.add('on');if(b.dataset.cat==='docs')loadDocs();if(b.dataset.cat==='conn')refreshMachinePaths(0);if(b.dataset.cat==='bundle')loadBundleInfo();if(b.dataset.cat==='release'){loadRelease();loadShortcuts();loadDefaults()}})}
/* ============================================================
   仕様書ビュー。同梱のMarkdownをアプリの中で読む。
   外部ライブラリは使えないので、この文書に実際に出てくる記法だけを自前で描く
   （見出し・表・囲みコード・箇条書き・引用・水平線・強調・インラインコード）。
   先にすべてエスケープしてから組み立てるので、文書側のHTMLは実行されない。
   ============================================================ */
const MD_TAG={'原本':'orig','整理':'plan','要確認':'check'};
function mdInline(t){
 t=E(t);
 t=t.replace(/`([^`]+)`/g,(m,c)=>`<code>${c}</code>`);
 t=t.replace(/\*\*([^*]+)\*\*/g,'<b>$1</b>');
 // [原本] [整理] [要確認] は読み分けの要なので、地の文と混ぜずに印にする
 t=t.replace(/\[(原本|整理|要確認)([^\]]*)\]/g,(m,k,rest)=>`<span class="md-tag t-${MD_TAG[k]}">${k}${rest}</span>`);
 return t;
}
function mdRender(src){
 let lines=String(src||'').replace(/\r\n?/g,'\n').split('\n'),out=[],toc=[],i=0,hid=0;
 const flushList=(items,ordered)=>`<${ordered?'ol':'ul'}>${items.join('')}</${ordered?'ol':'ul'}>`;
 while(i<lines.length){
  let ln=lines[i];
  // 囲みコード
  let fence=ln.match(/^```(\w*)\s*$/);
  if(fence){
   let body=[];i++;
   while(i<lines.length&&!/^```/.test(lines[i])){body.push(lines[i]);i++}
   i++;
   out.push(`<pre class="md-code"${fence[1]?` data-lang="${E(fence[1])}"`:''}><code>${E(body.join('\n'))}</code></pre>`);
   continue;
  }
  // 表（次の行が区切りなら表とみなす）
  if(/^\s*\|/.test(ln)&&i+1<lines.length&&/^\s*\|[\s:|-]+\|\s*$/.test(lines[i+1])){
   const cells=r=>r.trim().replace(/^\||\|$/g,'').split('|').map(x=>x.trim());
   let head=cells(ln),rows=[];i+=2;
   while(i<lines.length&&/^\s*\|/.test(lines[i])){rows.push(cells(lines[i]));i++}
   out.push(`<div class="md-tablebox"><table class="md-table"><thead><tr>`
    +head.map(c=>`<th>${mdInline(c)}</th>`).join('')+`</tr></thead><tbody>`
    +rows.map(r=>`<tr>`+r.map(c=>`<td>${mdInline(c)}</td>`).join('')+`</tr>`).join('')
    +`</tbody></table></div>`);
   continue;
  }
  // 見出し
  let h=ln.match(/^(#{1,6})\s+(.*)$/);
  if(h){
   let lv=h[1].length,id='md-h'+(++hid),txt=h[2].replace(/\s*#+\s*$/,'');
   if(lv<=3)toc.push({id,level:lv,text:txt.replace(/`/g,'')});
   out.push(`<h${Math.min(lv+1,5)} id="${id}" class="md-h md-h${lv}">${mdInline(txt)}</h${Math.min(lv+1,5)}>`);
   i++;continue;
  }
  // 水平線
  if(/^\s*(---+|\*\*\*+)\s*$/.test(ln)){out.push('<hr class="md-hr">');i++;continue}
  // 引用
  if(/^\s*>\s?/.test(ln)){
   let body=[];
   while(i<lines.length&&/^\s*>\s?/.test(lines[i])){body.push(lines[i].replace(/^\s*>\s?/,''));i++}
   out.push(`<blockquote class="md-quote">${body.map(x=>mdInline(x)).join('<br>')}</blockquote>`);
   continue;
  }
  // 箇条書き（2スペースごとの入れ子まで）
  if(/^\s*([-*+]|\d+\.)\s+/.test(ln)){
   let ordered=/^\s*\d+\./.test(ln),stack=[[]],depth=[0];
   while(i<lines.length&&/^\s*([-*+]|\d+\.)\s+/.test(lines[i])){
    let m=lines[i].match(/^(\s*)([-*+]|\d+\.)\s+(.*)$/),ind=Math.floor(m[1].length/2),txt=m[3];
    // チェックリストは印を先に外し、本文を組み立ててから戻す（先に混ぜるとエスケープされる）
    let box=txt.match(/^\[([ xX])\]\s*/);
    if(box)txt=txt.slice(box[0].length);
    while(ind>depth[depth.length-1]){stack.push([]);depth.push(ind)}
    while(ind<depth[depth.length-1]){let done=stack.pop();depth.pop();
     let up=stack[stack.length-1];up[up.length-1]=up[up.length-1].replace(/<\/li>$/,flushList(done,false)+'</li>')}
    stack[stack.length-1].push(`<li${box?' class="md-task"':''}>`
     +(box?`<i class="md-check${/[xX]/.test(box[1])?' on':''}"></i>`:'')+mdInline(txt)+`</li>`);
    i++;
   }
   while(stack.length>1){let done=stack.pop();let up=stack[stack.length-1];
    up[up.length-1]=up[up.length-1].replace(/<\/li>$/,flushList(done,false)+'</li>')}
   out.push(flushList(stack[0],ordered));
   continue;
  }
  // 段落（空行まで）
  if(!ln.trim()){i++;continue}
  let para=[];
  while(i<lines.length&&lines[i].trim()&&!/^(#{1,6}\s|```|\s*\||\s*>|\s*([-*+]|\d+\.)\s|\s*---+\s*$)/.test(lines[i])){para.push(lines[i]);i++}
  if(para.length)out.push(`<p>${para.map(mdInline).join('<br>')}</p>`);
  else{out.push(`<p>${mdInline(ln)}</p>`);i++}
 }
 return {html:out.join(''),toc};
}
let docsLoaded=false,docCurrent='';
async function loadDocs(force){
 let box=$('#doc-list');if(!box)return;
 if(docsLoaded&&!force)return;
 try{
  let d=await fetch('/api/docs').then(r=>r.json());
  docsLoaded=true;
  box.innerHTML=(d.docs||[]).map(x=>`<button type="button" class="doc-item" data-doc="${E(x.id)}"${x.available?'':' disabled'}>`
   +`<b>${E(x.title)}</b><small>${E(x.summary)}</small>`
   +`<em>${x.available?`${Math.round(x.bytes/1024).toLocaleString()} KB · ${E(x.updated_at)}`:'配布物に見つかりません'}</em></button>`).join('')
   ||'<p class="hint">登録されている仕様書がありません。</p>';
  box.querySelectorAll('.doc-item').forEach(b=>b.onclick=()=>openDoc(b.dataset.doc));
  let first=box.querySelector('.doc-item:not([disabled])');
  if(first&&!docCurrent)openDoc(first.dataset.doc);
 }catch{box.innerHTML='<p class="hint">仕様書の一覧を取得できませんでした。</p>'}
}
async function openDoc(id){
 let head=$('#doc-head'),body=$('#doc-body'),toc=$('#doc-toc');if(!body)return;
 docCurrent=id;
 $$('#doc-list .doc-item').forEach(b=>b.classList.toggle('on',b.dataset.doc===id));
 body.innerHTML='<p class="hint">読み込み中...</p>';
 try{
  let d=await fetch('/api/docs/'+encodeURIComponent(id)).then(r=>r.json());
  if(!d.ok){head.innerHTML='';body.innerHTML=`<p class="ri-ng">${E(d.error||'読み込めませんでした')}</p>`;
   toc.innerHTML='';$('.doc-toc-label').hidden=true;return}
  let m=mdRender(d.text);
  head.innerHTML=`<h3>${E(d.title)}</h3><p class="doc-source">${E(d.source)}</p><p class="doc-path">${E(d.path)}</p>`;
  body.innerHTML=m.html;
  toc.innerHTML=m.toc.map(t=>`<a href="#${t.id}" class="doc-tocitem lv${t.level}" data-to="${E(t.id)}">${E(t.text)}</a>`).join('');
  $('.doc-toc-label').hidden=!m.toc.length;
  toc.querySelectorAll('.doc-tocitem').forEach(a=>a.onclick=e=>{e.preventDefault();
   document.getElementById(a.dataset.to)?.scrollIntoView({block:'start',behavior:'smooth'})});
  body.scrollTop=0;
 }catch{body.innerHTML='<p class="ri-ng">読み込み中にエラーが発生しました。</p>'}
}

/* 更新履歴は【見出し】と空行で区切って書いてある。そこを本文と同じ点の列で出すと、
   どこが1つの話題なのか読み取れない。見出し・箇条書き・版の3層に分けて組み直す。 */
function changelogSections(notes){let secs=[],cur=null;(notes||[]).forEach(n=>{let t=String(n||'').trim();if(!t){cur=null;return}let m=t.match(/^【([^】]+)】([\s\S]*)$/);if(m){cur={head:m[1],items:[]};secs.push(cur);if(m[2].trim())cur.items.push(m[2].trim());return}if(!cur){cur={head:'',items:[]};secs.push(cur)}cur.items.push(t)});return secs}
const CL_TAGS=['b','code'];
function clText(v){
 let t=E(String(v??''));
 CL_TAGS.forEach(tag=>{t=t.split('&lt;'+tag+'&gt;').join('<'+tag+'>').split('&lt;/'+tag+'&gt;').join('</'+tag+'>')});
 return t;
}
/* cur＝いま動いている版。それより新しい版（配られていて、まだ入れ替えていない分）は「新しい版」と言う */
function renderChangelog(list,cur){let items=list||[];return items.map((e,i)=>{let flag=e.version===cur?'<i class="cl-flag">いまの版</i>':relCmp(e.version,cur)>0?'<i class="cl-flag is-new">新しい版</i>':'';let secs=changelogSections(e.notes),n=secs.reduce((a,b)=>a+b.items.length,0),body=secs.map(sc=>`<div class="cl-sec">${sc.head?`<h4>${clText(sc.head)}</h4>`:''}<ul>${sc.items.map(x=>`<li>${clText(x)}</li>`).join('')}</ul></div>`).join('');return `<details class="cl-entry${i===0?' is-latest':''}"${i===0?' open':''}><summary><b class="cl-ver">${E(e.version)}</b>${flag}<span class="cl-title">${E(e.title)}</span><span class="cl-meta">${e.date?`<time>${E(e.date)}</time>`:''}<em>${n}件</em></span></summary><div class="cl-body">${body}</div></details>`}).join('')}
let versionInfo=null;
function renderVersionLog(){
 let d=versionInfo;if(!d)return;
 let news=relPending()?(relUpdate?.news||[]):[],log=[...news,...(d.changelog||[])];
 if($('#version-current'))$('#version-current').textContent=news.length?`${d.version} → ${relUpdate.want}`:`${d.version} ${d.title}`;
 if($('#version-meta'))$('#version-meta').hidden=!!news.length;   // リリース日・ビルドはいまの版の値なので、2 つの版を並べた題の下には出さない
 if($('#version-count'))$('#version-count').textContent=`全${log.length}版 / いまの版 ${d.version}`+(news.length?` / 新しい版 ${news.length}件`:'');
 ['#version-changelog','#settings-version-changelog'].forEach(id=>{if($(id))$(id).innerHTML=renderChangelog(log,d.version)});
}
async function loadVersion(){try{let d=await fetch('/api/version').then(r=>r.json()),meta=`ビルド: ${d.build_version}`+(d.released_at?` / リリース日: ${d.released_at}`:'');if($('#version-badge'))$('#version-badge').textContent='ver '+d.version;if($('#version-meta'))$('#version-meta').innerHTML=`<span class="vchip"><i>リリース日</i><b>${E(d.released_at||'—')}</b></span>`+`<span class="vchip"><i>ビルド</i><b>${E(d.build_version||'—')}</b></span>`+`<span class="vchip"><i>画面</i><b>${E(UI_BUILD)}</b></span>`;versionInfo=d;renderVersionLog();if($('#settings-version-summary'))$('#settings-version-summary').innerHTML=`<div class="version-current-badge"><b>${E(d.version)}</b><span>${E(d.title)}</span></div><p class="hint">${E(meta)}</p>`}catch{if($('#version-badge'))$('#version-badge').textContent='ver ?'}}
if($('#version-expand'))$('#version-expand').onclick=()=>$$('#version-changelog .cl-entry').forEach(x=>x.open=true);
if($('#version-collapse'))$('#version-collapse').onclick=()=>$$('#version-changelog .cl-entry').forEach((x,i)=>x.open=i===0);
if($('#version-badge'))$('#version-badge').onclick=()=>{if(!$('#version-dialog').open)$('#version-dialog').showModal()};
if($('#version-close'))$('#version-close').onclick=()=>$('#version-dialog').close();
bindSettingsNav();loadVersion();

/* V32: unified progress display in the target file list — next scheduled run + live execution bar in one cell */
function nextRunLabel(iso){
 if(!iso)return '予定なし';
 let d=new Date(iso);if(isNaN(d))return '予定なし';
 let now=new Date(),hm=`${String(d.getHours()).padStart(2,'0')}:${String(d.getMinutes()).padStart(2,'0')}`;
 let sameDay=d.toDateString()===now.toDateString();
 let tomorrow=new Date(now);tomorrow.setDate(now.getDate()+1);
 if(sameDay)return `本日 ${hm}`;
 if(d.toDateString()===tomorrow.toDateString())return `明日 ${hm}`;
 return `${d.getMonth()+1}/${d.getDate()}(${'日月火水木金土'[d.getDay()]}) ${hm}`;
}
function lastRunLabel(info){if(!info||!info.last_run)return '';let d=new Date(info.last_run);if(isNaN(d))return String(info.last_run);let hm=`${d.getMonth()+1}/${d.getDate()} ${String(d.getHours()).padStart(2,'0')}:${String(d.getMinutes()).padStart(2,'0')}`;let st=info.last_status==='ok'?'✓完了':info.last_status==='failed'?'×失敗':info.last_status==='cancelled'?'▲中断':'';let trig=info.last_trigger==='schedule'?'定期':info.last_trigger==='manual'?'手動':'';return `${hm} ${st}${trig?' ('+trig+')':''}`.trim()}
// 2行に収めるため、直前の実行は「日時＋記号」だけにする。完了/失敗の別は記号と色で示し、
// 手動か定期かはマウスを載せたときに出す（列幅を食わずに情報は失わない）。
// noMark: 結果の印を付けない（隣に「失敗」の札が出ている所では、同じことを2度言わない）
function lastRunShort(info,noMark){
 if(!info||!info.last_run)return '履歴なし';
 let d=new Date(info.last_run);if(isNaN(d))return String(info.last_run);
 let hm=`${d.getMonth()+1}/${d.getDate()} ${String(d.getHours()).padStart(2,'0')}:${String(d.getMinutes()).padStart(2,'0')}`;
 return hm+(!noMark&&{ok:' ✓',failed:' ×',cancelled:' ▲'}[info.last_status]||'');
}
function lastRunTitle(info){
 if(!info||!info.last_run)return '実施履歴はまだありません';
 let trig=info.last_trigger==='schedule'?'定期実行':info.last_trigger==='manual'?'手動実行':'';
 return [lastRunLabel(info),trig,info.last_detail||''].filter(Boolean).join('\n');
}
function lastStatusClass(info){if(!info||!info.last_run)return 'none';return info.last_status==='ok'?'ok':info.last_status==='failed'?'ng':'warn'}
/* ==== いつのデータか =========================================================
   1.88.0まで、一覧が出していたのは「7/29 00:38 ✓」だけだった。読み手は今日の日付と
   引き算して初めて19日前だと気づく ―― 推測させている。しかも ✓ は緑で、意味は
   「前回は成功した」なのに「大丈夫」と読める。19日前のファイルに緑を出していた。
   だから先に出すのは経過にし、色は前回の成否ではなく、いまの鮮度に割り当てる。 */
function ageMinutesOf(info){
 if(!info||!info.last_run)return null;
 let d=new Date(info.last_run);if(isNaN(d))return null;
 return Math.max(0,Math.floor((Date.now()-d.getTime())/60000));
}
function ageShort(m){
 if(m==null)return '';
 if(m<1)return 'たった今';
 if(m<60)return `${m}分前`;
 if(m<1440)return `${Math.floor(m/60)}時間前`;
 return `${Math.floor(m/1440)}日前`;
}
// 2行目の頭。予定を持たない対象に毎行「予定なし」と出しても何も足さないので、
// その対象が何で動くのか（手動のみ／次はいつ）だけを言う。
/* 自動実行の一時停止（2.13.0）。止めている間に来る予定は「止めています」と出し、時刻は線で消す。
   再開の時刻を決めていれば、それより後の予定はふだんどおり（止まらない）。 */
var schedPause={paused:false};   // var: 状態の巡回（poll）が先に読むことがあるため
function pauseSkips(when){
 if(!schedPause.paused||!when)return false;
 let t=when instanceof Date?when:new Date(when);if(isNaN(t))return false;
 return !schedPause.until||t<new Date(schedPause.until);
}
function setSchedPause(p){
 let was=JSON.stringify(schedPause);schedPause=p&&typeof p==='object'?p:{paused:false};
 if(was!==JSON.stringify(schedPause)){paintSchedPause();if(calData)renderCalendar()}
}
const localIso=d=>`${d.getFullYear()}-${String(d.getMonth()+1).padStart(2,'0')}-${String(d.getDate()).padStart(2,'0')}T${String(d.getHours()).padStart(2,'0')}:${String(d.getMinutes()).padStart(2,'0')}`;
const hhmm=d=>`${String(d.getHours()).padStart(2,'0')}:${String(d.getMinutes()).padStart(2,'0')}`;
const PAUSE_IC='<i class="pause-ic" aria-hidden="true"><svg viewBox="0 0 24 24" fill="currentColor"><rect x="6.5" y="5" width="3.6" height="14" rx="1"/><rect x="13.9" y="5" width="3.6" height="14" rx="1"/></svg></i>';
// 再開の言い方は1つの形にそろえる:「17:34 に再開（残り 60分）」。残りは1時間半を切ってから添える（減っていくのが見える）
function pauseWhenText(p){
 if(!p.until)return '手で再開するまで';
 let u=new Date(p.until),mins=Math.ceil((u-new Date())/60000);
 let at=`${nextRunLabel(u.toISOString()).replace(/^本日 /,'')} に再開`;
 return mins<=90?`${at}<span class="pc-left">（残り ${Math.max(1,mins)}分）</span>`:at;
}
const pauseWhenPlain=p=>pauseWhenText(p).replace(/<[^>]+>/g,'');
function paintSchedPause(){
 let chip=$('#pause-chip'),quick=$('#pause-quick');if(!chip||!quick)return;
 let p=schedPause,on=!!p.paused;
 if(on&&p.until&&new Date(p.until)<=new Date()){on=false;setTimeout(loadSchedulePreview,1500)}   // 再開の時刻が来た。中身が戻すのを待って読み直す
 chip.hidden=!on;quick.hidden=on||!(p.rules>0);
 if(!on)openPauseMenu(false);
 if(on){
  $('#pause-text').innerHTML=pauseWhenText(p);
  chip.title=`${p.since?String(p.since).slice(11,16)+' から':''}止めています（${p.jobs}件の対象・${p.rules}ルール）。\n`
   +`止めている間に来る予定は実行しません（一覧は「止めています」、カレンダーは斜線）。ルールごとの設定は変えていません。手動の実行はできます。`;
 }
 if(latestStatus&&!latestStatus.running)paintRuntimeChip(latestStatus);   // 言葉と日時の形は 1 か所で決める
 if($('#leg-paused'))$('#leg-paused').hidden=!on;
 let note=$('#exit-tray-note');if(note)note.textContent=on?`窓を通知領域に隠します。自動実行は止めたままです（${pauseWhenPlain(p)}）`:'窓を通知領域に隠します。予定した自動実行はそのまま動きます';
}
async function postSchedPause(body,msg){
 try{let r=await fetch('/api/schedule-pause',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)}),d=await r.json().catch(()=>({}));
  if(!r.ok){toast(d.error||'自動実行の一時停止を変えられませんでした');return}
  setSchedPause(d.pause);applyScheduleCells();toast(msg(d.pause));
 }catch{toast('自動実行の一時停止を変えられませんでした')}
}
function pauseUntil(kind){
 let now=new Date();
 if(kind==='hour'){let base=schedPause.paused&&schedPause.until?new Date(Math.max(now,new Date(schedPause.until))):now;return localIso(new Date(+base+3600000))}
 if(kind==='today'){let d=new Date(now);d.setHours(23,59,0,0);return localIso(d)}
 if(kind==='at'){
  let m=String($('#pause-at').value||'').trim().replace('：',':').match(/^(\d{1,2}):?(\d{2})$/);if(!m||+m[1]>23||+m[2]>59)return null;
  let d=new Date(now);d.setHours(+m[1],+m[2],0,0);if(d<=now)d.setDate(d.getDate()+1);return localIso(d);   // 過ぎた時刻は翌日のその時刻
 }
 return '';
}
// 浮き窓は押した物がそのまま新しい長さになるボタンの並び。いまの長さに当たる物には「いま」を付ける
function openPauseMenu(open){
 let m=$('#pause-menu'),b=$('#pause-extend');if(!m)return;m.hidden=!open;b.setAttribute('aria-expanded',String(open));if(!open)return;
 let u=schedPause.until?new Date(schedPause.until):null,cur=!u?'manual':(hhmm(u)==='23:59'&&u.toDateString()===new Date().toDateString()?'today':'');
 $('#pause-now').textContent=`いま: ${pauseWhenPlain(schedPause)}`;
 $$('#pause-menu button[data-len]').forEach(x=>{
  let k=x.dataset.len,v=pauseUntil(k);x.classList.toggle('now',k===cur);
  x.querySelector('small').textContent=k===cur?'':k==='manual'?'時刻を決めない':`${hhmm(new Date(v))} に再開`;
 });
 $('#pause-at').value='';
}
function applyPauseLen(kind){
 let until=pauseUntil(kind);
 if(until===null){toast('時刻は 18:00 のように入れてください');$('#pause-at').focus();return}
 openPauseMenu(false);
 postSchedPause({paused:true,until},p=>`自動実行を止めています（${pauseWhenPlain(p)}）`);
}
if($('#pause-quick')){
 $('#pause-quick').onclick=()=>postSchedPause({paused:true,until:pauseUntil('hour')},p=>`自動実行を止めました（${hhmm(new Date(p.until))} に自動で再開します）`);
 $('#pause-resume').onclick=()=>postSchedPause({paused:false},()=>'自動実行を再開しました');
 $('#pause-extend').onclick=e=>{e.stopPropagation();openPauseMenu($('#pause-menu').hidden)};
 $('#pause-menu').onclick=e=>e.stopPropagation();
 $$('#pause-menu button[data-len]').forEach(x=>x.onclick=()=>applyPauseLen(x.dataset.len));
 $('#pause-at-go').onclick=()=>applyPauseLen('at');
 $('#pause-at').onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();applyPauseLen('at')}};
 document.addEventListener('click',()=>openPauseMenu(false));
 document.addEventListener('keydown',e=>{if(e.key==='Escape'&&!$('#pause-menu').hidden)openPauseMenu(false)});
 setInterval(paintSchedPause,20000);   // 残りの分を減らしていく
}
function nextRunText(j,info){
 if(!j.enabled)return '対象が無効';
 if(info&&info.next_run)return `次は ${nextRunLabel(info.next_run)}`;
 // 予定が出ない理由は2つある。ルールが無いのか、ルールはあるが次が決まらないのか。
 // 同じ「予定なし」で片付けると、設定を見に行くまでどちらか分からない。
 return (j.schedules||[]).some(r=>r.enabled)?'次の予定なし':'手動のみ';
}
function fmtBytes(n){n=Number(n||0);if(!n)return '';return n>=1048576?`${(n/1048576).toFixed(1)}MB`:`${Math.max(1,Math.round(n/1024))}KB`}
function fmtSeconds(n){n=Number(n||0);if(!n)return '';return n>=60?`${Math.floor(n/60)}分${String(Math.round(n%60)).padStart(2,'0')}秒`:`${n.toFixed(1)}秒`}
// 実行が終わってから実績が画面に載るまでには、ほんの少し間がある（結果を保存し、
// それを読み直すまで）。その間を無言にすると「出ないのでは」と見えるので、
// 集計中であることをその場に出す。どの対象が待ちかは、実行前の記録と見比べて判断する。
let metricsPending={};
const METRICS_WAIT_MAX_MS=30000;   // 記録が来ないまま出し続けない。来ないなら黙って引っ込める。
function markMetricsPending(id){
 if(!id||id in metricsPending)return;
 metricsPending[id]={before:(scheduleInfo[id]&&scheduleInfo[id].last_run)||'',at:Date.now()};
}
function metricsIsPending(id){
 let p=metricsPending[id];if(!p)return false;
 let now=(scheduleInfo[id]&&scheduleInfo[id].last_run)||'';
 if(now&&now!==p.before){delete metricsPending[id];return false}          // 新しい記録が届いた
 if(Date.now()-p.at>METRICS_WAIT_MAX_MS){delete metricsPending[id];return false}
 return true;
}
// 直前の実行の実績。所要・転送量・転送速度・取り方（通常/N分割/競争）を1行で出す。
// どれか欠けていても、あるものだけ並べる（古い実績には転送量が入っていない）。
function lastMetricsRow(info,jobId,job){
 // 実績（所要・件数・速度）を出すかは、その列の設定で決まる。ただし「次はいつ動くか」は
 // 実績ではないので、切っても残す ―― これを一緒に消すと、次の行動が読めなくなる。
 let showMetrics=typeof colOpt!=='function'||!!colOpt('progress','metrics');
 if(showMetrics&&jobId&&metricsIsPending(jobId))
  return `<div class="rp-metrics is-pending"><span class="rp-mode calc">集計中</span><em>実行結果をまとめています…</em></div>`;
 let m=showMetrics?((info&&info.last_metrics)||{}):{};
 // 「通常」は既定なので何も足さない。9pxの札を全行に置くと、目は毎行それを読み飛ばす
 // 仕事をさせられるだけになる（1.88.0で撤去）。分割・競争のときだけ札を出す。
 let mode=m.race_winner?['race',`競争→${m.race_winner==='split'?(m.split_how||(m.split_parts||2)+'分割'):'分割なし'}`]
  :m.split_parts>1?[m.split_shape==='row'?'rowsplit':'split',m.split_how||`${m.split_parts}分割`]:null;
 let bits=[];
 if(m.elapsed)bits.push(fmtSeconds(m.elapsed));
 if(m.rows)bits.push(`${Number(m.rows).toLocaleString()}件`);
 if(m.transfer_bytes)bits.push(fmtBytes(m.transfer_bytes));
 if(m.transfer_kbs)bits.push(`${Math.round(m.transfer_kbs).toLocaleString()}KB/s`);
 let title=[m.elapsed?`所要 ${fmtSeconds(m.elapsed)}`:'',m.execute_seconds?`問い合わせ ${m.execute_seconds}s`:'',
  m.save_seconds?`転送 ${m.save_seconds}s`:'',m.axis_seconds?`軸の読み直し ${m.axis_seconds}s`:'',
  m.merge_seconds?`結合 ${m.merge_seconds}s`:'',m.row_axis?`行の軸 ${m.row_axis}`:'',
  m.cols?`${m.cols}列`:''].filter(Boolean).join(' / ');
 // 予定は2行目へ移した。1行目は「いつのデータか」だけに使う。どのルールで動くのか
 // （毎日 06:00 など）は、これまでどおりマウスを乗せれば読める。
 let nextHtml='';
 if(job){let nt=nextRunText(job,info),nh=(info&&info.hint)||'';
  nextHtml=pauseSkips(info&&info.next_run)
   ?`<em class="rp-next-bit is-paused" title="自動実行を一時停止しているため、この予定は実行しません">${PAUSE_IC}止めています<s>${E(nextRunLabel(info.next_run))}</s></em>`
   :`<em class="rp-next-bit" title="${E(nh||nt)}">${E(nt)}</em>`;}
 if(!bits.length&&!mode&&!nextHtml)return '';
 return `<div class="rp-metrics" title="${E(title)}">`
  +(mode?`<span class="rp-mode ${mode[0]}">${E(mode[1])}</span>`:'')
  +[nextHtml,...bits.map(b=>`<em>${E(b)}</em>`)].filter(Boolean).join('<em class="rp-m-sep">·</em>')
  +`</div>`;
}
// 予定と実績で1行、実行の中身で1行。合わせて2行に収める。
function scheduleRowHtml(j,info){
 // いちばん大きく、いちばん先に読ませるのは「いつのデータか」。実施時刻はその裏づけ
 // として後ろへ置く。色は鮮度が決める ―― 前回成功していても、19日前なら緑にしない。
 let k=jobState(j),{word,tone}=JOB_STATE[k],mins=ageMinutesOf(info);
 if(mins==null)return `<b class="rp-age none ${k}" title="実施履歴はまだありません">${word}</b>`;
 if(!freshInfo[j.id])tone='none';
 return (tone==='ng'?`<span class="rp-flag ng">${word}</span>`:'')+`<b class="rp-age ${tone}" title="${E(lastRunTitle(info))}">${E(ageShort(mins))}</b>`
  +`<span class="rp-when ${lastStatusClass(info)}" title="${E(lastRunTitle(info))}">${E(lastRunShort(info,tone==='ng'))}</span>`
  +(tone==='warn'?`<span class="rp-flag warn">${word}</span>`:'');
}
// 失敗の理由は、区切りが言っていないときだけ行に出す（同じことを2度言わない）
function rowSecondLine(info,j){
 let why=jobState(j)==='failed'&&!secs.some(s=>s.cause&&s.jobs.includes(j))&&failCause(j);
 return why&&why.text?`<div class="rp-metrics rp-why" title="${E(why.text)}">${causeHtml(why)}</div>`:lastMetricsRow(info,j.id,j);
}
function rowProgressCell(j){
 let info=scheduleInfo[j.id];
 return `<div class="rowprogress" data-jobid="${E(j.id)}"><div class="rp-schedule"><div class="rp-plan">${scheduleRowHtml(j,info)}</div>${rowSecondLine(info,j)}</div><div class="rp-live"><div class="rp-live-top"><span class="rp-state"></span><span class="rp-dots"></span><time class="rp-elapsed"></time></div><div class="rp-track"><i class="rp-bar"></i></div><div class="rp-vseg" hidden></div><div class="rp-detail"></div></div></div>`;
}
async function loadSchedulePreview(){if(appExiting)return;try{let d=await fetch('/api/schedule-preview').then(r=>r.json());scheduleInfo=Object.fromEntries((d.items||[]).map(x=>[x.id,x]));setSchedPause(d.pause);applyScheduleCells();syncSections()}catch{}}
function applyScheduleCells(){markFreshRows();$$('.rowprogress').forEach(el=>{if(el.classList.contains('is-running')||el.classList.contains('is-wait')||el.classList.contains('is-done')||el.classList.contains('is-error')||el.classList.contains('is-stopped'))return;let j=cfg?.jobs?.find(x=>x.id===el.dataset.jobid);if(!j)return;let info=scheduleInfo[j.id];
 let pl=el.querySelector('.rp-plan');if(pl)pl.innerHTML=scheduleRowHtml(j,info);
 let sc=el.querySelector('.rp-schedule'),mt=el.querySelector('.rp-metrics');if(sc){let html=rowSecondLine(info,j);if(mt)mt.remove();if(html)sc.insertAdjacentHTML('beforeend',html)}})}
/* 値ごとに分けて出す回の進み具合: 値の数で区切ったバー（2.1.1。案の比べ方は tests/ui-proposals/2026-10-variant-progress）。
   区切りの色が状態（緑=作成済み・青緑=作成中で塗りが進む・灰=待ち・赤=失敗）。値が8個までは区切りの中に値の名前、
   9個以上は名前を省き、区切りに重ねると値・状態・件数が出る。一覧の行と進捗の窓のラインで同じものを使う。 */
const VAR_SEG_STATE={ok:'作成済み',ng:'失敗',run:'作成中',wait:'待ち'},VAR_SEG_NAMED=8;
function variantSegHtml(vs){
 let named=vs.length<=VAR_SEG_NAMED;
 return `<span class="var-seg${named?' is-named':''}" style="--n:${vs.length}">${vs.map(x=>{
  let st=VAR_SEG_STATE[x.state]?x.state:'wait',rows=x.rows!=null&&st!=='run'&&st!=='wait'?` · ${Number(x.rows).toLocaleString()}件`:'';
  let tip=`${x.value}: ${VAR_SEG_STATE[st]}${st==='run'?` ${Math.round(Number(x.percent)||0)}%`:''}${rows}${x.error?` · ${x.error}`:''}`;
  return `<i class="vs-${st}" style="--p:${st==='run'?Math.max(0,Math.min(100,Number(x.percent)||0)):0}%" title="${E(tip)}">${named?`<b>${E(x.value)}</b>`:''}</i>`}).join('')}</span>`;
}
function paintVariantSeg(el,vs){
 let box=el.querySelector('.rp-vseg'),track=el.querySelector('.rp-track'),on=!!(vs&&vs.length);
 if(!box||!track)return;
 box.hidden=!on;track.hidden=on;box.innerHTML=on?variantSegHtml(vs):'';
}
function jobStateClass(stateText){stateText=String(stateText||'');if(stateText.includes('失敗'))return'is-error';if(stateText.includes('中断'))return'is-stopped';if(stateText.includes('完了'))return'is-done';return'is-running'}
const ROW_DONE_HOLD_MS=6000;
const ROW_STOPPED={cls:'is-stopped',state:'止めました',detail:'前に作ったファイルは残っています',elapsed:0,percent:100};
/* 実行中の1バッチについて、対象(job_id)ごとの確定状態をクライアント側でも保持する。
   バックエンドの queue_completed_ids / queue_failed_ids を採用し、完了後に「順番待ち」へ戻る不具合を防ぐ。 */
let runCompletedIds=new Set(),runFailedIds=new Set(),runStoppedIds=new Set(),runDoneMeta={},lastRunActive=false,runFinishedAt=0,latestStatus=null,rowRunId='';
function applyRowLiveProgress(s){
 let now=Date.now();
 // 新しい実行(run_id)を検知したら、前回バッチの確定状態をリセットする。
 if(s.run_id&&s.run_id!==rowRunId){rowRunId=s.run_id;runCompletedIds.clear();runFailedIds.clear();runStoppedIds.clear();runDoneMeta={};lastRunActive=false;runFinishedAt=0;}
 let runningInfo={};
 // 現在ラインで処理中の対象（進捗つき）。完了・失敗はここではなく確定集合で扱う。
 if(s.running&&s.execution_mode==='parallel'){
  (s.parallel_lines||[]).forEach(x=>{if(!x.job_id||!x.job)return;let cls=jobStateClass(x.state);
   if(cls==='is-done'){runCompletedIds.add(x.job_id);runDoneMeta[x.job_id]={cls:'is-done',state:x.state||'完了',detail:x.detail||'処理が完了しました',elapsed:x.elapsed||0,percent:100,variants:x.variants||null};}
   else if(cls==='is-error'){runFailedIds.add(x.job_id);runDoneMeta[x.job_id]={cls:'is-error',state:x.state||'失敗',detail:x.detail||'',elapsed:x.elapsed||0,percent:100,variants:x.variants||null};}
   else if(cls==='is-stopped')runStoppedIds.add(x.job_id);
   else{runningInfo[x.job_id]={cls:'is-running',state:x.state||'',detail:x.detail||'',elapsed:x.elapsed||0,percent:x.percent||0,phase:x.phase||'',measured:!!x.measured,variants:x.variants||null};}
  });
 }else if(s.running&&s.current_job_id){
  let cls=s.step==='error'?'is-error':(s.step==='complete'?'is-done':'is-running');
  if(cls==='is-running')runningInfo[s.current_job_id]={cls:'is-running',state:s.step_label||'',detail:[s.activity_detail,s.activity_value].filter(Boolean).join(' / '),elapsed:s.elapsed_seconds||0,percent:s.step_percent||0,phase:serialPhase(s.step)};
 }
 // バックエンドが確定した完了/失敗の対象を取り込む（累積・不可逆）。
 let doneBefore=runCompletedIds.size+runFailedIds.size;
 if(s.running){
  (s.queue_completed_ids||[]).forEach(id=>{runCompletedIds.add(id);if(!runDoneMeta[id])runDoneMeta[id]={cls:'is-done',state:'完了',detail:'このバッチで完了しました',elapsed:0,percent:100}});
  (s.queue_stopped_ids||[]).forEach(id=>runStoppedIds.add(id));
  (s.queue_failed_ids||[]).forEach(id=>{runFailedIds.add(id);if(!runDoneMeta[id])runDoneMeta[id]={cls:'is-error',state:'失敗',detail:'',elapsed:0,percent:100}});
 }
 // 1件終わるたびに実績を取りに行く。60秒の定期取得を待つと、その間ずっと出てこない。
 if(runCompletedIds.size+runFailedIds.size>doneBefore){
  runCompletedIds.forEach(markMetricsPending);runFailedIds.forEach(markMetricsPending);
  loadSchedulePreview();
 }
 rowLive={};
 if(s.running){
  lastRunActive=true;runFinishedAt=0;
  // 順番待ち: このバッチの対象のうち、処理中でも完了でも失敗でもないもの。
  (s.batch_job_ids||[]).forEach(id=>{
   if(runningInfo[id]||runCompletedIds.has(id)||runFailedIds.has(id)||runStoppedIds.has(id))return;
   rowLive[id]={cls:'is-wait',state:'このバッチ内で順番待ち',detail:'開始を待っています',elapsed:0,percent:0};
  });
  Object.entries(runningInfo).forEach(([id,v])=>rowLive[id]=v);
  runCompletedIds.forEach(id=>{if(!runningInfo[id])rowLive[id]=runDoneMeta[id]||{cls:'is-done',state:'完了',detail:'',elapsed:0,percent:100}});
  runStoppedIds.forEach(id=>rowLive[id]=ROW_STOPPED);
  runFailedIds.forEach(id=>{if(!runningInfo[id])rowLive[id]=runDoneMeta[id]||{cls:'is-error',state:'失敗',detail:'',elapsed:0,percent:100}});
 }else if(lastRunActive){
  // 実行終了直後は完了/失敗の結果を少しの間だけ残し、その後スケジュール表示へ戻す。
  if(!runFinishedAt)runFinishedAt=now;
  if(now-runFinishedAt<=ROW_DONE_HOLD_MS){
   runCompletedIds.forEach(id=>rowLive[id]=runDoneMeta[id]||{cls:'is-done',state:'完了',detail:'処理が完了しました',elapsed:0,percent:100});
   runStoppedIds.forEach(id=>rowLive[id]=ROW_STOPPED);
   runFailedIds.forEach(id=>rowLive[id]=runDoneMeta[id]||{cls:'is-error',state:'失敗',detail:'',elapsed:0,percent:100});
  }else{
   lastRunActive=false;runCompletedIds.clear();runFailedIds.clear();runStoppedIds.clear();runDoneMeta={};
   applyScheduleCells();          // 予定表示へ戻る瞬間に、実績（または集計中）を出し直す
   loadSchedulePreview();loadFreshness();         // 最後の1件ぶんの記録を取りこぼさない。状態も読み直して区切り直す
  }
 }
 [...stopping].forEach(id=>{if(!isBusy(id))stopping.delete(id)});
 paintRowProgress();
}
/* ==== 実行を止める・いつもより長いかを知らせる（2.250.0。案の比べ方は tests/ui-proposals/2026-12-stop-run） ====
   問い合わせは相手のサーバーが答えるまで戻らないので、途中の進み具合は出せない。代わりに、いつもの時間と比べて
   「待てばよいのか、おかしいのか」を見せ、どの画面からでも、その対象だけを止められるようにする。 */
let stopping=new Set();   // 止めるよう頼み、まだ止まっていない対象
const isBusy=id=>!!rowQueue[id]||['is-running','is-wait'].includes((rowLive[id]||{}).cls);
const busyIds=()=>[...new Set([...Object.keys(rowLive),...Object.keys(rowQueue)])].filter(isBusy);
function liveTime(v){v=Math.floor(Math.max(0,Number(v)||0));let p=x=>String(x).padStart(2,'0');return v>=3600?`${Math.floor(v/3600)}時間${p(Math.floor(v%3600/60))}分`:v>=60?`${Math.floor(v/60)}分${p(v%60)}秒`:`${v}秒`}
// いつもの 2 倍を超え、しかも 1 分以上長ければ「いつもより長い」。数秒で終わる物の、わずかな遅れでは知らせない
function liveView(id,x){
 if(!x||x.cls!=='is-running'&&x.cls!=='is-wait')return x;
 if(stopping.has(id))return {...x,state:'止めています',detail:'数秒かかることがあります'};
 let usual=Number(scheduleInfo[id]?.usual_seconds)||0;
 if(x.cls!=='is-running'||!usual||!x.elapsed)return x;
 let slow=x.elapsed>Math.max(usual*2,usual+60);
 // 札は短く。何が起きているかと次の手は、進捗の窓の注意書き（#p-slow）に書く
 return {...x,slow,state:slow?`いつもの ${Math.floor(x.elapsed/usual)}倍`:x.state,detail:[x.detail,`いつもは約 ${liveTime(usual)}`].filter(Boolean).join('・')};
}
// ids を渡せばその対象だけ、渡さなければ全部を止める（待っている実行も）
async function stopRun(ids,what){
 let targets=ids||busyIds(),name=id=>cfg.jobs.find(j=>j.id===id)?.name||'この対象',rest=busyIds().filter(id=>!targets.includes(id)).length;
 if(ids&&!ids.length)return;
 what=what||(ids?ids.length>1?`${ids.length}件`:`「${name(ids[0])}」`:'いまの実行をすべて');
 if(!confirm(`${what}${ids?'の実行を':''}止めますか？\n${rest?`ほかの ${rest}件は続けます。`:'待っている対象も始めません。'}前に作ったファイルは残ります。`))return;
 targets.forEach(id=>stopping.add(id));paintRowProgress();if(latestStatus)updateProgress(latestStatus);
 try{let r=await fetch('/api/run/cancel',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(ids?{ids}:{})});if(!r.ok)throw 0;toast('実行を止めています')}
 catch{targets.forEach(id=>stopping.delete(id));paintRowProgress();toast('止められませんでした。もう一度押してください')}
}
document.addEventListener('click',e=>{let b=e.target.closest('.stop-one,#cq-stop,#p-stop');if(!b)return;e.stopPropagation();
 let id=b.dataset.jobid||b.closest('tr[data-id]')?.dataset.id;stopRun(id?[id]:null)},true);
function applyRowQueueProgress(d){
 rowQueue={};
 (d.items||[]).forEach(item=>{if(item.state!=='waiting')return;(item.job_ids||[]).forEach(id=>{if(!(id in rowQueue)||item.position<rowQueue[id])rowQueue[id]=item.position})});
 paintRowProgress();
}
// 工程を小さな点で並べ、いまどこかを示す。文字を読まなくても位置が分かる。
const LINE_STEPS=[['session','接続'],['execute','問い合わせ'],['transfer','受信'],['convert','変換'],['publish','公開']];
/* 直列実行の工程名を、並列ラインと同じ5つの点へ寄せる。方式が違っても行の見え方は同じにする。 */
const SERIAL_PHASE={prepare:'session',launch:'session',connect:'session',ready:'session',open:'execute',save:'execute',wait:'transfer',close:'transfer',export:'convert',publish:'publish',complete:'publish'};
function serialPhase(step){return SERIAL_PHASE[String(step||'')]||''}
function stepDotsHtml(phase){
 let at=LINE_STEPS.findIndex(x=>x[0]===phase);
 return LINE_STEPS.map((x,i)=>`<i class="rp-dot${at<0?'':i<at?' done':i===at?' now':''}" title="${x[1]}"></i>`).join('');
}
function paintRowProgress(){
 $$('.rowprogress').forEach(el=>{
  let id=el.dataset.jobid,live=liveView(id,runPendRow(id)||rowLive[id]),busy=isBusy(id),tr=el.closest('tr');
  tr?.classList.toggle('is-live',busy);let sb=tr?.querySelector('.stop-one');if(sb)sb.disabled=stopping.has(id);
  el.classList.remove('is-running','is-wait','is-done','is-error','is-stopped','is-slow');
  if(live){
   el.classList.add(live.cls);el.classList.toggle('is-slow',!!live.slow);
   el.querySelector('.rp-state').textContent=live.state;
   el.querySelector('.rp-elapsed').textContent=live.elapsed?liveTime(live.elapsed):'';
   let bar=el.querySelector('.rp-bar');
   bar.style.width=Math.max(0,Math.min(100,Number(live.percent)||0))+'%';
   // 実測で伸びているのか、経過時間からの見当なのかを見分けられるようにする（影実行のバーと同じ約束）。
   bar.classList.toggle('guess',live.cls==='is-running'&&live.measured===false);
   el.querySelector('.rp-detail').textContent=live.detail;
   paintVariantSeg(el,live.variants);
   let dots=el.querySelector('.rp-dots');if(dots)dots.innerHTML=live.cls==='is-running'?stepDotsHtml(live.phase):'';
   el.title='クリックで進捗を表示';
  }else if(rowQueue[id]){
   el.classList.add('is-wait');
   el.querySelector('.rp-state').textContent='実行キュー待ち';
   el.querySelector('.rp-elapsed').textContent='';
   el.querySelector('.rp-bar').style.width='0%';
   paintVariantSeg(el,null);
   let qd=el.querySelector('.rp-dots');if(qd)qd.innerHTML='';
   el.querySelector('.rp-detail').textContent=`${rowQueue[id]}番目に実行予定`;
   el.title='クリックで進捗を表示';
  }else{
   el.title='';
  }
 });
 paintGroupHeads();
}
document.addEventListener('click',e=>{let el=e.target.closest('.rowprogress');if(!el)return;if(el.classList.contains('is-running')||el.classList.contains('is-wait')||el.classList.contains('is-done')||el.classList.contains('is-error')||el.classList.contains('is-stopped'))openProgressModal()});
setInterval(loadSchedulePreview,60000);loadSchedulePreview();

/* アプリ監視: 窓（DataRelay.exe）が答えているか。中身は窓と同じプロセスで動くので、窓の答え（/api/desktop-status）と、
   中身まで届く問い合わせ（/api/residency）の往復時間で分かる。3回続けて答えないときだけ知らせを出す（1回の取りこぼしでは出さない）。 */
let mon={fails:0,busy:false,last:null};
const MON_PLACE={local:'手元（共有の中身を読む）',beside:'アプリのフォルダー',env:'指定の場所',installed:'このPCの写し（配布）',server:'サーバー'};
function monTime(s){if(!s)return '—';let d=new Date(String(s).replace(' ','T'));return isNaN(d)?String(s):d.toLocaleString('ja-JP',{hour12:false,month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit',second:'2-digit'})}
function paintMonitor(st,latency){
 let state=$('#mon-state');if(!state)return;
 let alive=!!(st&&latency!=null),label=alive?'正常':(mon.fails<3?'確認中':'応答なし'),cls=alive?'healthy':(mon.fails<3?'reconnecting':'disconnected');
 state.textContent=label;state.className='hb-status '+cls;
 $('#mon-pid').textContent=st&&st.pid||'—';
 $('#mon-version').textContent=st&&st.version||'—';
 $('#mon-latency').textContent=latency==null?'—':`${latency}ms`;
 $('#mon-started').textContent=monTime(st&&st.started);
 // exe の置き場: 手元（共有のアプリの中身を読む）か、アプリのフォルダーの中か。問い合わせのとき最初に聞くことなので、言葉で出す
 let place=MON_PLACE[st&&st.place]||'—';
 if(st&&st.updated_from)place+=`・${st.updated_from} から入れ替え済み`;
 if(st&&st.release_note)place+=`・${st.release_note} にそろえた`;
 $('#mon-place').textContent=place;
 $('#mon-place').title=st?[st.exe,st.pointer&&`指し先: ${st.pointer}`].filter(Boolean).join('\n'):'';
 $('#mon-checked').textContent=new Date().toLocaleTimeString('ja-JP',{hour12:false});
 mon.last=st;
 let detail=!alive?'アプリが答えていません。10秒おきに確かめ直しています。':st.resident_reason?`通知領域に常駐しています（${st.resident_reason}）。`:'アプリは正常に動いています。';
 $('#mon-detail').textContent=detail;
 let facts=$('#mon-facts');if(facts)facts.textContent=alive?[`版 ${st.version||'—'}`,`往復 ${latency}ms`,`起動 ${monTime(st.started)}`].join(' · '):detail;
}
async function checkMonitor(){
 if(mon.busy||appExiting)return;mon.busy=true;
 let st=null,latency=null;
 try{
  st=await fetch('/api/desktop-status',{cache:'no-store'}).then(r=>r.json());
  let t=performance.now(),r=await fetch('/api/residency',{cache:'no-store'});
  // 断りの答え（設定の置き場に届かない など）でも、答えていれば動いている。直すべき所は、それを使う画面が知らせる
  if(r)latency=Math.round(performance.now()-t);
 }catch{}
 mon.fails=st&&latency!=null?0:mon.fails+1;
 paintMonitor(st,latency);
 if(mon.fails>=3)showServerLost();else if(mon.fails===0)hideServerLost();
 mon.busy=false;
}
/* 終わらせている最中に中身が答えなくなるのは当たり前。「応答していません」をかぶせると、
   終わったのか壊れたのか分からなくなる。 */
function showServerLost(){if(serverLostShown||appExiting)return;serverLostShown=true;let d=$('#server-lost-overlay');if(d&&!d.open)d.showModal()}
function hideServerLost(){if(!serverLostShown)return;serverLostShown=false;let d=$('#server-lost-overlay');if(d&&d.open)d.close()}
if($('#server-lost-reload'))$('#server-lost-reload').onclick=()=>checkMonitor();
if($('#mon-check'))$('#mon-check').onclick=()=>checkMonitor();
setInterval(()=>{if(document.visibilityState==='visible')checkMonitor()},10000);checkMonitor();

/* 事前診断の結果は帯にも残す（閉じたあとも、最後にいつ・どうだったかが分かる） */
function paintDiagChip(d){let chip=$('#diag-chip'),f=$('#diag-facts');if(!chip)return;let c=d.counts||{};
 chip.className='pill lg-diag is-'+(d.ok?(c.warning?'warn':'ok'):'ng');chip.textContent=d.ok?(c.warning?`事前診断 注意 ${c.warning}`:'事前診断 OK'):`事前診断 要修正 ${c.error||0}`;
 if(f)f.textContent=`${new Date().toLocaleTimeString('ja-JP',{hour12:false,hour:'2-digit',minute:'2-digit'})} · 正常 ${c.ok||0} · 注意 ${c.warning||0} · 要修正 ${c.error||0}`}
/* v1.2.0: カレンダービュー — 予定(自動実行)と実施履歴を月カレンダーへ色分け表示し、日単位で確認・編集導線を提供する */
let calYM=null,calView='both',calData=null,calJobFilter='all',calBound=false;
function openCalendar(){
 if(!calYM){let n=new Date();calYM={y:n.getFullYear(),m:n.getMonth()+1}}
 if(!calBound){
  calBound=true;let wait=0;addEventListener('resize',()=>{clearTimeout(wait);wait=setTimeout(()=>{if($('#calendar').classList.contains('on'))renderCalendar()},120)});
  if($('#cal-prev'))$('#cal-prev').onclick=()=>{calYM.m--;if(calYM.m<1){calYM.m=12;calYM.y--}loadCalendar()};
  if($('#cal-next'))$('#cal-next').onclick=()=>{calYM.m++;if(calYM.m>12){calYM.m=1;calYM.y++}loadCalendar()};
  if($('#cal-today'))$('#cal-today').onclick=()=>{let n=new Date();calYM={y:n.getFullYear(),m:n.getMonth()+1};loadCalendar()};
  $$('#calendar .cal-viewbtn').forEach(b=>b.onclick=()=>{calView=b.dataset.view;$$('#calendar .cal-viewbtn').forEach(x=>x.classList.toggle('on',x===b));renderCalendar()});
  if($('#cal-job-filter'))$('#cal-job-filter').onchange=e=>{calJobFilter=e.target.value;renderCalendar()};
  if($('#cal-day-close'))$('#cal-day-close').onclick=()=>$('#cal-day-dialog').close();
 }
 if($('#cal-job-filter')&&cfg?.jobs){let cur=calJobFilter;$('#cal-job-filter').innerHTML='<option value="all">対象: すべて</option>'+cfg.jobs.map(j=>`<option value="${E(j.id)}">${E(j.name)}</option>`).join('');$('#cal-job-filter').value=cfg.jobs.some(j=>j.id===cur)?cur:'all';calJobFilter=$('#cal-job-filter').value}
 loadCalendar();
}
async function loadCalendar(){
 try{let d=await fetch(`/api/calendar?year=${calYM.y}&month=${calYM.m}`,{cache:'no-store'}).then(r=>r.json());calData=d;renderCalendar()}
 catch{if($('#cal-grid'))$('#cal-grid').innerHTML='<div class="empty">カレンダー情報を取得できませんでした。</div>'}
}
function calStatusClass(s){return s==='ok'?'ok':s==='failed'?'ng':'warn'}
// カレンダーの予定が一時停止で止まるか。時刻の無い物（定期）は、その日のうちに止まる時間があれば止まるとみなす
function calPaused(iso,tm){
 if(!schedPause.paused)return false;
 let now=new Date(),day=new Date(`${iso}T00:00`);
 if(tm){let t=new Date(`${iso}T${tm}`);return t>=now&&pauseSkips(t)}
 let end=new Date(day);end.setDate(day.getDate()+1);
 return end>now&&pauseSkips(day<now?now:day);
}
/* マスに並べる札の配分。cap は高さに入る札の数。入りきらない日は「ほか」の行の分を 1 つ空け、予定と実績で分け合う。
   → {s:予定の札, i:定期の札, e:実績の札（元の並びの番号）}。実績は失敗を先に選び、並びは元のまま */
function calFit(nS,nI,bad,cap){
 let nE=bad.length,all=nS+nI+nE<=cap,room=all?cap:Math.max(1,cap-1);
 let plan=nS+nI,e=Math.min(nE,all?nE:Math.max(plan?Math.max(1,Math.floor(room/2)):room,room-plan)),left=Math.max(0,room-e);
 let i=nI&&(left>=2||!nS)?Math.min(1,left):0,s=Math.min(nS,left-i);
 let pick=bad.map((b,k)=>[b?0:1,-k,k]).sort((a,b)=>a[0]-b[0]||a[1]-b[1]).slice(0,e).map(x=>x[2]).sort((a,b)=>a-b);
 return {s,i,e:pick};
}
/* 1 マスに入る札の数。見本の札を 1 つ置いて、マスの高さ（画面の大きさ・週の数で変わる）と札の高さから割り出す */
function calCapacity(weeks){
 let grid=$('#cal-grid');
 grid.innerHTML=Array.from({length:weeks*7},()=>'<div class="cal-cell"><div class="cal-date"><span>1</span></div><div class="cal-events"><span class="cal-ev">0</span><span class="cal-ev">0</span></div></div>').join('');
 let box=grid.querySelector('.cal-events'),[a,b]=box.children,step=b.offsetTop-a.offsetTop;
 return step>0?Math.max(2,Math.floor((box.clientHeight+step-a.offsetHeight)/step)):4;
}
function renderCalendar(){
 if(!calData)return;let {y,m}=calYM;
 if($('#cal-title'))$('#cal-title').textContent=`${y}年 ${m}月`;
 let filt=x=>calJobFilter==='all'||x.job_id===calJobFilter;
 let sched=(calData.scheduled||[]).filter(filt),exec=(calData.executed||[]).filter(filt),intervals=(calData.interval||[]);
 let intFilt=intervals.map(d=>({date:d.date,items:(d.items||[]).filter(it=>calJobFilter==='all'||it.job_id===calJobFilter)})).filter(d=>d.items.length);
 if($('#cal-summary')){let okN=exec.filter(x=>x.status==='ok').length,ngN=exec.filter(x=>x.status==='failed').length;let offN=sched.filter(x=>calPaused(x.date,x.time)).length;$('#cal-summary').innerHTML=`この月: 予定 <b>${sched.length}</b>件${offN?`（うち <b class="cal-off">${offN}</b>件は止めている）`:''} / 定期(間隔) <b>${intFilt.length?'あり':'なし'}</b> / 実績 完了 <b>${okN}</b>・失敗 <b>${ngN}</b>`}
 let byS={},byE={},byI={};
 sched.forEach(x=>{(byS[x.date]=byS[x.date]||[]).push(x)});
 exec.forEach(x=>{(byE[x.date]=byE[x.date]||[]).push(x)});
 intFilt.forEach(d=>{byI[d.date]=d.items});
 let start=new Date(y,m-1,1).getDay(),days=new Date(y,m,0).getDate(),today=calData.today;
 let cap=calCapacity(Math.ceil((start+days)/7));
 let cells='';
 for(let i=0;i<start;i++)cells+='<div class="cal-cell cal-empty"></div>';
 for(let dn=1;dn<=days;dn++){
  let iso=`${y}-${String(m).padStart(2,'0')}-${String(dn).padStart(2,'0')}`,dow=new Date(y,m-1,dn).getDay(),ev='';
  let plan=calView==='executed'?[]:byS[iso]||[],every=calView==='executed'?null:byI[iso],done=calView==='scheduled'?[]:byE[iso]||[];
  let fit=calFit(plan.length,every?1:0,done.map(x=>calStatusClass(x.status)==='ng'),cap),more='';
  plan.slice(0,fit.s).forEach(x=>{let off=calPaused(iso,x.time);ev+=`<button type="button" class="cal-ev ev-sched${off?' is-paused':''}" data-jobid="${E(x.job_id)}" title="${E(x.job_name)} ${E(x.time)}（${E(x.rule_name)}）${off?'\n自動実行を止めているため、実行しません':''}">${off?PAUSE_IC:''}${x.time} ${E(x.job_name)}</button>`});
  if(fit.i){let off=calPaused(iso,'');ev+=`<span class="cal-ev ev-interval${off?' is-paused':''}" title="一定間隔の定期実行${off?'（止めている間は実行しません）':''}">${off?PAUSE_IC:''}定期 ${every.length}件</span>`}
  fit.e.forEach(k=>{let x=done[k];ev+=`<span class="cal-ev ev-exec ${calStatusClass(x.status)}" title="${E(x.job_name)} ${E(x.time)} ${x.status}">${x.time} ${E(x.job_name)}</span>`});
  let rest=plan.slice(fit.s),mp=rest.filter(x=>calPaused(iso,x.time)).length,left=done.filter((x,k)=>!fit.e.includes(k)),bad=left.filter(x=>calStatusClass(x.status)==='ng').length;
  if(rest.length)more+=`<span>予定＋${rest.length}件${mp?`<span class="pc-n" title="このうち ${mp}件は、自動実行を止めているため実行しません">${PAUSE_IC}${mp}</span>`:''}</span>`;
  if(every&&!fit.i)more+=`<span>定期 ${every.length}件</span>`;
  if(left.length)more+=`<span>実績＋${left.length}件${bad?`<b class="ng">（失敗 ${bad}）</b>`:''}</span>`;
  if(more)ev+=`<span class="cal-more">${more}</span>`;
  let cls=['cal-cell'];if(iso===today)cls.push('cal-today');if(dow===0)cls.push('sun');if(dow===6)cls.push('sat');
  cells+=`<div class="${cls.join(' ')}" data-iso="${iso}"><div class="cal-date"><span>${dn}</span></div><div class="cal-events">${ev}</div></div>`;
 }
 $('#cal-grid').innerHTML=cells;
 $$('#cal-grid .cal-cell[data-iso]').forEach(c=>c.onclick=e=>{if(e.target.closest('.cal-ev.ev-sched'))return;openCalDay(c.dataset.iso)});
 $$('#cal-grid .cal-ev.ev-sched').forEach(b=>b.onclick=e=>{e.stopPropagation();let j=cfg?.jobs?.find(x=>x.id===b.dataset.jobid);if(j){openEditor(j);setEditorTab('schedule')}});
}
function openCalDay(iso){
 if(!calData)return;
 let filt=x=>calJobFilter==='all'||x.job_id===calJobFilter;
 let sched=(calData.scheduled||[]).filter(x=>x.date===iso&&filt(x)),exec=(calData.executed||[]).filter(x=>x.date===iso&&filt(x)),ints=(calData.interval||[]).filter(d=>d.date===iso).flatMap(d=>d.items||[]).filter(it=>calJobFilter==='all'||it.job_id===calJobFilter);
 $('#cal-day-title').textContent=iso.replace(/-/g,'/');
 let html=`<div class="calday-sec"><h3>予定 (${sched.length+ints.length})</h3>`;
 if(sched.length||ints.length){
  html+='<div class="calday-list">';
  sched.sort((a,b)=>a.time.localeCompare(b.time)).forEach(x=>{html+=`<div class="calday-item sched"><span class="ci-time">${E(x.time)}</span><div class="ci-main"><b>${E(x.job_name)}</b><small>${E(x.rule_name||'')} / ${E(typeName(x.rule_type))}</small></div><button class="secondary ci-edit" data-jobid="${E(x.job_id)}">編集</button><button class="ci-run" data-jobid="${E(x.job_id)}">今すぐ</button></div>`});
  ints.forEach(x=>{html+=`<div class="calday-item interval"><span class="ci-time">定期</span><div class="ci-main"><b>${E(x.job_name)}</b><small>${E(x.rule_name||'')} / ${x.minutes}分ごと（約${x.count}回/日）</small></div><button class="secondary ci-edit" data-jobid="${E(x.job_id)}">編集</button></div>`});
  html+='</div>';
 }else html+='<p class="calday-empty">この日の予定はありません。</p>';
 html+=`</div><div class="calday-sec"><div class="calday-sechead"><h3>実績 (${exec.length})</h3>${exec.length?`<button type="button" class="secondary danger-lite ci-clear-day" data-date="${iso}">この日の実績を全削除</button>`:''}</div>`;
 if(exec.length){
  html+='<div class="calday-list">';
  exec.sort((a,b)=>a.time.localeCompare(b.time)).forEach(x=>{let st=x.status==='ok'?'完了':x.status==='failed'?'失敗':x.status==='cancelled'?'中断':x.status;html+=`<div class="calday-item exec ${calStatusClass(x.status)}"><span class="ci-time">${E(x.time)}</span><div class="ci-main"><b>${E(x.job_name)}</b><small>${E(st)} / ${x.trigger==='schedule'?'定期':'即実行'}${x.rows!=null?` / ${x.rows}行×${x.cols}列`:''}</small></div>${x.id!=null?`<button class="secondary danger-lite ci-del" data-id="${E(x.id)}" title="この実施記録を削除します">削除</button>`:''}</div>`});
  html+='</div>';
 }else html+='<p class="calday-empty">この日の実績はありません。</p>';
 html+='</div>';
 $('#cal-day-body').innerHTML=html;
 if($('#cal-quick-job')&&cfg?.jobs)$('#cal-quick-job').innerHTML=cfg.jobs.map(j=>`<option value="${E(j.id)}">${E(j.name)}</option>`).join('');
 if($('#cal-quick-add'))$('#cal-quick-add').dataset.date=iso;
 $$('#cal-day-body .ci-edit').forEach(b=>b.onclick=()=>{let j=cfg?.jobs?.find(x=>x.id===b.dataset.jobid);if(j){$('#cal-day-dialog').close();openEditor(j);setEditorTab('schedule')}});
 $$('#cal-day-body .ci-run').forEach(b=>b.onclick=()=>{runJobs([b.dataset.jobid]);$('#cal-day-dialog').close()});
 $$('#cal-day-body .ci-del').forEach(b=>b.onclick=async()=>{if(!confirm('この実施記録を削除しますか？（この操作は元に戻せません）'))return;let r=await fetch('/api/run-history/delete',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({ids:[Number(b.dataset.id)]})}),d=await r.json().catch(()=>({}));if(r.ok){toast('実施記録を削除しました');await loadCalendar();await loadSchedulePreview();openCalDay(iso)}else toast(d.error||'削除できませんでした')});
 let clr=$('#cal-day-body .ci-clear-day');if(clr)clr.onclick=async()=>{let cnt=exec.length;if(!confirm(`${iso.replace(/-/g,'/')} の実績 ${cnt}件を削除しますか？（この操作は元に戻せません）`))return;let r=await fetch('/api/run-history/delete',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({date:iso,job_id:calJobFilter})}),d=await r.json().catch(()=>({}));if(r.ok){toast(`${d.removed}件の実績を削除しました`);await loadCalendar();await loadSchedulePreview();openCalDay(iso)}else toast(d.error||'削除できませんでした')};
 if(!$('#cal-day-dialog').open)$('#cal-day-dialog').showModal();
}
if($('#cal-quick-add'))$('#cal-quick-add').onclick=async()=>{let date=$('#cal-quick-add').dataset.date,job=$('#cal-quick-job')?.value,tm=$('#cal-quick-time')?.value||'06:00';if(!job||!date)return toast('対象と日付を確認してください');let r=await fetch('/api/schedule/quick-add',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({job_id:job,date,time:tm})}),d=await r.json();if(r.ok){toast(`${date} の単発実行を追加しました`);$('#cal-day-dialog').close();await init();await loadCalendar()}else toast(d.error||'追加できませんでした')};
if($('#cal-day-dialog'))$('#cal-day-dialog').addEventListener('close',()=>{if($('#cal-day-body'))$('#cal-day-body').innerHTML=''});

/* ============================================================
   v1.7.0: 抽出期間（動的日付）。RNEに定義済みの時間型管理ポイントへ、
   処理日時を基準にした相対期間を実行直前に適用する。RNE/カラムは変更しない。
   認知心理学(近接・即時フィードバック) / 情報アーキテクチャ(単位→開始→終了の順序) / 色彩調和(入力系の系統色)。
   ============================================================ */
let periodPreviewTimer=null;
/* 2.14.0: 当てる先（時間管理ポイント／条件欄の日付）と範囲の形（期間・以降・以前）を足した。
   決まっている当てる先は上の帯に「RNE のいま → 差し替え」で示し、選ぶ物（形・いつ）だけを下の枠に置く（§3 の J 案）。
   条件欄の日付の項目は RNE を読むだけで見つける（/api/period-targets。Navigator に触らない）。 */
let periodFuture=false,periodTargets={rne:'',conds:[]},periodState={target:'point',cond_item:'',range:'between'};
const PD_RANGE_WHY={between:'始まりと終わりの両方を決めます',from:'始まりだけ決め、それ以降をすべて取ります',to:'終わりだけ決め、それ以前をすべて取ります'};
const PD_RANGE_OF_RNE={1:'to',2:'between',4:'from'};   // RNE に入っている範囲の形（NAVI_UNDER/BETWEEN/OVER）
function currentPeriodUnit(){return document.querySelector('#period-unit-seg .period-unitbtn.on')?.dataset.unit||'month'}
function periodDir(id){return Number(document.querySelector('#'+id+' .po-dirbtn.on')?.dataset.dir||-1)}
function setPeriodDir(id,dir){$$('#'+id+' .po-dirbtn').forEach(b=>b.classList.toggle('on',Number(b.dataset.dir)===Number(dir)))}
function periodCond(){return periodTargets.conds.find(x=>x.name===periodState.cond_item)||null}
function currentPeriod(){
 let enabled=$('#m-period-enabled')?.checked||false,unit=currentPeriodUnit();
 let fromMag=Math.abs(Math.trunc(Number($('#m-period-from')?.value)||0)),toMag=Math.abs(Math.trunc(Number($('#m-period-to')?.value)||0));
 let target=periodState.target,range=target==='point'?'between':periodState.range;
 return {enabled,target,cond_item:periodState.cond_item,range,unit,control_point:($('#m-period-cp')?.value||'').trim(),
  from_offset:fromMag*periodDir('period-from-dir'),to_offset:toMag*periodDir('period-to-dir')};
}
function setPeriodUnit(unit){
 unit=(unit==='day')?'day':'month';
 $$('#period-unit-seg .period-unitbtn').forEach(b=>b.classList.toggle('on',b.dataset.unit===unit));
 paintPeriodForm();
}
// 形・単位・当てる先に合わせて、入力の並びと言葉をそろえる（以降は終了を、以前は開始を隠す）
function paintPeriodForm(){
 let p=currentPeriod(),cond=p.target==='cond';
 $$('#pd-range-seg .period-unitbtn').forEach(b=>{b.classList.toggle('on',b.dataset.range===p.range);b.disabled=!cond&&b.dataset.range!=='between'});
 if($('#pd-range-why'))$('#pd-range-why').textContent=cond?PD_RANGE_WHY[p.range]:'時間管理ポイントは「期間」だけです（以降・以前は条件欄の日付で使えます）';
 if($('#pd-from-wrap'))$('#pd-from-wrap').hidden=p.range==='to';
 if($('#pd-to-wrap'))$('#pd-to-wrap').hidden=p.range==='from';
 $$('#period-body .po-unit').forEach(el=>el.textContent=p.unit==='month'?'ヶ月':'日');
 $$('#period-body .po-suf').forEach(el=>el.textContent=p.unit!=='month'?'':cond?(el.dataset.end==='from'?'の1日':'の末日'):'（月度）');
 // 前／後はふだん隠し「3 ヶ月前の1日」と文のまま見せる。未来を指したいとき（または既に後を選んでいるとき）だけ切り替えを出す
 let future=periodFuture||p.from_offset>0||p.to_offset>0;$('#period-body')?.classList.toggle('pd-future-on',future);
 if($('#pd-future')){$('#pd-future').setAttribute('aria-pressed',String(future));$('#pd-future').textContent=future?'前・後を隠す':'未来の日付も使う';$('#pd-future').hidden=future&&(p.from_offset>0||p.to_offset>0)}
 $$('#period-body .po-dirtxt').forEach(el=>el.textContent=periodDir(`period-${el.dataset.end}-dir`)>0?'後':'前');
 $$('#pd-target-seg .period-unitbtn').forEach(b=>b.classList.toggle('on',b.dataset.target===p.target));
 if($('#pd-cond-pick'))$('#pd-cond-pick').hidden=!cond;
 if($('#pd-point-pick'))$('#pd-point-pick').hidden=cond;
 paintPeriodFound();
}
function paintPeriodFound(){
 let chip=$('#pd-target-chip'),now=$('#pd-now');if(!chip)return;
 if(periodState.target==='cond'){
  let c=periodCond(),missing=!!periodState.cond_item&&periodTargets.rne===($('#m-rne-path')?.value||'')&&!c;
  chip.textContent=`条件欄の日付 ・ ${periodState.cond_item||'（項目を選んでください）'}`;
  chip.classList.toggle('is-ng',missing);$$('.pd-arrow,#pd-then').forEach(e=>e.hidden=missing);
  if(missing){now.innerHTML=`<b class="pd-ng">この RNE の条件欄にありません。「当てる先を変える」で選び直してください</b>`;return paintPeriodCondList()}
  now.innerHTML=c&&c.value?`RNE のいま: <b>${E(c.value)} ${E({1:'以前',2:'',4:'以降'}[c.range]??'')}</b>`:(c?'RNE のいま: 日付の指定なし':'');
 }else{
  let cp=($('#m-period-cp')?.value||'').trim();
  chip.textContent=`時間管理ポイント ・ ${cp||'時間フィールドの時間型（自動）'}`;now.textContent='';chip.classList.remove('is-ng');$$('.pd-arrow,#pd-then').forEach(e=>e.hidden=false);
 }
 paintPeriodCondList();
}
function paintPeriodCondList(){
 let list=$('#pd-cond-list');
 if(list)list.innerHTML=periodTargets.conds.length?periodTargets.conds.map(c=>`<button type="button" class="chip pd-cond${c.name===periodState.cond_item?' on':''}" data-name="${E(c.name)}">${E(c.name)}${c.value?`<em>${E(c.value)}${c.range===4?' 以降':c.range===1?' 以前':''}</em>`:''}${c.date?'':'<em>日付でない項目</em>'}</button>`).join('')
  :'<span class="pd-why">この RNE の条件欄に項目がありません（時間管理ポイントを使ってください）</span>';
 list?.querySelectorAll('.pd-cond').forEach(b=>b.onclick=()=>{periodState.cond_item=b.dataset.name;paintPeriodForm();refreshPeriodPreview();dirty()});
}
function togglePeriodBody(){let on=$('#m-period-enabled')?.checked;let b=$('#period-body');if(b)b.hidden=!on;updatePeriodBadge()}
function setPeriodUI(p){
 p=p||{};
 if($('#m-period-enabled'))$('#m-period-enabled').checked=!!p.enabled;
 periodState={target:p.target==='cond'?'cond':'point',cond_item:p.cond_item||'',range:['between','from','to'].includes(p.range)?p.range:'between'};
 let fo=Math.trunc(Number(p.from_offset)||0),to=Math.trunc(Number(p.to_offset)||0);
 if($('#m-period-from'))$('#m-period-from').value=Math.abs(fo);
 if($('#m-period-to'))$('#m-period-to').value=Math.abs(to);
 setPeriodDir('period-from-dir',fo>0?1:-1);
 setPeriodDir('period-to-dir',to>0?1:-1);
 if($('#m-period-cp'))$('#m-period-cp').value=p.control_point||'';
 let rb=$('#m-period-cp-result');if(rb){rb.hidden=true;rb.innerHTML=''}
 openPeriodPick(false);periodFuture=false;
 setPeriodUnit(p.unit==='day'?'day':'month');
 togglePeriodBody();
 loadPeriodTargets();
 refreshPeriodPreview();
}
/* RNE の条件欄の項目を読む。まだ期間を使っていない対象で、条件欄に日付の項目があれば、それを既定の当てる先にする
   （RNE に入っている範囲の形もそのまま既定にする: 2026/1/1 --> なら「以降」）。使っている対象の当てる先は勝手に変えない */
async function loadPeriodTargets(){
 let rne=$('#m-rne-path')?.value||'';if(!rne)return;
 try{
  let d=await fetch('/api/period-targets',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({job_id:editing?.id,rne_path:rne})}).then(r=>r.json());
  periodTargets={rne,conds:d.ok?(d.conditions||[]):[]};
 }catch{periodTargets={rne,conds:[]}}
 let dates=periodTargets.conds.filter(c=>c.date);
 if(!$('#m-period-enabled')?.checked&&periodState.target==='point'&&!($('#m-period-cp')?.value||'').trim()&&dates.length){
  periodState={target:'cond',cond_item:dates[0].name,range:PD_RANGE_OF_RNE[dates[0].range]||'between'};
 }else if(periodState.target==='cond'&&!periodState.cond_item&&dates.length)periodState.cond_item=dates[0].name;
 else if(periodState.target==='cond'&&periodState.cond_item&&!periodTargets.conds.some(c=>c.name===periodState.cond_item)&&dates.length){
  // この RNE の条件欄に、選んでいた項目が無い（別の RNE の設定が残っていた: 実機 2026-10-28）。あれば日付の項目に替えて知らせる
  let old=periodState.cond_item;periodState.cond_item=dates[0].name;dirty();
  toast(`この RNE の条件欄に「${old}」が無いため、当てる先を「${dates[0].name}」に替えました`);
 }
 paintPeriodForm();refreshPeriodPreview();
}
function openPeriodPick(open){let p=$('#pd-target-pick'),b=$('#pd-target-change');if(!p)return;p.hidden=!open;b?.setAttribute('aria-expanded',String(open));if(b)b.textContent=open?'閉じる':'当てる先を変える'}
function refreshPeriodPreview(){
 let el=$('#m-period-preview'),meta=$('#m-period-preview-meta');if(!el)return;
 if(!$('#m-period-enabled')?.checked){el.textContent='—';if(meta)meta.textContent='抽出期間の自動指定は無効です（RNEの設定のまま実行します）';paintPeriodLine(null);return}
 let body={...currentPeriod(),sample:periodCond()?.value||''};
 clearTimeout(periodPreviewTimer);
 periodPreviewTimer=setTimeout(async()=>{
  try{
   let r=await fetch('/api/period-preview',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)}),d=await r.json();
   if(!d.ok){el.textContent='(期間エラー)';if(meta)meta.textContent=d.error||'';paintPeriodLine(null);return}
   el.textContent=d.summary;
   if(meta){meta.textContent=`処理日時 ${d.now.slice(0,10)} 基準`;
    meta.title=d.kind==='cond'?`条件欄「${d.item}」へ ${d.range==='from'?'以上 '+d.lvalue:d.range==='to'?'以下 '+d.rvalue:d.lvalue+' ～ '+d.rvalue} を渡します`:`内部指定 ${d.from_time}〜${d.to_time}`}
   paintPeriodLine(d);
  }catch{el.textContent='(プレビュー取得失敗)';if(meta)meta.textContent='';paintPeriodLine(null)}
 },200);
}
/* 時間の線。今日の印は目盛りの下に置き、範囲の両端の日付は線の上に置く（重ならない）。以降・以前は帯の端を薄くして「終わりなし」を示す */
const pdDay=s=>{let m=String(s||'').match(/^(\d{4})-?(\d{2})-?(\d{2})/);return m?new Date(+m[1],+m[2]-1,+m[3]):null};
function periodEnds(d){
 if(d.kind==='cond')return [pdDay(d.from_date),pdDay(d.to_date)];
 let f=String(d.from_time),t=String(d.to_time);
 if(d.condition===0)return [new Date(+f.slice(0,4),+f.slice(4,6)-1,1),new Date(+t.slice(0,4),+t.slice(4,6),0)];
 return [pdDay(f),pdDay(t)];
}
function paintPeriodLine(d){
 let box=$('#pd-line');if(!box)return;
 if(!d){box.innerHTML='';return}
 let [lo,hi]=periodEnds(d),today=new Date();today.setHours(0,0,0,0);
 if(!lo||!hi){box.innerHTML='';return}
 let open=d.range==='from'?'r':d.range==='to'?'l':'';
 let a=new Date(Math.min(lo,today)),b=new Date(Math.max(hi,today)),span=(b-a)/864e5,byMonth=span>45;
 let s0=byMonth?new Date(a.getFullYear(),a.getMonth()-1,1):new Date(+a-3*864e5),s1=byMonth?new Date(b.getFullYear(),b.getMonth()+2,1):new Date(+b+4*864e5);
 let pos=t=>((t-s0)/(s1-s0)*100).toFixed(2),ticks=[];
 if(byMonth){for(let m=new Date(s0);m<s1;m=new Date(m.getFullYear(),m.getMonth()+1,1)){let n=new Date(m.getFullYear(),m.getMonth()+1,1);ticks.push([(+pos(m)+ +pos(n))/2,`${m.getMonth()+1}月`])}}
 else{let step=Math.max(1,Math.round((s1-s0)/864e5/8));for(let t=new Date(s0);t<s1;t=new Date(+t+step*864e5))ticks.push([pos(t),`${t.getMonth()+1}/${t.getDate()}`])}
 let L=open==='l'?0:pos(lo),R=open==='r'?100:pos(new Date(+hi+864e5)),txt=s=>E(s||'');
 let loTxt=d.kind==='cond'?d.lvalue:(d.summary.split(' ～ ')[0]),hiTxt=d.kind==='cond'?d.rvalue:(d.summary.split(' ～ ')[1]||'');
 box.innerHTML=`<i class="pl-axis"></i><i class="pl-rng${open?' open-'+open:''}" style="left:${L}%;right:${100-R}%"></i>`
  +ticks.map(([x,t])=>`<span class="pl-tick" style="left:${x}%">${t}</span>`).join('')
  +`<i class="pl-now" style="left:${pos(today)}%"></i><span class="pl-nowl" style="left:${pos(today)}%">今日</span>`
  +(open!=='l'&&loTxt?`<span class="pl-lab l" style="left:${L}%">${txt(loTxt)}</span>`:'')+(open!=='r'&&hiTxt?`<span class="pl-lab r" style="left:${R}%">${txt(hiTxt)}</span>`:'');
}
function onPeriodChange(){togglePeriodBody();paintPeriodForm();refreshPeriodPreview();dirty()}
if($('#m-period-enabled'))$('#m-period-enabled').addEventListener('change',onPeriodChange);
$$('#period-unit-seg .period-unitbtn').forEach(b=>b.onclick=()=>{setPeriodUnit(b.dataset.unit);refreshPeriodPreview();dirty()});
$$('#pd-range-seg .period-unitbtn').forEach(b=>b.onclick=()=>{if(periodState.target!=='cond')return;periodState.range=b.dataset.range;paintPeriodForm();refreshPeriodPreview();dirty()});
$$('#pd-target-seg .period-unitbtn').forEach(b=>b.onclick=()=>{periodState.target=b.dataset.target;if(b.dataset.target==='cond'&&!periodState.cond_item)periodState.cond_item=(periodTargets.conds.find(c=>c.date)||{}).name||'';paintPeriodForm();refreshPeriodPreview();dirty()});
if($('#pd-target-change'))$('#pd-target-change').onclick=()=>openPeriodPick($('#pd-target-pick').hidden);
if($('#pd-future'))$('#pd-future').onclick=()=>{periodFuture=!periodFuture;paintPeriodForm()};
$$('#period-from-dir .po-dirbtn').forEach(b=>b.onclick=()=>{setPeriodDir('period-from-dir',b.dataset.dir);paintPeriodForm();refreshPeriodPreview();dirty()});
$$('#period-to-dir .po-dirbtn').forEach(b=>b.onclick=()=>{setPeriodDir('period-to-dir',b.dataset.dir);paintPeriodForm();refreshPeriodPreview();dirty()});
['m-period-from','m-period-to','m-period-cp'].forEach(id=>{let e=$('#'+id);if(e)e.addEventListener('input',()=>{paintPeriodFound();refreshPeriodPreview();dirty()})});
if($('#m-rne-path'))$('#m-rne-path').addEventListener('change',()=>{if(periodTargets.rne!==$('#m-rne-path').value)loadPeriodTargets()});
if($('#m-period-detect'))$('#m-period-detect').onclick=async()=>{
 let rb=$('#m-period-cp-result');
 showWaiting('管理ポイントを検出中','RNEを開いて時間型管理ポイントを取得しています...','api');
 try{
  let r=await fetch('/api/period-control-points',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({job_id:editing?.id,rne_path:$('#m-rne-path')?.value||''})}),d=await r.json();
  if(rb){rb.hidden=false;}
  if(!d.ok){if(rb)rb.innerHTML=`<p class="period-cp-ng">自動検出できませんでした。管理ポイント名を手入力するか、空欄（自動）でお試しください。</p><p class="period-cp-note">${E(d.error||'')}</p>`;return}
  let tps=d.time_points||[];
  let dl=$('#suggest-period-cp');if(dl&&tps.length)dl.innerHTML=tps.map(p=>`<option value="${E(p.name)}">`).join('');
  if(!tps.length){if(rb)rb.innerHTML=`<p class="period-cp-ng">このRNEには時間型の管理ポイントがありません（管理ポイント ${d.count||0} 件を調べて0件）。</p><p class="period-cp-note">${periodTargets.conds.some(c=>c.date)?'条件欄に日付の項目があります。当てる先を<b>「条件欄の日付」</b>にしてください。':'日付で絞り込む条件がRNE側に定義されていないため、抽出期間の自動指定は使えません。このチェックは外したままで問題ありません（RNEの設定どおりに実行されます）。'}</p>`;return}
  if(rb)rb.innerHTML=`<p class="period-cp-ok">時間型管理ポイントを ${tps.length} 件検出しました。クリックで設定します。</p><div class="period-cp-list">${tps.map(p=>`<button type="button" class="chip period-cp-pick" data-name="${E(p.name)}">${E(p.name)}<em>${E(p.location)}・${E(p.type_name)}</em></button>`).join('')}</div>`;
  rb.querySelectorAll('.period-cp-pick').forEach(x=>x.onclick=()=>{if($('#m-period-cp'))$('#m-period-cp').value=x.dataset.name;paintPeriodFound();refreshPeriodPreview();dirty();toast(`対象を「${x.dataset.name}」に設定しました`)});
 }catch(x){if(rb){rb.hidden=false;rb.innerHTML=`<p class="period-cp-ng">検出処理でエラーが発生しました。</p>`}}
 finally{hideWaiting()}
};

/* ============================================================
   RNEを調べる：4つの手順（①中身を読む ②分け方を探す ③速さを測る ④本番の動作）。
   機能を足すたびにボタンと説明が横並びに増えて散らかっていたので、左のレールで順番を示し、
   結果は必ず右の同じ場所へ出す形に畳み直した。同時に見える操作は1手順ぶんだけ。
   ============================================================ */
/* 手順1で調べた結果の要旨（列・行それぞれ ok か ng か）。レールの表示に使う。
   測るものを選べるかどうかは、これではなく /api/split-trial/options が決める
   （画面側の推測で選択肢を開けると、走らせてから断られる形に戻るため）。 */
let inspPlan={column:null,row:null};
function inspGo(step){
 $$('.insp-step').forEach(b=>{let on=b.dataset.istep===step;b.classList.toggle('on',on);b.setAttribute('aria-selected',on)});
 $$('.insp-panel').forEach(x=>x.classList.toggle('on',x.dataset.istep===step));
}
// 手順の状態はレールに出す。開かなくても、どこまで進んだかが分かるようにするため。
function inspState(step,text,tone=''){
 let b=document.querySelector(`.insp-step[data-istep="${step}"]`);if(!b)return;
 let e=b.querySelector('.is-state');
 if(e){e.textContent=text;e.className='is-state'+(tone?' '+tone:'')}
 b.classList.toggle('done',tone==='ok');
}
/* 調べた結果は「中身」「列の分け方」「行の分け方」の3つ折りに出す。
   以前は「分け方を探す」という別の手順に分かれていたが、読むものは同じで、
   分けて押す理由が無かった。押す場所は手順1の「RNEを調査」1つだけにする。 */
function inspFind(kind,text,tone){
 if(kind==='column'||kind==='row')inspPlan[kind]={text,tone};
 let f=document.querySelector(`.ri-fold[data-find="${kind}"]`);
 if(f){let e=f.querySelector('.rf-state');
  if(e){e.textContent=text;e.className='rf-state'+(tone?' '+tone:'')}
  f.classList.toggle('is-ng',tone==='ng');f.classList.toggle('is-ok',tone==='ok');
  // 駄目だったものは畳まない。畳むと、何が引っかかったのかを開くまで気づけない。
  if(tone==='ng')f.open=true}
}
/* 調べものは20秒前後サーバーを待つ。これまでは待機モーダルで画面を塞いでいたが、
   影実行と同じように裏で走らせる。進み具合はその手順の結果欄に出し、閉じても続く
   （状態はサーバーが持っているので、開き直せば途中から追いつく）。 */
const INSP_TASK={all:{box:'#m-rne-inspect-result',btn:'#m-rne-inspect-all',needJob:true}};
let inspTaskTimer={},inspTaskRender={};
function inspTaskProgress(kind,st){
 let rb=$(INSP_TASK[kind].box);if(!rb)return;
 rb.hidden=false;
 let pct=Math.max(0,Math.min(100,Number(st.percent||0)));
 rb.innerHTML=`<p class="ri-note"><b>${E(st.title||'')}</b>を実行中です`
  +`${st.rne?` ― 対象 <b>${E(st.rne)}</b>`:''}（経過 ${fmtSeconds(st.elapsed||0)||'0.0秒'}）</p>`
  +`<div class="tp-head"><span class="tp-phase">${E(st.stage||'準備中')}</span><b class="tp-pct">${pct.toFixed(0)}%</b></div>`
  +`<div class="tp-track"><i class="tp-bar guess" style="width:${pct}%"></i></div>`
  +`<p class="ri-note tp-guess">${st.measured?'前回の所要時間':'まだ実測がないため、おおよその見込み'}からの見当です`
  +`（サーバーの応答は途中で測れないため、満杯にはしません）。</p>`
  +`<p class="ri-note">この画面は閉じても構いません。実行中も他の機能を使えます。</p>`;
}
function inspTaskStop(kind){
 if(inspTaskTimer[kind]){clearInterval(inspTaskTimer[kind]);inspTaskTimer[kind]=null}
 let b=$(INSP_TASK[kind].btn);if(b)b.disabled=false;
}
/* いま開いている対象のものか。サーバーは1つしか状態を持たないので、ここで確かめないと
   別の対象の編集画面を開いたときに、前の対象の調査結果がそのまま出てしまう。 */
function inspTaskMine(st){
 if(!st)return false;
 // どの対象のものか名乗っていない状態は、他人のものだと決めつけない（古い状態が残っている場合）。
 if(!st.job_id)return true;
 return String(st.job_id)===String(editing?.id||'');
}
async function inspTaskPoll(kind){
 try{
  let st=await fetch('/api/inspect-task/'+kind,{cache:'no-store'}).then(r=>r.json());
  if(!inspTaskMine(st)){inspTaskStop(kind);return}
  if(st.running){inspTaskProgress(kind,st);return}
  inspTaskStop(kind);
  let fn=inspTaskRender[kind];
  if(fn&&st.result)fn(st.result);
 }catch{}
}
async function inspTaskRun(kind,body,render){
 let c=INSP_TASK[kind],rb=$(c.box);
 if(c.needJob&&(!editing?.id||!cfg.jobs.some(j=>j.id===editing.id))){
  if(rb){rb.hidden=false;rb.innerHTML=`<p class="ri-ng">先に「設定を反映」で対象を保存してください。</p>`}return}
 inspTaskRender[kind]=render;
 try{
  let d=await fetch('/api/inspect-task/'+kind,{method:'POST',headers:{'Content-Type':'application/json'},
       body:JSON.stringify(body)}).then(r=>r.json());
  if(!d.ok){if(rb){rb.hidden=false;rb.innerHTML=`<p class="ri-ng">開始できませんでした。</p><p class="ri-note">${E(d.error||'')}</p>`}return}
  let b=$(c.btn);if(b)b.disabled=true;
  inspEmpty(kind,true);
  inspTaskProgress(kind,{title:d.title,stage:d.stage,percent:0,elapsed:0,measured:false});
  if(inspTaskTimer[kind])clearInterval(inspTaskTimer[kind]);
  inspTaskTimer[kind]=setInterval(()=>inspTaskPoll(kind),1000);
  inspTaskPoll(kind);   // 一度すぐ見る。もう終わっていれば1秒待たせない
 }catch(x){if(rb){rb.hidden=false;rb.innerHTML=`<p class="ri-ng">開始時にエラーが発生しました。</p>`}}
}
// 手順を開き直したとき、まだ走っているものがあれば途中から追いかける。
function inspTaskResume(){
 Object.keys(INSP_TASK).forEach(async k=>{
  if(inspTaskTimer[k])return;
  try{
   let st=await fetch('/api/inspect-task/'+k,{cache:'no-store'}).then(r=>r.json());
   if(!st.running||!inspTaskMine(st))return;   // 別の対象の調査は、この画面へ出さない
   inspEmpty('read',true);inspTaskProgress(k,st);
   inspTaskRender[k]=inspTaskRender[k]||renderInspectAll;
   inspTaskTimer[k]=setInterval(()=>inspTaskPoll(k),1000);
  }catch{}
 });
}
/* ==== RNEの控え（マスタ） ====================================================
   同じファイルなら調べ直さなくてよい、を1行で言い切る。判断に要るのはそこだけ。
   何が控えてあるか（列・軸・所要・確認済みの割り当て）はその下に数字で並べる。 */
const MASTER_TONE={fresh:'is-fresh',stale:'is-stale',none:'is-none',missing:'is-missing'};
function renderMaster(m){
 let box=$('#m-master-state');if(!box)return;
 if(!m){box.className='master-state';box.textContent='確認中';return}
 box.className='master-state '+(MASTER_TONE[m.state]||'');
 let head={fresh:'調査済み ― 調べ直す必要はありません',stale:'RNEが更新されています ― 調べ直してください',
           none:'まだ調査していません',missing:'RNEファイルが見つかりません'}[m.state]||m.why;
 let c=m.columns||{},ax=m.axes||{},tm=m.timing||{},plans=m.plans||[];
 masterTiming=Number(tm.total||0)||0;
 fillIndexSuggestions(c.list||[]);
 if(typeof tmRefreshPlan==='function')tmRefreshPlan();
 let cells=[
  ['列',c.have?`${c.count}本`:'—',c.have?`外せる ${c.removable} / 固定 ${c.fixed}`:'未取得'],
  ['行の軸',ax.have?`${ax.count}本`:'—',ax.have?`分割に使える ${ax.usable}本`:'未取得'],
  ['所要時間',tm.have&&tm.total?fmtSeconds(tm.total):'—',tm.have&&tm.rows?`${Number(tm.rows).toLocaleString()}件の実測`:'未計測'],
  ['確認済みの分け方',plans.length?`${plans.length}通り`:'—',plans.length?plans.map(x=>x.how).join(' / '):'影実行で確認すると増えます'],
 ];
 box.innerHTML=`<div class="ms-head"><b>${E(head)}</b><span>${E(m.rne||'')}</span></div>`
  +`<div class="ms-grid">${cells.map(x=>`<div><small>${E(x[0])}</small><b>${E(x[1])}</b><span>${E(x[2])}</span></div>`).join('')}</div>`
  +(m.file?.modified?`<div class="ms-foot"><span>RNEの更新日時: ${E(m.file.modified)}</span>`
     +`<span>控えを取った日時: ${E(c.captured_at||ax.captured_at||'—')}</span></div>`:'')
  +((ax.blocked||[]).length?`<div class="ms-block"><b>使わないことにした軸 ${ax.blocked.length}件</b>`
     +ax.blocked.map(b=>`<span>${E(b.name)}<em>${E(b.reason||'')}</em></span>`).join('')
     +`<button id="m-block-clear" type="button" class="secondary">記録を取り消す</button></div>`:'');
 let cb=$('#m-block-clear');
 if(cb)cb.onclick=async()=>{
  let r=await fetch('/api/rne-master/clear-blocks',{method:'POST',headers:{'Content-Type':'application/json'},
       body:JSON.stringify({job_id:editing.id})}),d=await r.json();
  if(d.ok){toast(`${d.removed}件の記録を取り消しました`);renderMaster(d.master)}else toast(d.error||'取り消せませんでした');
 };
 inspState('read',{fresh:'調査済み',stale:'要再調査',none:'未調査',missing:'RNEなし'}[m.state]||'—',
           m.state==='fresh'?'ok':m.state==='none'?'':'ng');
 inspEmpty('read',m.state!=='none');
 // 控えに軸があるなら、全部の軸選択へそのまま入れる。「調査済み」と出しながら
 // 別の欄が「先に『RNEを調査』」と出ていては、どちらが本当か分からない。
 fillAxesFromMaster(ax.list||[]);
 renderNextStep(m);
}
async function loadMaster(stats){
 if(!editing?.id||!cfg.jobs.some(j=>j.id===editing.id)){renderMaster(null);return null}
 try{
  let r=await fetch('/api/rne-master',{method:'POST',headers:{'Content-Type':'application/json'},
       body:JSON.stringify({job_id:editing.id,stats:!!stats})}),d=await r.json();
  if(d.ok){renderMaster(d.master);return d}
  renderMaster(null);return null;
 }catch{renderMaster(null);return null}
}
/* 実績。条件ごとの平均だけを見せる。速い順に並べれば「どれが効いたか」は数字で分かる。 */
function renderRneStats(st){
 let box=$('#m-stats-body');if(!box)return;
 if(!st||!st.total){box.innerHTML='';inspEmpty('stats',false);inspState('stats','—','');return}
 inspEmpty('stats',true);
 let g=st.groups||{};
 // 見比べになるのは、値が2つ以上ある条件だけ。1つしか無いものはカードにせず、
 // 「この記録はどういう条件で取ったか」として1行にまとめる（並べても比較にならないため）。
 let keys=Object.keys(g).filter(k=>(g[k].items||[]).length);
 let multi=keys.filter(k=>g[k].items.length>1||k==='how');
 let single=keys.filter(k=>!multi.includes(k));
 let cards=multi.map(k=>{
  let it=g[k].items||[];
  return `<article class="rs-card"><header><b>${E(g[k].label)}</b><small>速い順</small></header>`
   +it.map(x=>`<div class="rs-row"><span>${E(x.key||'—')}</span><b>${fmtSeconds(x.avg)}</b>`
     +`<small>${x.runs}回 / 最短 ${fmtSeconds(x.min)} 最長 ${fmtSeconds(x.max)}</small></div>`).join('')
   +`</article>`;
 }).join('');
 box.innerHTML=`<div class="rs-sum"><b>記録 ${st.total}件</b><span>うち成功 ${st.ok}件</span>`
  +(single.length?`<em class="rs-fixed">${single.map(k=>`${E(g[k].label)}: ${E(g[k].items[0].key||'—')}`).join(' / ')}</em>`:'')
  +`</div>`
  +`<div class="rs-cards">${cards}</div>`
  +`<details class="rs-list"><summary>1回ごとの記録（新しい順に ${(st.runs||[]).length}件）</summary>`
  +`<div class="rs-table">${(st.runs||[]).map(r=>`<div class="rs-line ${r.status==='ok'?'':'is-ng'}">`
     +`<time>${E(String(r.finished_at||'').replace('T',' '))}</time>`
     +`<span>${E(r.how||'分割なし')}</span><b>${r.elapsed?fmtSeconds(r.elapsed):'—'}</b>`
     +`<small>${r.rows?Number(r.rows).toLocaleString()+'件':''}${r.row_axis?' / 軸 '+E(r.row_axis):''}`
     +`${r.host?' / '+E(r.host):''}</small></div>`).join('')}</div></details>`;
 inspState('stats',`${st.total}件`,'ok');
}
async function loadRneStats(){
 let d=await loadMaster(true);
 renderRneStats(d?.stats);
}
if($('#m-stats-reload'))$('#m-stats-reload').onclick=loadRneStats;
/* 裏で走っているものを、どの画面からでも見えるようにする。
   調べものも影実行も画面を閉じても続くので、走っていることが分からないと
   「終わったのか、始まってすらいないのか」を確かめる手立てが無くなる。 */
let bgTasks=[],bgTimer=null;
function renderBgTasks(){
 let box=$('#bg-task');if(!box)return;
 if(!bgTasks.length){box.hidden=true;return}
 let t=bgTasks[0],more=bgTasks.length-1;
 box.hidden=false;
 $('#bg-task-title').textContent=t.title+(more>0?` ほか${more}件`:'');
 $('#bg-task-sub').textContent=`${t.rne||t.job||'対象不明'} / ${Math.round(t.percent||0)}% / 経過 ${fmtSeconds(t.elapsed||0)}`;
 box.title=bgTasks.map(x=>`${x.title}: ${x.rne||x.job||'—'} ${Math.round(x.percent||0)}%\n${x.stage||''}`).join('\n\n');
}
async function loadBgTasks(){if(appExiting)return;
 try{
  let d=await fetch('/api/background-tasks',{cache:'no-store'}).then(r=>r.json());
  bgTasks=d.tasks||[];
 }catch{bgTasks=[]}
 renderBgTasks();
}
if($('#bg-task'))$('#bg-task').onclick=()=>{
 let t=bgTasks[0];if(!t)return;
 let j=t.job_id&&cfg?.jobs?.find(x=>x.id===t.job_id);
 if(!j)return toast(`${t.title}: ${t.rne||t.job||''} ${t.stage||''}`);
 if($('#editor')?.open&&String(editing?.id)===String(j.id))return setEditorTab('inspect');
 if($('#editor')?.open)$('#editor').close();
 openEditor(j);setEditorTab('inspect');inspGo(t.type==='trial'?'trial':'read');
};
bgTimer=setInterval(loadBgTasks,2000);loadBgTasks();
/* ==== 失敗の知らせ ==========================================================
   自動実行は誰も見ていない時間に走る。これまでは失敗しても記録が残るだけで、
   画面を開いて実績欄を見るまで気づけなかった。上の帯に常設の印を出し、
   押せば何が起きたか・いつ取り直すかが分かるようにする。 */
const ALERT_KIND={error:['失敗','ab-error'],warn:['注意','ab-warn'],info:['お知らせ','ab-info'],update:['新しい版','ab-info']};
let alertState={alerts:[],retries:[]};
// 取り直しを待つ対象の数（1つの予約に、いくつもの対象が入る）
const retryJobs=()=>new Set((alertState.retries||[]).flatMap(r=>r.jobs||[])).size;
async function loadAlerts(){if(appExiting||!$('#alert-badge'))return;
 try{alertState=await fetch('/api/alerts',{cache:'no-store'}).then(r=>r.json());paintAlertBadge();if($('#alert-dialog')?.open)renderAlerts()}catch{}
}
// 失敗している対象があれば、その数（一覧の「失敗」と同じ数）。もう直っていれば、読んでいない知らせの数
function paintAlertBadge(){
 let box=$('#alert-badge'),d=alertState,n=d.count||0,waiting=retryJobs();if(!box)return;
 box.hidden=!n&&!waiting;if(box.hidden)return;
 let [word,tone]=ALERT_KIND[d.worst]||ALERT_KIND.info,bad=d.worst==='error'?failedCount():0;
 box.className='ctl alert-badge '+tone;
 $('#alert-title').textContent=bad?`失敗 ${bad}件`:n?`${d.worst==='error'?'知らせ':word} ${n}件`:'取り直し待ち';
 $('#alert-sub').textContent=waiting?(n?`${waiting}件は取り直し待ち`:`${waiting}件`):'';
}
function renderAlerts(){
 let r=alertState.retries||[],rb=$('#alert-retry');
 if(rb){
  rb.hidden=!r.length;
  rb.innerHTML=r.length?`<b>取り直しを待っています（${retryJobs()}件）</b>`
   +r.map(x=>`<div class="ar-line"><span>${E(x.jobs.join('・'))}</span><time>${E(String(x.due_at).replace('T',' '))} に実行</time><em>${x.attempt}回目</em></div>`).join('')
   +`<button type="button" id="alert-cancel-retry" class="secondary">取り直しをやめる</button>`:'';
  let btn=$('#alert-cancel-retry');
  if(btn)btn.onclick=async()=>{await fetch('/api/retries/cancel',{method:'POST'});toast('取り直しの予約を取り消しました');loadAlerts()};
 }
 // 重いものが上、同じ重さなら新しいものが上。溜まったときに「何が壊れているか」を
 // 探させない（このアプリの他の一覧と同じ並べ方）。
 let rank={error:0,warn:1,update:2,info:3};
 let list=$('#alert-list'),items=(alertState.alerts||[]).map((x,i)=>[rank[x.kind]??9,-i,x])
   .sort((a,b)=>a[0]-b[0]||a[1]-b[1]).map(x=>x[2]);
 if(!list)return;
 list.innerHTML=items.length?items.map(x=>{
  let [word,tone]=ALERT_KIND[x.kind]||ALERT_KIND.info;
  return `<div class="al-row is-${E(tone.replace('ab-',''))}"><i>${E(word)}</i><div><b>${E(x.title)}</b>`
   +`<small>${E(x.detail)}</small><time>${E(String(x.at).replace('T',' '))}</time></div></div>`}).join('')
  :'<p class="ri-note">未確認の知らせはありません。</p>';
}
if($('#alert-badge'))$('#alert-badge').onclick=()=>{renderAlerts();$('#alert-dialog')?.showModal()};
if($('#alert-close'))$('#alert-close').onclick=()=>$('#alert-dialog').close();
if($('#alert-close-foot'))$('#alert-close-foot').onclick=()=>$('#alert-dialog').close();
if($('#alert-clear'))$('#alert-clear').onclick=async()=>{
 await fetch('/api/alerts/ack',{method:'POST',headers:{'Content-Type':'application/json'},body:'{}'});
 await loadAlerts();renderAlerts();toast('確認済みにしました');
};
setInterval(loadAlerts,5000);loadAlerts();
/* ==== データの鮮度 ==========================================================
   読み手にとっていちばん大事なのは「このファイルはいつのデータか」。これまでは
   対象一覧の実績欄に散っていて、まとめて見る場所が無かった。いまは一覧を状態で区切って見せる（JOB_STATE・listRows）。 */
async function loadFreshness(){if(appExiting)return;
 try{
  let d=await fetch('/api/freshness',{cache:'no-store'}).then(r=>r.json());
  // 一覧の色・言葉・区切り・件数は、すべてここの判定から作る（同じ事実に2つの答えを出さない）
  freshInfo=Object.fromEntries((d.items||[]).map(x=>[x.id,x]));freshReady=true;
  applyScheduleCells();syncSections();paintAlertBadge();
 }catch{}
}
setInterval(loadFreshness,60000);
/* ==== 実績の推移 ============================================================
   run_history に2000件ぶん溜まっているのに、これまではカレンダーの実施記録に
   しか使っていなかった。「件数が急に減った」「だんだん遅くなっている」は、
   並べてみないと気づけない。 */
function sparkline(values,w=210,h=34){
 let v=values.filter(x=>typeof x==='number');
 if(v.length<2)return '';
 let lo=Math.min(...v),hi=Math.max(...v),span=(hi-lo)||1;
 let pts=v.map((x,i)=>`${(i/(v.length-1)*w).toFixed(1)},${(h-((x-lo)/span)*(h-4)-2).toFixed(1)}`);
 return `<svg class="spark" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" aria-hidden="true">`
  +`<polyline points="${pts.join(' ')}"/><circle cx="${pts[pts.length-1].split(',')[0]}" cy="${pts[pts.length-1].split(',')[1]}" r="2.4"/></svg>`;
}
function trendLine(label,unit,vals,sp){
 if(vals.filter(x=>typeof x==='number').length<2)return '';
 let ch=sp?.change;
 let tone=ch==null?'':Math.abs(ch)<10?'is-flat':ch>0?'is-up':'is-down';
 return `<div class="tr-row"><div class="tr-cap"><b>${E(label)}</b>`
  +`<span>${Number(sp.first).toLocaleString()}${E(unit)} → ${Number(sp.last).toLocaleString()}${E(unit)}</span>`
  +(ch==null?'':`<em class="${tone}">${ch>0?'+':''}${ch}%</em>`)+`</div>${sparkline(vals)}</div>`;
}
async function loadJobTrend(id){
 let box=$('#m-trend');if(!box||!id)return;
 box.innerHTML='<p class="ri-note">読み込み中…</p>';
 try{
  let d=await fetch('/api/job-trend/'+encodeURIComponent(id),{cache:'no-store'}).then(r=>r.json());
  let items=d.items||[];
  if(items.length<2){box.innerHTML='<p class="ri-note">実績がまだ2回ぶんありません。何回か実行すると、件数と所要の推移が出ます。</p>';return}
  let lines=trendLine('件数','件',items.map(x=>x.rows),d.rows_spread)+trendLine('所要','秒',items.map(x=>x.seconds),d.seconds_spread);
  let why=scheduleInfo[id]?.last_status==='failed'?failCause({id}):null;      // 最後が失敗なら、理由も言う
  box.innerHTML=`<div class="tr-head"><b>直近${items.length}回の推移</b>`
   +(d.failed?`<span class="rp-flag ng">失敗 ${d.failed}回</span>`:'<span class="tr-ok">すべて成功</span>')+`</div>`
   +(why?`<p class="tr-why">${causeHtml(why,true)}</p>`:'')
   +(lines?lines+`<small class="tr-note">いちばん右が最新です。件数が急に減った・だんだん遅くなっている、はここで気づけます。</small>`
    :'<small class="tr-note">成功した実行が2回たまると、件数と所要の推移の図が出ます。</small>');
 }catch{box.innerHTML='<p class="ri-ng">実績を読めませんでした。</p>'}
}
function inspEmpty(name,hide){let e=document.querySelector(`.ip-empty[data-empty="${name}"]`);if(e)e.hidden=!!hide}
/* 対象を開き直すたびに白紙へ戻す。前に開いていた対象の調査結果が残っていると、
   どのRNEを見ているのか分からなくなる（同じ内容がどのRNEでも出る、の原因）。 */
function inspReset(){
 Object.keys(INSP_TASK).forEach(k=>{inspTaskStop(k);inspTaskRender[k]=null});
 let ms=$('#m-master-state');if(ms){ms.className='master-state';ms.textContent='確認中'}
 let sb=$('#m-stats-body');if(sb)sb.innerHTML='';
 let tb=$('#m-rne-inspect-result');if(tb){tb.hidden=true;tb.innerHTML=''}
 let sr=$('#m-split-trial-result');if(sr){sr.hidden=true;sr.innerHTML=''}
 ['#m-rne-detail-result','#m-column-plan-result','#m-row-split-result']
  .forEach(id=>{let e=$(id);if(e)e.innerHTML='<p class="ri-note">「RNEを調査」を実行すると、ここに出ます。</p>'});
 $$('.ri-fold').forEach(f=>{f.open=false;f.classList.remove('is-ok','is-ng');
  let e=f.querySelector('.rf-state');if(e){e.textContent='未取得';e.className='rf-state'}});
 $$('.ip-empty').forEach(e=>e.hidden=false);
 inspPlan={column:null,row:null};
 inspState('read','未実行');inspState('trial','未実行');
 if(allinTimer){clearInterval(allinTimer);allinTimer=null}
 ['#allin-state','#allin-result'].forEach(id=>{let e=$(id);if(e){e.hidden=true;e.innerHTML=''}});
 tmReset();allinResume();
 renderInspTarget();
 inspGo('read');
}
/* いまどのRNEを調べているのかを、手順1の先頭に必ず出す。ここが空だと、
   どの対象の画面なのかが結果からしか分からない。 */
function renderInspTarget(){
 let box=$('#m-insp-target');if(!box)return;
 if(!editing){box.className='insp-target';box.textContent='対象を確認中';return}
 let saved=!!(editing.id&&cfg?.jobs?.some(j=>j.id===editing.id));
 let path=($('#m-rne-path')?.value||editing.rne_path||'').trim();
 let name=path.split(/[\\/]/).pop()||editing.rne||'（未設定）';
 box.className='insp-target'+(saved?'':' is-draft');
 box.innerHTML=`<i class="it-badge">調査対象</i><b>${E(name)}</b><span>${E(editing.name||'')}</span>`
  +`<code title="${E(path)}">${E(path||'RNEのパスが未設定です')}</code>`
  +(saved?'':'<em class="it-draft">未保存 ― 先に「設定を反映」を押してください</em>');
}
/* 「どの分け方を、どの片数で、どの軸で測るか」を選ぶ場所は、手順2の測定パネル
   ただ1か所にした（tm-*）。以前はここに「方式」「測るもの」「分割数」を持つ
   別の一式があり、まとめて測るのと設定が二重にあったため、片方だけ直して
   走らせると結果が食い違っていた。 */
$$('.insp-step').forEach(b=>b.onclick=()=>{
 let k=b.dataset.istep;inspGo(k);
 if(k==='run')loadRuntimeSplit();
 if(k==='read')loadMaster(false);
 if(k==='stats')loadRneStats();
});

/* RNEの中身を調べる：管理ポイント（行の軸）とデータ項目（出力される列）をまとめて見せる。
   時間管理ポイントの検出は「抽出期間」タブ側の目的に絞ってあるので、RNE全体の把握はこちらで行う。 */
// RNEを1回で調べ切る。終わったら控えの状態と、手順2〜4の中身をまとめて出し直す。
if($('#m-rne-inspect-all'))$('#m-rne-inspect-all').onclick=()=>inspTaskRun('all',
  {job_id:editing?.id,rne_path:$('#m-rne-path')?.value||'',job_name:editing?.name||'',
   parts:Number($('#m-row-parts')?.value||2)||2,probe:!!$('#m-row-probe')?.checked,
   ...axisChoice()},renderInspectAll);
function renderInspectAll(d){
 let rb=$('#m-rne-inspect-result');if(rb)rb.hidden=false;
 let steps=d.steps||[];
 let head=d.ok?'<p class="ri-ok">RNEの調査が終わりました。控えとして保存しています。</p>'
  :`<p class="ri-ng">一部が読めませんでした。</p><p class="ri-note">${E(d.error||'')}</p>`;
 if(rb)rb.innerHTML=head
  +`<div class="ri-chips">${steps.map(x=>`<span class="ri-chip${x.ok?'':' unnamed'}">${E(x.title)}`
    +`<em>${x.ok?'OK':'NG'} / ${fmtSeconds(x.elapsed)}</em></span>`).join('')}</div>`
  +(steps.some(x=>!x.ok)?`<p class="ri-note">${steps.filter(x=>!x.ok).map(x=>E(x.title+': '+x.error)).join('<br>')}</p>`:'')
  +`<p class="ri-note">この控えは<b>RNEファイルが変わるまで</b>そのまま使えます。影実行でも本番の実行でも、同じ内容を読み直しません。</p>`;
 if(d.master)renderMaster(d.master); else loadMaster(false);
 // 手順2〜4の中身も、いま読んだ結果で出し直す（押し直させない）。
 if(d.read?.ok)try{renderRneInspect(d.read)}catch{}
 if(d.column?.ok)try{renderColumnPlan(d.column)}catch{}
 if(d.row?.ok)try{renderRowPlan(d.row)}catch{}
 // 調べ終わったら、測定パネルの「選べる／選べない」をサーバーに引き直させる。
 // 画面側で推測して選択肢を開けると、走らせてから断られる形に戻ってしまう。
 tmLoadOptions(true);
 loadRuntimeSplit();
}
function renderRneInspect(d){
 let rb=$('#m-rne-detail-result');
 try{
  if(rb)rb.hidden=false;
  if(!d.ok){if(rb)rb.innerHTML=`<p class="ri-ng">RNEを読み取れませんでした。</p><p class="ri-note">${E(d.error||'')}</p>`;inspEmpty('read',true);inspState('read','読み取れません','ng');return}
  let cps=d.points||[],tps=d.time_points||[],items=d.data_items||[],cols=d.output_columns||[];
  let cards=[
   `<div class="ri-card"><span>出力される列</span><b>${cols.length||'—'}</b><small>${cols.length?'直近の出力ファイルの見出し':'未取得'}</small></div>`,
   `<div class="ri-card"><span>管理ポイント</span><b>${cps.length}</b><small>うち時間型 ${tps.length}</small></div>`,
   `<div class="ri-card"><span>データ項目</span><b>${items.length}</b><small>条件・データ欄（参考値）</small></div>`];
  let body=`<div class="ri-cards">${cards.join('')}</div>`;
  if(cols.length)body+=`<details class="ri-list" open><summary>出力される列の一覧（${cols.length}件）</summary><div class="ri-chips">${cols.map(x=>`<span class="ri-chip">${E(x)}</span>`).join('')}</div></details>`;
  else if(d.output_column_error)body+=`<p class="ri-note">列名: ${E(d.output_column_error)}</p>`;
  if(cps.length)body+=`<details class="ri-list"><summary>管理ポイントの一覧（${cps.length}件）</summary><div class="ri-chips">${cps.map(x=>`<span class="ri-chip${x.is_time?' istime':''}">${E(x.name)}<em>${E(x.location)}・${E(x.type_name)}</em></span>`).join('')}</div></details>`;
  if(d.duplicates?.length)body+=`<p class="ri-ng">同じ名前の列が ${d.duplicates.length} 件あります</p>`
   +`<div class="ri-chips">`+d.duplicates.map(x=>`<span class="ri-chip unnamed">${E(x.name)}<em>${x.count}回</em></span>`).join('')+`</div>`
   +`<p class="ri-note">通常の実行には影響しませんが、この状態では列分割は行えません。RNE側で列名を分けてください。</p>`;
  body+=`<p class="ri-note">「出力される列」は直近の出力ファイルから読んだ確実な一覧です。「データ項目」はRNEから直接数えた参考値で、公式マニュアルに記載のない関数を使っているため一致しないことがあります。</p>`;
  if(rb)rb.innerHTML=body;
  inspEmpty('read',true);
  inspState('read',`出力${cols.length||'—'}列 · 管理${cps.length} · 項目${items.length}`,'ok');
 }catch(x){if(rb){rb.hidden=false;rb.innerHTML=`<p class="ri-ng">解析中にエラーが発生しました。</p>`}inspEmpty('read',true);inspState('read','エラー','ng')}
}

/* 列の分割可否を調べる。分割で本当に効果が出るかは「分割して取得できる列」が何本あるかで決まるので、
   実装を進める前にこの数字だけを先に出せるようにしている。 */
const SOURCE_LABEL={cache:'保存済みの列定義',output:'直近の出力ファイル',probe:'1行だけの問い合わせ'};
function renderColumnPlan(d){
 let rb=$('#m-column-plan-result');
 try{
  if(rb)rb.hidden=false;
  if(!d.ok){if(rb)rb.innerHTML=`<p class="ri-ng">調べられませんでした。</p><p class="ri-note">${E(d.error||'')}</p>`;inspEmpty('column',true);inspFind('column','列 調べられません','ng');return}
  let rem=d.removable_count||0,fix=d.fixed_count||0;
  let total=(rem+fix)||d.column_count||0;
  let pct=total?Math.round(rem/total*100):0;
  // 3つ目の要素は良し悪し。以前ここで未定義の変数を見ていて、押すたびに必ず例外になり
  // 「調査中にエラーが発生しました」しか出ていなかった（1.37.0で修正）。
  let verdict=!total?['判定できず','列を数えられませんでした',false]
   :rem<2?['分割の効果は見込めません',`分割して取得できる列が ${rem} 本しかありません`,false]
   :pct<30?['効果は限定的です',`分割できるのは全体の ${pct}% です。残り ${fix} 本は全パートに必ず含まれます`,false]
   :['分割の効果が見込めます',`${rem} 本を分けられます（全体の ${pct}%）。${fix} 本は全パートに残り、結合キーになります`,true];
  let body=`<div class="ri-cards">`
   +`<div class="ri-card"><span>列の合計</span><b>${total}</b><small>${d.basis==='layout'?'RNEから直接数えた値':E(SOURCE_LABEL[d.source]||d.source||'—')}</small></div>`
   +`<div class="ri-card"><span>分割できる列</span><b>${rem}</b><small>データ項目（削除可）</small></div>`
   +`<div class="ri-card"><span>必ず残る列</span><b>${fix}</b><small>管理ポイント由来</small></div>`
   +`<div class="ri-card"><span>分割可能な割合</span><b>${pct}%</b><small>所要 ${d.elapsed}秒</small></div></div>`
   +`<p class="${verdict[2]&&!d.incompatible?'ri-ok':'ri-ng'}">${E(verdict[0])}</p><p class="ri-note">${E(verdict[1])}</p>`;
  if(d.recommended_parts>1)body+=`<p class="ri-note">推奨する分割数: ${d.recommended_parts}（見込み ${d.predicted_gain}倍）</p>`;
  let pf=d.payload;
  if(pf&&pf.unit==='bytes'&&pf.total){
   let fx=Math.round(pf.fixed_share*100);
   body+=`<p class="ri-note"><b>データ量の内訳</b>: 全パートに複製される固定列 ${fx}% ／ 分割できる列 ${100-fx}%。`
    +`何分割しても1パートは最低 ${fx}% を運ぶため、これが短縮の限界です。`
    +`RNEで固定列（管理ポイント）を減らすほど、分割が効くようになります。</p>`;
   let rows=(d.gain_detail||[]).filter(x=>x.parts>1)
     .map(x=>`<span class="ri-chip">${x.parts}分割<em>1パート ${Math.round(x.transfer_ratio*100)}% / 見込み ${x.predicted}倍</em></span>`).join('');
   if(rows)body+=`<div class="ri-chips">${rows}</div>`;
  }
  if(d.anchors?.length)body+=`<p class="ri-note">行をつなぎ留める錨の列: ${d.anchors.map(E).join('、')}（全行の ${Math.round((d.anchor_coverage||0)*100)}% を覆えます）</p>`;
  let lk=d.link||{},useful=d.useful_parts;
  if(lk.headroom){
   let ok=useful>1;
   body+=`<div class="ri-cards">`
    +`<div class="ri-card"><span>回線の上限</span><b>${lk.capacity_kbs}</b><small>KB/s（実測の最大）</small></div>`
    +`<div class="ri-card"><span>直近の単一速度</span><b>${lk.base_kbs}</b><small>KB/s（分割なし1本）</small></div>`
    +`<div class="ri-card"><span>伸びしろ</span><b>${lk.headroom}x</b><small>上限 ÷ 単一速度</small></div>`
    +`<div class="ri-card"><span>有効な分割数</span><b>${useful}</b><small>回線から見た上限</small></div></div>`
    +`<p class="${ok?'ri-ok':'ri-ng'}">${ok?`回線に余地があります。${useful}分割まで意味があります`:'回線に余地がありません。今は分割しても速くなりません'}</p>`
    +`<p class="ri-note">1本ですでに ${lk.base_kbs} KB/s 出ており、回線の上限は約 ${lk.capacity_kbs} KB/s です。`
    +`本数を増やしても合計は ${lk.headroom} 倍までしか伸びないため、各パートが運ぶ量（${Math.round((d.gain_detail||[]).find(x=>x.parts===2)?.transfer_ratio*100||0)}%）を下回れません。`
    +`回線が空いている時間帯は伸びしろが大きくなり、同じRNEでも結果が変わります。</p>`
    +`<p class="ri-note">実測: ${lk.points.map(p=>`${p.parts}本 単一${p.base_kbs}→合計${p.aggregate_kbs} KB/s（${p.sigma}倍）`).join(' / ')}</p>`;
  }else if(pf&&pf.unit==='bytes'){
   body+=`<p class="ri-note">分割が得になるかは回線の空き具合で決まります。影実行を1回行うと、回線の上限と伸びしろを実測して表示します。</p>`;
  }
  if(d.layout?.condition?.length)body+=`<p class="ri-note">ほかに条件欄のデータ項目が ${d.layout.condition.length} 件あります（絞り込み用で、出力の列にはなりません）。</p>`;
  if(d.column_count)body+=`<p class="ri-note">出力の並び順は ${E(SOURCE_LABEL[d.source]||d.source)} から ${d.column_count} 列ぶん取得済みです（結合時の列順に使います）。</p>`;
  if(d.probe?.downloaded_rows!=null)body+=`<p class="ri-note">1行だけの問い合わせ: ${d.probe.downloaded_rows}行 / ${d.probe.size}バイト / ${d.probe.elapsed}秒（全体は ${d.probe.total_rows} 行）</p>`;
  (d.notes||[]).forEach(n=>body+=`<p class="ri-note">${E(n)}</p>`);
  if(d.classify_error)body+=`<p class="ri-note">分類エラー: ${E(d.classify_error)}</p>`;
  if(rem)body+=`<details class="ri-list"><summary>分割して取得できる列（${rem}件）</summary><div class="ri-chips">${d.removable.map(x=>`<span class="ri-chip">${E(x)}</span>`).join('')}</div></details>`;
  if(fix)body+=`<details class="ri-list"><summary>全パートに必ず残る列（${fix}件）</summary><div class="ri-chips">${d.fixed.map(x=>`<span class="ri-chip istime">${E(x)}</span>`).join('')}</div></details>`;
  if(rb)rb.innerHTML=body;
  renderRuntimeSplit(d.runtime_split);
  inspEmpty('column',true);
  inspFind('column',rem<2?`列 分割不可（${rem}本）`:`列 ${rem}/${total}本を分割可`,rem<2?'ng':'ok');
 }catch(x){if(rb){rb.hidden=false;rb.innerHTML=`<p class="ri-ng">調査中にエラーが発生しました。</p>`}inspEmpty('column',true);inspFind('column','列 エラー','ng')}
}

/* 分割の効果を試す（影実行）。分割あり・なしを続けて実行し、結合結果をバイト比較する。
   出力ファイルは更新しない。速いかどうかは実測でしか分からないため、判断材料をここで作る。 */
/* 影実行は数分かかるため、開始だけして裏で走らせる。画面は閉じてもよく、
   実行中もログ・診断など他の機能をそのまま使える。進み具合は結果欄に出す。 */
/* 影実行のログを、モーダルの中でそのまま追えるようにする。
   「ログ・診断」タブへ行き来しなくても、走らせながら見て、そのままコピーできる。
   絞り込みと行数の上限はサーバー側でかけるので、実行中に何度読んでも重くならない。 */
let ilogText='',ilogTimer=null,ilogBusy=false;
function ilogOpen(){return !!$('#insp-log')?.open}
function ilogLineHtml(x){
 return `<div class="log-line ${logLevel(x)}${x.includes('LOG_DEDUP')?' dedup':''}">${E(x)}</div>`;
}
/* ログを「ユーザーの操作」単位でまとめる。1回の操作で何十行も出るので、
   そのまま並べると、どこからどこまでが1つの操作なのかが読み取れない。
   操作の始まりになる印を決めておき、次の印までを1かたまりとして畳む。 */
const LOG_ACTIONS=[
 [/処理開始 trigger=/,       '実行'],
 [/SPLIT_TRIAL_START /,      '影実行（速さを測る）'],
 [/INSPECT_TASK_START /,     '調べもの'],
 // ROW_AXES / COLUMN_WEIGHTS などは操作の途中で出る。ここで切ると1つの操作が分かれてしまう。
 // 区切りにするのは「利用者が押した瞬間」に出る印だけ。
 [/設定保存 job=/,           '設定の保存'],
 [/APP_START /,              'アプリの起動'],
];
function logActionOf(line){
 for(let [re,label] of LOG_ACTIONS)if(re.test(line))return label;
 return '';
}
function logActionTitle(line,label){
 // 何に対する操作かが分かるよう、対象名かRNE名を添える
 let m=line.match(/(?:job|rne)=([^\s]+)/);
 let who=m?m[1].split(/[\\/]/).pop():'';
 return label+(who?`： ${who}`:'');
}
function logActionHtml(lines){
 let groups=[],cur=null;
 for(let line of lines){
  let label=logActionOf(line);
  if(label||!cur){
   cur={title:label?logActionTitle(line,label):'その他',at:line.slice(0,19),lines:[]};
   groups.push(cur);
  }
  cur.lines.push(line);
 }
 // 新しい操作を上に出す。いま見たいのはたいてい直前の操作。
 return groups.slice().reverse().map((g,i)=>{
  let bad=g.lines.filter(x=>x.includes('[ERROR]')).length,
      warn=g.lines.filter(x=>x.includes('[WARNING]')).length;
  return `<details class="ilog-act${bad?' has-error':(warn?' has-warn':'')}" ${i===0?'open':''}>`
   +`<summary><b>${E(g.title)}</b><span>${E(g.at)}</span>`
   +`<em>${g.lines.length}行${bad?` · エラー${bad}`:''}${warn?` · 警告${warn}`:''}</em></summary>`
   +g.lines.map(ilogLineHtml).join('')+`</details>`;
 }).join('');
}
async function ilogLoad(scroll=false){
 let box=$('#ilog-body');if(!box||ilogBusy)return;
 ilogBusy=true;
 try{
  let q=new URLSearchParams({limit:'400',filter:$('#ilog-filter')?.value||'split',q:$('#ilog-q')?.value||''});
  let d=await fetch('/api/log?'+q).then(r=>r.json());
  ilogText=d.text||'';
  let lines=ilogText?ilogText.split(/\r?\n/):[];
  box.innerHTML=lines.length
   ?(($('#ilog-group')?.value||'flat')==='action'?logActionHtml(lines):lines.map(ilogLineHtml).join(''))
   :'<p class="ri-note">この条件に当てはまるログはありません。</p>';
  let c=$('#ilog-count');
  if(c)c.textContent=lines.length?`${lines.length}行 / 全${Number(d.total||0).toLocaleString()}行`:'該当なし';
  if(scroll)box.scrollTop=box.scrollHeight;
 }catch{if(box)box.innerHTML='<p class="ri-ng">ログを読めませんでした。</p>'}
 finally{ilogBusy=false}
}
// 実行中は勝手に追いかける。止まったら追いかけるのもやめる（無駄に読みに行かない）。
function ilogFollow(running){
 let want=running&&ilogOpen()&&!!$('#ilog-follow')?.checked;
 if(want&&!ilogTimer){ilogTimer=setInterval(()=>ilogLoad(true),2000);ilogLoad(true)}
 if(!want&&ilogTimer){clearInterval(ilogTimer);ilogTimer=null}
}
if($('#ilog-group'))$('#ilog-group').onchange=()=>ilogLoad(false);
if($('#insp-log'))$('#insp-log').ontoggle=()=>{if(ilogOpen())ilogLoad(true);else ilogFollow(false)};
if($('#ilog-reload'))$('#ilog-reload').onclick=()=>ilogLoad(true);
if($('#ilog-filter'))$('#ilog-filter').onchange=()=>ilogLoad(true);
if($('#ilog-q'))$('#ilog-q').oninput=()=>{clearTimeout($('#ilog-q')._t);$('#ilog-q')._t=setTimeout(()=>ilogLoad(true),300)};
if($('#ilog-follow'))$('#ilog-follow').onchange=()=>ilogFollow(!!splitTrialTimer);
if($('#ilog-copy'))$('#ilog-copy').onclick=()=>textToClipboard(ilogText,'表示中のログをコピーしました');
if($('#ilog-copy-all'))$('#ilog-copy-all').onclick=async()=>{
 let d=await fetch('/api/log?limit=5000&filter=all').then(r=>r.json());
 textToClipboard(d.text||'','ログ全文をコピーしました');
};
// 消すのは絞り込んだ分ではなく実行ログ全体。取り返しがつかないので必ず確認する。
if($('#ilog-clear'))$('#ilog-clear').onclick=async()=>{
 if(!confirm('実行ログを消去しますか？（表示中の分だけでなく、ログ全体が消えます）'))return;
 let r=await fetch('/api/log/clear',{method:'POST'});
 if(r.ok){toast('ログを消去しました');ilogText='';await ilogLoad(true)}
 else toast('ログを消去できませんでした');
};

let splitTrialTimer=null;
const RUN_MODE_LABEL={auto:'自動',race:'競争させる',force:'常に分割',off:'使わない'};
const SHAPE_ICON={column:'列',row:'行',grid:'格'};
/* 手順3（本番の動作）は「次に実行したらどうなるか」の一枚板。読む順番を1つに決める。
     1行目 … 何をするか（これだけ読めば足りる）
     カード … 確認済みの形と実測。使うものに印を付ける
     脚注   … 設定と条件
   形を選ばせないのが既定。実測でいちばん速かった形をアプリが選ぶ。 */
function speedText(v){return v?Number(v).toFixed(2)+'倍':''}
function shapeCard(p){
 let ic=SHAPE_ICON[p.shape]||'列';
 let bits=[];
 if(p.pieces)bits.push(`${p.pieces}片を同時に`);
 if(p.axis)bits.push(`軸: ${p.axis}`);
 if(p.rows)bits.push(`${Number(p.rows).toLocaleString()}件で一致`);
 let note='';
 if(p.shape!=='column'&&p.axis_seconds)
  note=`軸の読み直し ${Number(p.axis_seconds).toFixed(1)}秒を含めた実力です`
      +(p.raw_speedup?`（読み直しを除けば ${speedText(p.raw_speedup)}）`:'');
 return `<article class="sp-card ${p.chosen?'is-used':''} ${p.stale?'is-stale':''}">
  <i class="sp-ic sp-${E(p.shape)}">${ic}</i>
  <div class="sp-main"><b>${E(p.how)}</b><span>${E(bits.join(' / '))}</span>${note?`<small>${E(note)}</small>`:''}</div>
  <div class="sp-num"><strong>${speedText(p.speedup)||'—'}</strong><small>${p.speedup?'速い':'速さの裏付けなし'}</small></div>
  <div class="sp-tag">${p.chosen?'<em class="sp-used">これを使います</em>':''}${p.stale?'<em class="sp-old">RNEが更新されました</em>':''}</div>
 </article>`;
}
function renderRuntimeSplit(rs){
 let box=$('#m-split-run-state');if(!box)return;
 if(!rs){
  box.className='split-run-state';
  box.innerHTML='<div class="sp-head"><b>まだ調べていません</b><span>「いまの判定を見る」を押すと、次に本番で実行したときどうなるかが出ます。</span></div>';
  inspState('run','—','');return;
 }
 let mode=RUN_MODE_LABEL[rs.mode]||rs.mode;
 let saved=rs.saved||[],fresh=saved.filter(p=>!p.stale);
 let head,chip,tone;
 if(rs.active){
  box.className='split-run-state is-on';
  if(rs.mode==='race'){
   head=`分割なし1本と<b>${E(rs.how)}</b>を同時に走らせ、先に終わった方を使います`;
   chip=`競争 · ${rs.how}`;
  }else{
   head=`<b>${E(rs.how)}</b>で取得します`+(rs.observed_speedup?` — 実測 <b>${speedText(rs.observed_speedup)}</b>速い`:'');
   chip=`${mode} · ${rs.how}`;
  }
  tone='ok';
 }else{
  box.className='split-run-state is-off';
  head=`<b>分割せず1本</b>で取得します`;
  chip=`${mode} · 分割しない`;tone='';
 }
 let why=rs.active?'':(rs.reason||'');
 let foot=[`動作: ${mode}`,`分け方: ${(rs.shapes||[]).find(x=>x.id===rs.shape)?.label||rs.shape}`,
           `単独実行で使えるライン: ${rs.budget}本`];
 if(rs.mode==='auto')foot.push(`「自動」が求める短縮: ${rs.min_speedup}倍以上`);
 if(rs.active&&rs.proven_at)foot.push(`裏付けを得た日時: ${rs.proven_at}`);
 box.innerHTML=`<div class="sp-head"><b>次に実行すると ${head}</b>${why?`<span class="sp-why">${E(why)}</span>`:''}</div>`
  +(saved.length?`<div class="sp-cards">${saved.map(shapeCard).join('')}</div>`
    :`<p class="sp-empty">確認済みの分け方はまだありません。手順2「速さの測定」で<b>結果が一致</b>すると、その形がここに並びます。`
     +`「自動」で使われるには、さらに <b>${rs.min_speedup}倍</b>以上の短縮が要ります。</p>`)
  +`<div class="sp-foot">${foot.map(x=>`<span>${E(x)}</span>`).join('')}</div>`;
 inspState('run',chip,tone);
 if(fresh.length>1&&rs.shape==='auto')
  box.insertAdjacentHTML('beforeend','<p class="sp-tip">確認済みの形が複数あります。「分け方: 自動」のままにしておけば、いちばん速かった形が使われます。</p>');
}
// 本番の動作を単独で更新する。調査や測定の副産物ではなく、いつでも今の判定を見に行ける。
async function loadRuntimeSplit(){
 if(!editing?.id)return;
 let btn=$('#m-split-refresh');if(btn)btn.disabled=true;
 try{
  let r=await fetch('/api/run-split-state',{method:'POST',headers:{'Content-Type':'application/json'},
       body:JSON.stringify({job_id:editing.id,split_mode:$('#m-split-mode')?.value||'auto',
                            split_shape:$('#m-split-shape')?.value||'auto'})}),d=await r.json();
  if(d.ok)renderRuntimeSplit(d.runtime_split);
  else toast(d.error||'判定を取得できませんでした');
 }catch{toast('判定を取得できませんでした')}
 finally{if(btn)btn.disabled=false}
}
if($('#m-split-refresh'))$('#m-split-refresh').onclick=loadRuntimeSplit;
if($('#m-split-shape'))$('#m-split-shape').onchange=loadRuntimeSplit;
if($('#m-split-mode'))$('#m-split-mode').onchange=loadRuntimeSplit;

/* 軸の決め方。調べずに決め打ちする道（表側#1・番号指定）と、調べてから選ぶ道（名前指定・
   偏りが少ないものを自動）の4通り。対象ごとに保存し、画面の無い本番の実行でも同じ軸を使う。 */
/* 「軸の決め方」は手順3（本番の動作）の1か所だけに置く。手順2で軸を選ぶのは
   「どの軸が速いかを測る」ためで、測った結果から「本番で使う」を押すと、ここへ
   名前で書き戻される。同じ設定を2か所に置いて同期させるのはやめた。 */
const AXIS_PICK=[{m:'#m-axis-mode',i:'#m-axis-index',n:'#m-axis-name',
                  iw:'#m-axis-index-wrap',nw:'#m-axis-name-wrap',h:'#m-axis-hint'}];
const AXIS_HINT={
 first:'表側の1番目を使います。明細のRNEなら必ず1本はあるので、調べずに分けられます。',
 index:'表側の指定番号を使います。調べずに分けられます。使えなければ1番目に戻ります。',
 name:'名前で指定します。番号が動いても追随します。先に手順1で「RNEを調査」を実行して候補を出してください。',
 balanced:'表側のうち、直近の出力で最も散らばっている軸を選びます。いちばん重い片が小さくなります。'};
function axisChoice(){
 return {row_axis_mode:$('#m-axis-mode')?.value||'first',
         row_axis_index:Number($('#m-axis-index')?.value||1)||1,
         row_axis_name:$('#m-axis-name')?.value||''};
}
function syncAxisPick(from){
 // どちらで変えても、もう一方へ写す
 let src=AXIS_PICK.find(x=>x.m===from)||AXIS_PICK[0];
 let m=$(src.m)?.value||'first',ix=Number($(src.i)?.value||1)||1,nm=$(src.n)?.value||'';
 AXIS_PICK.forEach(g=>{
  let sm=$(g.m);if(!sm)return;
  sm.value=m;
  if($(g.i))$(g.i).value=ix;
  if($(g.n)&&nm&&[...$(g.n).options].some(o=>o.value===nm))$(g.n).value=nm;
  if($(g.iw))$(g.iw).hidden=m!=='index';
  if($(g.nw))$(g.nw).hidden=m!=='name';
  if($(g.h))$(g.h).textContent=AXIS_HINT[m]||'';
 });
 if(editing){editing.row_axis_mode=m;editing.row_axis_index=ix;editing.row_axis_name=nm}
}
AXIS_PICK.forEach(g=>[g.m,g.i,g.n].forEach(id=>{
 let e=$(id);if(e)e.addEventListener('change',()=>{syncAxisPick(g.m);dirty()});
}));
// 調べた結果から、名前で選べる候補を作る（使える軸だけ・散らばりも見せる）
/* 控えの軸を、本番の「軸の決め方」と、測る候補へ同時に入れる。
   置き場所が2つあると、片方だけ空という食い違いが必ず起きる。 */
function fillAxesFromMaster(list){
 list=(list||[]).filter(x=>x&&x.name&&x.usable!==false);
 if(!list.length)return;
 fillAxisNames({axes:list.map(x=>({...x,usable:true,enough:true})),axis:null});
 tmFillAxes(list);
}
/* 調べ終わったら次に何をするのかを、その場に出す。手順の行き来を利用者に
   覚えさせない（測って終わり、では設定に結び付かない）。 */
/* この案内はいつも手順1の面に出る。行き先がこの面のときは、すぐ下にある操作ボタンを
   指すだけにして、同じ名前のボタンを2つ置かない。行き先が別の手順のときだけ、
   「◯◯をひらく」という移動のボタンを出す。移動と操作を同じ形にしていたため、
   どれが実際に走らせるボタンなのか分からなくなっていた（利用者からの指摘）。 */
function renderNextStep(m){
 let box=$('#insp-next');if(!box)return;
 let state=m?.state||'none',plans=(m?.plans||[]).length;
 // 行き先がこの面（read）なら、押すべきボタンの名前を文章で指す
 let here=(why,press,tone)=>{box.className='insp-next '+(tone||'');
  box.innerHTML=`<div class="in-main"><b>次にすること</b><span>${E(why)}</span></div>`
   +`<em class="in-here">下の「${E(press)}」</em>`};
 let go=(step,label,why,tone)=>{box.className='insp-next '+(tone||'');
  box.innerHTML=`<div class="in-main"><b>次にすること</b><span>${E(why)}</span></div>`
   +`<button type="button" class="in-go secondary" data-step="${step}">${E(label)}をひらく</button>`;
  let b=box.querySelector('.in-go');
  if(b)b.onclick=()=>{inspGo(step);if(step==='run')loadRuntimeSplit();if(step==='stats')loadRneStats()}};
 if(state==='missing'){
  box.className='insp-next is-ng';
  box.innerHTML='<div class="in-main"><b>次にすること</b><span>このRNEを開けないため、調査も実行もできません。パスを直してください</span></div>'
   +'<button type="button" class="in-go secondary" data-step="basic">入出力タブをひらく</button>';
  let b=box.querySelector('.in-go');if(b)b.onclick=()=>setEditorTab('basic');
  return;
 }
 if(state!=='fresh')return here('まずこのRNEを1回調べます。ここで読んだ内容を、以降の手順がそのまま使います','RNEを調査','is-todo');
 if(!plans)return go('trial','手順2「速さの測定」','調査は済んでいます。次は分け方ごとの速さを実測して、いちばん速い形を決めます','is-todo');
 return go('run','手順3「本番の動作」',`裏付けの取れた分け方が ${plans}通りあります。本番でどれを使うかを確かめてください`,'is-ok');
}
function fillAxisNames(d){
 let list=(d.axes||[]).filter(x=>x.usable&&x.enough);
 let cur=$('#m-axis-name')?.value||editing?.row_axis_name||'';
 let html=list.length?list.map(x=>{
  let b=x.balance,extra=b?` / 最多${Math.round(b.top_share*100)}%`:'';
  return `<option value="${E(x.name)}">${E(x.location)}#${x.index+1} ${E(x.name)}（${Number(x.category_count||0).toLocaleString()}種${extra}）</option>`;
 }).join(''):'<option value="">（使える軸がありません）</option>';
 AXIS_PICK.forEach(g=>{
  let sel=$(g.n);if(!sel)return;
  sel.innerHTML=html;
  if(cur&&list.some(x=>x.name===cur))sel.value=cur;
  else if(d.axis?.name)sel.value=d.axis.name;
 });
}
function renderRowPlan(d){
 let rb=$('#m-row-split-result');
 try{
  if(rb)rb.hidden=false;
  if(!d.ok){if(rb)rb.innerHTML=`<p class="ri-ng">調べられませんでした。</p><p class="ri-note">${E(d.error||'')}</p>`;inspEmpty('row',true);inspFind('row','行 調べられません','ng');return}
  if(rb)rb.innerHTML=rowSplitRender(d);
  fillAxisNames(d);
  tmFillAxes(d.axes);
  inspEmpty('row',true);
  let ax=d.axis;
  inspFind('row',ax?`行 ${d.parts}分割可（${ax.name}）`:'行 使える軸なし',ax?'ok':'ng');
 }catch(x){if(rb){rb.hidden=false;rb.innerHTML=`<p class="ri-ng">調査中にエラーが発生しました。</p>`}inspEmpty('row',true);inspFind('row','行 エラー','ng')}
}
// 行を絞れるのは管理ポイントだけ（出力される列に条件を付けても1行も絞れない）。
// どの軸が使えるかを、置かれている場所（表側／表頭／条件）ごとに出す。
function axisListHtml(d){
 let ax=d.axes||[],pick=d.axis;
 if(!ax.length){
  return `<p class="ri-ng">行を分けられる軸（管理ポイント）を読み取れませんでした</p>`
   +`<p class="ri-note">${E(d.axes_error||'このRNEには管理ポイントがありません')}</p>`;
 }
 let usable=ax.filter(x=>x.usable&&x.enough);
 let head=pick
  ?`<p class="ri-ok">「${E(pick.name)}」で ${d.parts}分割できます（${E(pick.location)}の${pick.index+1}番目 / ${E(pick.type_name)}）</p>`
   +`<p class="ri-note">${E(pick.reason)}。明細データの問い合わせなら<b>表側</b>に必ず軸があるので、`
   +`このRNEに限らず同じやり方で分けられます。直近の出力ファイルは要りません。</p>`
   +`<p class="ri-note"><b>ここに出ているのは、いま調べた時点の目安です。</b>`
   +`仕掛のように件数が動くものは、実行するころには値の顔ぶれが変わります。`
   +`実際の分割点は<b>実行する直前にもう一度読み直して、その場の値から決めます</b>`
   +`（値が足りなければ分割数もその場で下げます）。</p>`
  :`<p class="ri-ng">${d.parts}分割できる軸がありませんでした</p>`
   +`<p class="ri-note">${d.parts}種類以上の値を持つ管理ポイントか、期間が設定された時間型が要ります。</p>`;
 let rows=ax.map(x=>{
  let good=x.usable&&x.enough,me=pick&&x.location===pick.location&&x.index===pick.index;
  let val=x.is_time?`期間 ${E((x.period||{}).from||'?')}〜${E((x.period||{}).to||'?')}`
        :x.over8000?'値が8000件超'
        :(x.category_count!=null?`値 ${Number(x.category_count).toLocaleString()}種`:'値を読めません');
  return `<span class="ri-chip${me?' istime':(good?'':' unnamed')}">${me?'★ ':''}${E(x.location)}${x.index+1} ${E(x.name)}`
   +`<em>${E(x.type_name)} / ${val}${good?'':' / '+E(x.reason)}</em></span>`;
 }).join('');
 return head+`<div class="ri-chips">${rows}</div>`
  +`<p class="ri-note">★ が次に使う軸です。表側 → 表頭 → 条件 の順に、先頭から使える軸を選びます。`
  +`値は<b>サーバーのデータから読み込んで</b>数えています（${usable.length}本が使えます）。`
  +`<b>全値型</b>の軸は決まった値の一覧を持たないので、読み込ませてから数える必要があります。</p>`
  +(ax.some(x=>x.over8000)?`<p class="ri-note">「値が8000件超」と出ている軸は、DLLが一覧にできる上限`
     +`（NAVI_ERROR_OVER8000）を超えています。値の数が少ない別の軸を使います。</p>`:'')
  +(pick&&!pick.is_time&&(pick.categories||[]).length
    ?`<details class="ri-list"><summary>「${E(pick.name)}」の値（先頭 ${pick.categories.length}件）</summary>`
     +`<div class="ri-chips">${pick.categories.slice(0,60).map(v=>`<span class="ri-chip">${E(v)}</span>`).join('')}</div>`
     +`<p class="ri-note">これを ${d.parts}組へ順に配ります。組ごとの行数はサーバーに聞くまで分からないので、`
     +`偏りは実行後の行数で確かめます。</p></details>`:'');
}
function rowSplitRender(d){
 let b=d.breakdown||{},body=axisListHtml(d);
 // 行分割の見込み。行は重複しないので運ぶ量は増えず、転送は「回線の伸びしろ」の範囲で縮む。
 // サーバー側が縮むかは条件を付けて測るまで分からないので、縮まない場合と分割数ぶん縮む場合の幅で出す。
 let est=(()=>{
  if(!b.known)return {lo:'—',hi:'—'};
  let head=Math.max(1,Math.min(d.parts,(d.link&&d.link.headroom)||1));
  let tr=b.transfer_seconds/head;
  return {lo:(b.total/(b.server_seconds+tr)).toFixed(2),hi:(b.total/(b.server_seconds/d.parts+tr)).toFixed(2)};
 })();
 if(b.known){
  let srv=Math.round(b.server_share*100),dl=Math.round(b.download_share*100),fm=Math.round(b.format_share*100);
  body+=`<div class="ri-cards">`
   +`<div class="ri-card"><span>サーバー側で結果を作る</span><b>${b.server_seconds}s</b><small>全体の ${srv}%</small></div>`
   +`<div class="ri-card"><span>受信（回線）</span><b>${b.download_seconds}s</b><small>${dl}%${b.download_kbs?` · ${Math.round(b.download_kbs).toLocaleString()}KB/s`:''}</small></div>`
   +`<div class="ri-card"><span>整形・書き出し</span><b>${b.format_seconds}s</b><small>${fm}%${b.format_kbs?` · ${Math.round(b.format_kbs).toLocaleString()}KB/s`:''}</small></div>`
   +`<div class="ri-card"><span>${d.parts}分割の見込み</span><b>${est.lo}〜${est.hi}x</b><small>実行が縮まない〜分割数ぶん縮む</small></div></div>`
   +`<p class="ri-ok">行を分ければ、受信（${dl}%）と整形（${fm}%）はどちらも行数に比例して縮みます。`
   +`合わせて ${dl+fm}% です。サーバー側（${srv}%）も縮むかどうかが、測って確かめたい点です。</p>`
   +`<p class="ri-note">転送せずに問い合わせだけを実行した時間（${b.server_seconds}秒）が、サーバー側で結果を作るのにかかった時間です。`
   +`通常の実行（${b.execute}秒）との差 ${b.download_seconds}秒 が受信、そのあとの保存（${b.save}秒）が手元での整形です。`
   +`合計 ${b.total}秒 ／ ${Number(b.rows||0).toLocaleString()}行。この測定では1バイトも受信していません。</p>`
   +(b.format_kbs&&b.download_kbs?`<p class="ri-note">受信 ${Math.round(b.download_kbs)}KB/s に対し整形は ${Math.round(b.format_kbs)}KB/s。`
     +`整形は手元のCPU仕事なので、並列に走らせれば台数ぶん縮みます。受信は回線しだいです。</p>`:'');
 }else if(d.probe_error){
  body+=`<p class="ri-ng">所要時間の内訳を測れませんでした。</p><p class="ri-note">${E(d.probe_error)}</p>`;
 }else{
  body+=`<p class="ri-note">「所要時間の内訳も測る」を選ぶと、サーバー側で結果を作る時間と転送の時間を切り分けます（転送は発生しません）。行分割が効くかどうかは、その内訳でほぼ決まります。</p>`;
 }
 let cs=d.candidates||[];
 if(!cs.length){
  if(d.candidate_error)body+=`<p class="ri-note">列側の参考情報: ${E(d.candidate_error)}</p>`;
  return body;
 }
 // ここから下は「出力される列」から見た参考情報。行を絞る力は無い（データ欄には条件が効かない）。
 body+=`<details class="ri-list"><summary>参考: 出力される列から見た区切り（行は絞れません）</summary>`;
 // 絞り込みの条件が付くのは条件欄の項目だけ。ここを外すと、条件は rc=OK でも1行も絞られない。
 body+=`<p class="ri-note">最も均等に割れるのは「${E(cs[0].column)}」です</p>`
  +`<p class="ri-note">直近の出力 ${Number(d.sample_rows).toLocaleString()}行 を読んで、${d.columns}列のうち ${d.examined} 列を調べました`
  +`（データ項目 ${d.removable_count} 本は範囲で区切れます。管理ポイント ${d.fixed} 本はカテゴリの組分けになります）。`
  +`偏りは「いちばん重い組が、均等だった場合の何倍か」です（1.00 が完全に均等）。サーバーには触れていません。</p>`;
 body+=cs.map((x,i)=>{
  let head=`<summary>${E(x.column)}<em> 偏り ${x.balance} / ${x.method==='range'?'範囲で区切る':'カテゴリを組分け'}`
   +`${x.distinct?` / 値 ${Number(x.distinct).toLocaleString()}種`:' / 値は多数'}${x.exact?'':'（標本から推定）'}</em>`
   +`${x.in_condition?' <b class="ri-ok-in">条件欄</b>':' <b class="ri-warn-in">データ欄のみ・絞れません</b>'}`
   +`${x.order==='numeric'?' <b class="ri-warn-in">数値として比較</b>':''}${x.has_empty?' <b class="ri-warn-in">空値あり</b>':''}</summary>`;
  let rows=x.method==='range'
   ? `<div class="ri-chips">`+x.groups.map((g,k)=>`<span class="ri-chip">${k+1}組目<em>`
       +`${g.from_open?'＞':'≧'} ${E(String(g.from))} 〜 ≦ ${E(String(g.to))} / ${Number(g.rows).toLocaleString()}行 (${Math.round(g.share*100)}%)</em></span>`).join('')+`</div>`
       +(x.api?`<p class="ri-note"><b>NaviChangeConditionDI へ渡す条件</b>: `
          +x.api.calls.map(c=>`${c.part}組目 ${E(c.text)}`).join(' ／ ')
          +`<br>condition=${x.api.calls.map(c=>'0x'+c.condition.toString(16)).join(',')}`
          +` / range=${x.api.calls.map(c=>'0x'+c.range.toString(16)).join(',')}`
          +` / lcheck=${x.api.calls.map(c=>c.lcheck).join(',')} rcheck=${x.api.calls.map(c=>c.rcheck).join(',')}`
          +`（0=境界値を含む、1=含まない）</p>`:'')
   : `<div class="ri-chips">`+x.groups.map((g,k)=>`<span class="ri-chip">${k+1}組目<em>${Number(g.rows).toLocaleString()}行 (${Math.round(g.share*100)}%) / ${g.values.length}種</em></span>`).join('')+`</div>`
       +`<div class="ri-chips">`+x.groups.map((g,k)=>`<span class="ri-chip istime">${k+1}: ${g.values.slice(0,6).map(E).join('、')}${g.values.length>6?` ほか${g.values.length-6}`:''}</span>`).join('')+`</div>`;
  let warn='';
  if(x.order==='numeric')warn+=`<p class="ri-note">この列は数字だけなので、数として並べて区切りました。サーバー側が文字として比べる場合は境目がずれます。実際の行数は次の段階で数え直して確かめます。</p>`;
  if(x.has_empty)warn+=`<p class="ri-note">空の値が ${Number(x.empty_rows).toLocaleString()}行 あります。${x.api?'1組目の条件に NAVI_NULL を足して拾います。':'条件で拾い漏らすと行が落ちるため、実装時はどれかの組へ必ず含めます。'}</p>`;
  return `<details class="ri-list"${i?'':' open'}>${head}${rows}${warn}</details>`;
 }).join('');
 body+=`<p class="ri-note">これらは出力される列（データ欄）なので、条件を付けても1行も絞れません。`
  +`均等に割れる場所の目安としてのみ見てください。</p></details>`;
 return body;
}

const PHASE_LABEL={weights:'① 列の重みを測定',normal:'② 分割なしを実行',split:'③ 分割を並列実行',
 race:'②③ 競争（同時実行）',merge:'④ 結合',compare:'⑤ 結果を比較'};
// 1本にまとめた棒では、どの片が遅れているのかも、いま何をしているのかも分からない。
// 分割したぶんだけ棒を並べ、片ごとに「工程」と「書けたバイト数」を出す。
const PART_STEPS=['接続','RNEを開く','担当外の列を外す','行の条件を設定','問い合わせを実行','CSVへ保存','完了'];
function partProgressHtml(list){
 // 1本のときも出す。分割なしを測っているときこそ、いま何をしているのかが知りたい。
 if(!Array.isArray(list)||!list.length)return '';
 return `<div class="pp-list">`+list.map(x=>{
  let pct=Math.max(0,Math.min(100,Number(x.percent||0)));
  let idx=Number(x.step_index||0);
  let dots=PART_STEPS.map((s,i)=>`<i class="pp-dot${x.done?' done':(i+1===idx?' on':(i+1<idx?' done':''))}" title="${E(s)}"></i>`).join('');
  return `<div class="pp-row${x.done?' is-done':''}">`
   +`<div class="pp-head"><b>${E(x.part||'')}</b><span class="pp-step">${dots}<em>${E(x.step||'')}</em></span>`
   +`<span class="pp-num">${x.bytes?(x.bytes/1024/1024).toFixed(1)+' MB':'—'}${x.rows?` · ${Number(x.rows).toLocaleString()}行`:''}</span>`
   +`<b class="pp-pct">${pct.toFixed(0)}%</b></div>`
   +`<div class="pp-track"><i class="pp-bar${x.bytes?'':' guess'}" style="width:${pct}%"></i></div></div>`;
 }).join('')+`</div>`;
}
function splitTrialRender(d){
 let rb=$('#m-split-trial-result');if(!rb)return;
 // 走ってもいない・結果も無いなら、空の枠を残さない（何も無い箱が1つ増えるだけ）。
 if(!d.running&&!d.result){rb.hidden=true;rb.innerHTML='';return}
 rb.hidden=false;
 if(d.running){
  // 進み具合は「書き出されつつあるファイルの大きさ ÷ 見込みの大きさ」で出している。
  // まだ1バイトも出ていない間（サーバ側で問い合わせ実行中）は経過時間からの見当で、
  // その場合は縞模様にして「これは見当です」と分かるようにする。
  let pct=Math.max(0,Math.min(100,Number(d.percent||0)));
  let byBytes=Number(d.bytes||0)>0&&Number(d.expected_bytes||0)>0;
  let phase=PHASE_LABEL[d.phase]||'';
  inspEmpty('trial',true);
  inspState('trial',`実行中 ${pct.toFixed(0)}%`+(phase?` · ${phase.replace(/^[①-⑤]+\s*/,'')}`:''),'run');
  rb.innerHTML=`<p class="ri-note"><b>${E(d.job||'')}</b> の影実行を実行中です（経過 ${fmtSeconds(d.elapsed||0)}）</p>`
   +`<div class="tp-head"><span class="tp-phase">${E(phase)}</span><b class="tp-pct">${pct.toFixed(0)}%</b></div>`
   +`<div class="tp-track"><i class="tp-bar${byBytes?'':' guess'}" style="width:${pct}%"></i></div>`
   +`<p class="ri-note">${E(d.stage||'準備中')}</p>`
   +partProgressHtml(d.part_progress)
   +(byBytes?'':`<p class="ri-note tp-guess">まだ受信が始まっていないため、ここまでは経過時間からの見当です（実際に届き始めると実測に切り替わります）。</p>`)
   +`<p class="ri-note">この画面は閉じても構いません。実行中も他の機能を使えます。詳しい経過は「ログ・診断」で確認できます。</p>`;
  return;
 }
 let r=d.result;if(!r)return;
 if(!r.ok){
  let extra='';
  if(r.row_condition_ineffective){
   rb.innerHTML=`<p class="ri-ng">行の条件が効きませんでした（この列では行を分けられません）</p>`
    +`<p class="ri-note">${E(r.error||'')}</p>`
    +`<div class="ri-cards">`
    +`<div class="ri-card"><span>分割なし</span><b>${Number(r.normal_rows||0).toLocaleString()}</b><small>行</small></div>`
    +(r.part_rows||[]).map(x=>`<div class="ri-card"><span>${E(x.part)}</span><b>${Number(x.rows||0).toLocaleString()}</b>`
      +`<small>見込み ${Number(x.expected||0).toLocaleString()}行${x.locate?` / ${E(x.locate)}`:''}</small></div>`).join('')
    +`</div>`
    +`<p class="ri-note">絞り込みの条件は<b>条件欄</b>の項目に付くものです。出力される列（データ欄）に同じ条件を設定しても、`
    +`rc=OK が返るだけで1行も絞られません。「${E(r.row_column||'')}」が条件欄にあるかを、手順1「RNEの調査」の「中身」で確認してください。</p>`
    +`<p class="ri-note">結合はしていません。出力ファイルも更新していません。</p>`;
   inspEmpty('trial',true);inspState('trial','行の条件が効かない','ng');
   return;
  }
  if(r.rowset_mismatch&&r.part_rows?.length)extra=`<div class="ri-cards">`
    +`<div class="ri-card"><span>分割なし</span><b>${r.normal_rows??'—'}</b><small>行</small></div>`
    +r.part_rows.map(x=>`<div class="ri-card"><span>${E(x.part)}</span><b>${x.rows}</b><small>行 / ${x.cols}列</small></div>`).join('')+`</div>`;
  if(r.duplicates?.length)extra=`<div class="ri-chips">`
    +r.duplicates.map(x=>`<span class="ri-chip unnamed">${E(x.name)}<em>${x.count}回</em></span>`).join('')+`</div>`
    +`<p class="ri-note">RNE側で列名を分ける（別名を付ける）と、分割できるようになります。</p>`;
  if(r.rowset_mismatch)extra+=`<p class="ri-note">結果は公開していません。既存の出力ファイルは無事です。</p>`;
  rb.innerHTML=`<p class="ri-ng">${r.duplicates?.length?'同じ名前の列があるため分割できません':(r.rowset_mismatch?'このRNEでは列分割を使えません':'試せませんでした。')}</p><p class="ri-note">${E(r.error||'')}</p>${extra}`;
  inspEmpty('trial',true);inspState('trial','失敗','ng');
  return;
 }
 if(r.measure==='normal'){
  // 基準の測定。比べる相手ではなく、これ自身が比べられる側になる。
  let mb=(r.normal_size||0)/1024/1024;
  let ex=Number(r.normal_execute||0),sv=Number(r.normal_save||0);
  let nb=`<div class="ri-cards">`
   +`<div class="ri-card"><span>分割なし 合計</span><b>${r.normal_elapsed}s</b><small>${mb.toFixed(2)} MB</small></div>`
   +`<div class="ri-card"><span>実行（サーバー＋受信）</span><b>${ex.toFixed(1)}s</b><small>${ex?Math.round(r.normal_size/1024/ex).toLocaleString():'—'} KB/s</small></div>`
   +`<div class="ri-card"><span>保存（整形）</span><b>${sv.toFixed(1)}s</b><small>${sv?Math.round(r.normal_size/1024/sv).toLocaleString():'—'} KB/s</small></div>`
   +`<div class="ri-card"><span>件数</span><b>${Number(r.rows||0).toLocaleString()}</b><small>${r.cols}列</small></div></div>`
   +`<p class="ri-ok">基準として保存しました</p>`
   +`<p class="ri-note">次に「分割だけ」を測ると、この値と比べます。分割のたびに分割なしを走らせ直す必要はありません。`
   +`ただし回線の混み具合は時間帯で変わるので、間があいたら測り直してください。</p>`
   +`<p class="ri-note">出力ファイルは更新していません（影実行）。</p>`;
  inspEmpty('trial',true);
  inspState('trial',`基準 ${r.normal_elapsed}s · ${Number(r.rows||0).toLocaleString()}件`,'ok');
  rb.innerHTML=nb;return;
 }
 let faster=r.speedup&&r.speedup>1.05,cp=r.compare||{};
 let verdict=!r.compared?['測りました（比較していません）',
    `所要時間は ${r.split_elapsed}秒 でした。比べる相手が無いので、速いかどうかも結果が正しいかも判定していません。`
    +`「分割なしだけ」を1度実行すると、次から比較できます`]
  :!r.identical?(cp.content_identical
   ?['内容は一致しました（並び順のみ相違）','行の中身はすべて一致しています。行の並び順だけが分割なしと違います']
   :[`結果が一致しませんでした`,E(cp.reason||'分割した結果と分割なしの結果が違います')])
  :faster?[`${r.speedup}倍 速くなりました`,`結果は分割なしと完全に一致し、所要時間が ${r.normal_elapsed}秒 から ${r.split_elapsed}秒 へ短縮しました`]
  :['速くなりませんでした',`結果は一致しましたが、所要時間は ${r.normal_elapsed}秒 に対し ${r.split_elapsed}秒 でした。この分割数では得になりません`];
 let how=r.how||(r.mode==='row'?`行${r.row_parts}分割`:r.mode==='grid'?`行${r.row_parts}×列${r.column_parts}（${r.parts}片）`:`列${r.parts}分割`);
 let body=`<div class="ri-cards">`
  +`<div class="ri-card"><span>分割なし${r.baseline_used?'（保存済み）':''}</span><b>${r.normal_elapsed??'—'}${r.normal_elapsed?'s':''}</b>`
   +`<small>${r.normal_size?(r.normal_size/1024/1024).toFixed(2)+' MB':'測っていません'}</small></div>`
  +`<div class="ri-card"><span>${E(how)}</span><b>${r.split_elapsed}s</b><small>実行 ${r.split_run_elapsed}s ＋ 結合 ${r.merge_elapsed}s</small></div>`
  +`<div class="ri-card"><span>速度比</span><b>${r.speedup?r.speedup+'x':'—'}</b><small>転送量 ${r.transfer_ratio}倍</small></div>`
  +`<div class="ri-card"><span>結果の一致</span><b>${r.identical?'一致':(cp.content_identical?'内容一致':'不一致')}</b><small>${r.rows}行 ${r.cols}列</small></div></div>`
  +`<p class="${r.identical&&faster?'ri-ok':'ri-ng'}">${E(verdict[0])}</p><p class="ri-note">${E(verdict[1])}</p>`
  +(r.baseline_used&&r.baseline?`<p class="ri-note">比べた相手は<b>保存済みの基準</b>です（${E(r.baseline.taken_at||'')}`
     +`${r.baseline.age_days!=null?` / ${r.baseline.age_days}日前`:''} ／ ${r.baseline.rows?Number(r.baseline.rows).toLocaleString()+'件':''}）。`
     +`回線の混み具合が違う時間帯どうしの比較になるため、速度比は目安です。同時に測りたいときは「両方つづけて」を選んでください。</p>`:'')
  +`<p class="ri-note">出力ファイルは更新していません（影実行）。結合キーは ${r.key_count} 列です。</p>`;
 if(cp.reason)body+=`<p class="ri-note">比較: ${E(cp.reason)}（行 ${cp.rows_a} 対 ${cp.rows_b} / 並び順一致 ${cp.order_match?'はい':'いいえ'}）</p>`;
 if(cp.count_match===false)body+=`<p class="ri-ng">結合結果の行数が分割なしと違います（${Number(cp.duplicated_rows||0).toLocaleString()}行 多い）。`
  +`同じ行が複数のパートに入っています。</p>`;
 if(cp.samples?.length)body+=`<details class="ri-list"><summary>違いの例（${cp.samples.length}件）</summary><div class="ri-chips">`
  +cp.samples.map(x=>x.columns.map(c=>`<span class="ri-chip unnamed">${E(c.name)}<em>${E(String(c.a).slice(0,18))} → ${E(String(c.b).slice(0,18))}</em></span>`).join('')).join('')+`</div></details>`;
 if(r.results?.length)body+=`<details class="ri-list"><summary>パートごとの内訳（${r.results.length}件）</summary><div class="ri-chips">`
  +r.results.map(x=>`<span class="ri-chip">${E(x.part)}<em>${x.cols}列 / ${x.elapsed}s / ${(x.size/1024/1024).toFixed(2)}MB</em></span>`).join('')+`</div></details>`;
 if(r.mode&&r.mode!=='column'){
  let ra=r.row_axis||{},dr=r.row_drift;
  if(dr&&(dr.added||dr.gone||dr.diff)){
   let ex=(dr.added_sample||[]).slice(0,5),
       how=dr.compared==='values'?`増えた ${dr.added} / 消えた ${dr.gone}`
         :`${dr.diff>0?'+':''}${Number(dr.diff||0).toLocaleString()}種。事前は見本しか読んでいないので、増減の内訳までは分かりません`;
   body+=`<p class="ri-note"><b>実行の直前に読み直した結果</b>: `
    +`事前 ${Number(dr.before||0).toLocaleString()}種 → 実行時 ${Number(dr.after||0).toLocaleString()}種`
    +`（${how}）。分割点はこの実行時の値から決めています。`
    +(dr.compared==='values'&&ex.length?` 増えた例: ${ex.map(E).join('、')}`:'')+`</p>`;
  }
  // 1つの値に行が集中している軸は、何組に分けても一番重い片が全体を決める。
  // 「分けたのに速くならない」の理由がここで分かる。
  let sk=r.row_skew;
  if(sk&&sk.ratio>=1.25){
   body+=`<p class="ri-note"><b>片寄っています</b>: 一番重い片が ${Number(sk.max_rows||0).toLocaleString()}行`
    +`（${sk.parts}等分なら ${Number(sk.even_rows||0).toLocaleString()}行 / <b>${sk.ratio}倍</b>）。`
    +(sk.top_share?`「${E(r.row_column||'')}」の値ひとつだけで全体の ${Math.round(sk.top_share*100)}% を占めるためです。`:'')
    +`並列で待たされるのは一番重い片なので、この軸では最大でも ${sk.ceiling}倍までしか縮みません。`
    +`分割数を増やしても頭打ちです。ほかの軸（値が散らばっているもの）を選ぶと改善します。</p>`;
  }
  if(r.row_parts_want&&r.row_parts&&r.row_parts_want!==r.row_parts)
   body+=`<p class="ri-note">頼まれたのは ${r.row_parts_want}分割ですが、実行時の値では ${r.row_parts}分割が上限でした。`
    +`その場で下げています。</p>`;
  if((r.row_part_rows||[]).length)body+=`<div class="ri-chips">`
   +r.row_part_rows.map(x=>`<span class="ri-chip">${E(x.part)}<em>${Number(x.rows||0).toLocaleString()}行`
     +`${x.expected?` / 見込み ${Number(x.expected).toLocaleString()}行`:''}</em></span>`).join('')+`</div>`;
  body+=`<p class="ri-note">行の軸: <b>${E(r.row_column||'')}</b>（${E(r.row_location||'')}${ra.index!=null?ra.index+1:''} / ${E(r.row_type||'')}）`
   +(ra.is_time?`。期間 ${E((ra.period||{}).from||'')}〜${E((ra.period||{}).to||'')} を ${r.row_parts}つに割りました。`
              :`。${ra.category_count!=null?Number(ra.category_count).toLocaleString()+'種の値':'値'}を ${r.row_parts}組へ配りました。`)
   +`行は重複しないので、合計で運ぶ量は分割なしと同じです${r.mode==='grid'?'が、列の固定分は片ごとに複製されます':''}。</p>`;
 }
 if(r.trials?.length)body+=`<p class="ri-note">これまでの実測: `+r.trials.map(t=>`${t.parts}分割 ${t.observed_speedup.toFixed(2)}倍（${t.samples}回）`).join(' / ')+`</p>`;
 if(r.race){
  let win=r.race_winner==='split'?`${r.parts}分割`:'分割なし';
  body+=`<p class="ri-note"><b>競争の結果: ${win}の勝ち</b>（分割なし ${r.normal_elapsed}s 対 ${r.parts}分割 ${r.split_elapsed}s）</p>`;
  if(r.race_order?.length)body+=`<div class="ri-chips">`+r.race_order.map((x,i)=>`<span class="ri-chip">${i+1}着 ${E(x.part)}<em>${x.at}s</em></span>`).join('')+`</div>`;
  body+=`<p class="ri-note">この値は同じ回線を奪い合った結果です。運ぶ量が多い分割なしの側がより強く痛むため、速度比は分割に有利へ振れます（実測相当の値で 1.11倍 対 1.29倍、伸びしろは 1.44倍 対 2.56倍）。単独で測った値と混ぜると分割しすぎる方向へ狂うので、回線の見積もりと速度比の平均からは除いています。</p>`;
 }
 inspEmpty('trial',true);
 inspState('trial',`${E(how)} ${r.speedup?r.speedup+'x':'—'} · ${r.identical?'一致':(cp.content_identical?'内容一致':'不一致')}`,
  r.identical&&faster?'ok':'ng');
 if(r.plan_saved)body+=`<p class="ri-ok">この ${r.parts}分割の割り当てを保存しました。`
  +(r.split_mode==='off'?'この対象は「使わない」設定のため、本番では分割しません。設定を「自動」にすると使われます。'
   :`次の本番実行から、この割り当てで ${r.parts}分割で取得します（実行時に測り直しはしません）。`)+`</p>`;
 else if(r.identical)body+=`<p class="ri-note">この割り当ては保存していません（本番では分割しません）。保存の条件は「結果が一致し、かつ ${r.min_speedup}倍以上速いこと」です。</p>`;
 rb.innerHTML=body;
}
let splitTrialSeen='';
async function splitTrialPoll(){
 try{
  let r=await fetch('/api/column-split-trial/status'),d=await r.json();
  // 別の対象の影実行を、この画面へ出さない（サーバーは1件しか状態を持たない）
  if(d.job_id&&editing?.id&&String(d.job_id)!==String(editing.id)){
   if(splitTrialTimer){clearInterval(splitTrialTimer);splitTrialTimer=null}return}
  splitTrialRender(d);
  if(!d.running){
   clearInterval(splitTrialTimer);splitTrialTimer=null;ilogFollow(false);if(ilogOpen())ilogLoad(true);
   // 影実行で裏付けが保存されたかもしれない。本番の動作を取り直して、いまの判定へ合わせる。
   if(d.result&&splitTrialSeen!==(d.result.rne||'')+String(d.elapsed||'')){
    splitTrialSeen=(d.result.rne||'')+String(d.elapsed||'');loadRuntimeSplit();
   }
  }
  else ilogFollow(true);
 }catch{}
}
/* ==== 速さを測る（統合パネル / tm-*） =========================================
   以前は「まとめて測る」「1つずつ測る」「行の軸を比べる」の3つが別々にあり、
   それぞれが自分の基準を取っていた。どの数字がどの基準と比べたものか分からず、
   片方の設定だけ直して走らせると結果が食い違った。

   ここでは選ぶ場所を1枚にまとめてある:
     ・基準（分割なし）は必ず1本目。外せない（保存済みを使い回すときだけ省く）
     ・列分割 / 行分割 / 行×列 は、選んだものだけを同じ基準の上に並べる
     ・行分割で軸を選ぶと、その軸ごとに1本ずつ測る（軸の比較もここに入る）
     ・1つだけ選べば1件だけ測る。これが「1つずつ測る」の置き換え
   選べるかどうかは推測しない。/api/split-trial/options が返す ok と why を
   そのまま出す。走らせてから断られる形にはしない。 */
let allinTimer=null,tmOpt=null,tmOptErr='',tmOptFor='',tmWasRunning=false,masterTiming=0;
const TM_SHAPES=['column','row','grid'];
function tmShapes(){return $$('.tm-shape:checked').map(x=>x.value)}
function tmRowParts(){return Number($('#tm-row-parts')?.value||2)||2}
function tmColParts(){return Number($('#tm-col-parts')?.value||0)||0}
function tmAxisPick(){return $$('#tm-axis-list input.tm-axis:checked').map(x=>x.value)}
function tmReuse(){let e=$('#tm-reuse');return !!(e&&!e.disabled&&e.checked)}
function tmShapeLabel(shape){
 let c=tmColParts()||2,r=tmRowParts();
 return shape==='row'?`行${r}分割`:shape==='grid'?`行${r}×列${c}（${r*c}片）`:`列${c}分割`;
}
/* この対象で何が測れるのかを、サーバーに1回で決めさせる。 */
async function tmLoadOptions(force){
 let id=editing?.id||'';
 if(!id||!cfg?.jobs?.some(j=>j.id===id)){tmOpt=null;tmOptErr='';tmOptFor='';tmApplyOptions();return}
 if(!force&&tmOptFor===id)return;
 tmOptFor=id;
 try{
  // 使える軸は片数で変わる（片数が多いほど条件式が長くなり、断られる軸が増える）。
  // いま選んでいる片数で聞き直すので、選べた軸が走らせたら断られる、が起きない。
  let d=await fetch(`/api/split-trial/options?job_id=${encodeURIComponent(id)}&row_parts=${tmRowParts()}`,
                    {cache:'no-store'}).then(r=>r.json());
  // 待っている間に対象が切り替わっていたら捨てる（別のRNEの判定を出さない）
  if((editing?.id||'')!==id)return;
  tmOpt=d.ok?d:null;tmOptErr=d.ok?'':(d.error||'測れるものを取得できませんでした');
 }catch{tmOpt=null;tmOptErr='測れるものを取得できませんでした（通信に失敗しました）'}
 tmApplyOptions();
}
/* 測れないものは選ばせない。塞ぐときは必ず理由を添える（塞がれた側から見ると、
   理由が無いのは故障と区別がつかない）。 */
function tmApplyOptions(){
 let o=tmOpt;
 // 3行とも同じ理由（RNEが無い等、全部に効く事情）のときは、長い理由を3回並べない。
 // 同じ文が3つ続くと、どこが違うのか読み比べることになる。理由は上の帯に1回だけ出す。
 let whys=o?TM_SHAPES.map(s=>(o[s]||{}).why||''):[];
 let shared=!!o&&whys.length>1&&whys.every(w=>w&&w===whys[0])&&TM_SHAPES.every(s=>!(o[s]||{}).ok);
 $$('.tm-item[data-shape]').forEach(row=>{
  let sh=row.dataset.shape,box=row.querySelector('.tm-shape'),why=row.querySelector('.tm-why');
  let info=o?(o[sh]||{}):null;
  let ok=info?!!info.ok:false;
  row.classList.toggle('is-off',!ok);
  if(box){box.disabled=!ok;if(!ok)box.checked=false}
  // 聞けなかったときに「対象を保存してください」と出すと、保存済みなのに直せない
  // 指示になる。取れなかったのか、まだ保存していないのかを分けて言う。
  if(why)why.textContent=!info?(tmOptErr||'対象を保存すると、測れるものが出ます')
   :shared?'いまは選べません（理由は上に出ています）'
   :(info.why||'');
 });
 tmRenderAxes(o?((o.row||{}).axes||[]):[]);
 // 保存済みの基準。古ければ使い回さない（データが動いていて「一致しません」になる）
 let re=$('#tm-reuse'),rw=$('#tm-reuse-why'),b=o?o.baseline:null;
 if(re){
  re.disabled=!b;
  if(!b){re.checked=false}
  else if(b.stale){re.checked=false}
 }
 if(rw)rw.textContent=!o?(tmOptErr||'対象を保存すると使えます')
  :!b?'保存済みの基準がありません。1回ぶん多く測ります'
  :b.stale?`前回の基準は${b.age_minutes}分前です。古い基準と比べると、分け方が正しくても「一致しません」になります`
  :`前回の基準 ${b.age_minutes}分前（${Number(b.rows||0).toLocaleString()}行 / ${fmtSeconds(b.elapsed||0)}）。1回ぶん短くなります`;
 let rd=$('#tm-ready');
 if(rd){
  if(!o&&tmOptErr){rd.hidden=false;rd.className='tm-ready is-todo';
   rd.innerHTML=`<b>まだ測れません</b><span>${E(tmOptErr)}</span>`}
  else if(!o){rd.hidden=true;rd.innerHTML=''}
  else if(!o.ready){rd.hidden=false;rd.className='tm-ready is-todo';
   // 列と行は別々の控えから決まる。両方だめなときだけ「まだ測れません」。
   let list=[...new Set([(o.column||{}).why,(o.row||{}).why].filter(Boolean))];
   rd.innerHTML=`<b>まだ測れません</b><span>${E(o.error||list.join(' ／ ')||'先に手順1で「RNEを調査」を実行してください')}</span>`}
  else{rd.hidden=false;rd.className='tm-ready';
   let ng=TM_SHAPES.filter(s=>!(o[s]||{}).ok),axn=(((o.row||{}).axes)||[]).filter(x=>x.usable).length;
   // 列と行は片方だけ揃っていることがある。揃っているほうだけ数を出す。
   // 軸は見込みの速い順に並んでいるので、先頭が「いちばん速い見込み」。
   let top=(((o.row||{}).axes)||[]).find(x=>x.usable&&x.gain&&x.gain.run_speedup);
   let have=[o.column.ok?`列 ${o.columns}本（うち外せる ${o.removable}本）`:'',
             o.row.ok?`行の軸 ${axn}本`+(top?`（見込み 最大${top.gain.run_speedup}倍）`:''):''].filter(Boolean).join(' / ');
   rd.innerHTML=`<b>この対象で測れるもの</b><span>${E(have||'—')}`
    +(ng.length?` ― ${ng.map(s=>({column:'列分割',row:'行分割',grid:'行×列'})[s]).join('・')}は選べません`:'')+`</span>`}
 }
 tmRefreshPlan();
}
/* 行分割で使う軸。使えない軸も理由つきで残す（消すと「なぜ出ないのか」が分からない）。 */
function tmRenderAxes(axes){
 let box=$('#tm-axis-list');if(!box)return;
 let keep=new Set(tmAxisPick());
 axes=(axes||[]).filter(x=>x&&x.name);
 if(!axes.length){box.innerHTML='<p class="tm-axis-none">まだ軸を読んでいません。手順1で「RNEを調査」を実行すると、ここに出ます。</p>';return}
 box.innerHTML=axes.map(a=>{
  let n=Number(a.values||0);
  // 見込みは測る前に出る（直近の出力の散らばりと、基準の実測から計算している）。
  // どれを選べば速いのかが選ぶ場所で分かるので、総当たりしなくて済む。
  let g=(a.gain&&a.gain.run_speedup)?a.gain:null;
  let tip=g?`${a.why||''}／一番重い片 約${fmtSeconds(g.heavy_seconds)}`
   +(g.axis_seconds?`＋軸の読み直し ${fmtSeconds(g.axis_seconds)}`:'')
   +`。分割なしは ${fmtSeconds(g.normal_seconds)}`:(a.why||'');
  return `<label class="tm-axis-row${a.usable?'':' is-off'}" title="${E(tip)}">`
   +`<input type="checkbox" class="tm-axis" value="${E(a.name)}"${a.usable?'':' disabled'}`
   +`${a.usable&&keep.has(a.name)?' checked':''}>`
   +`<b>${E(a.name)}</b><span>${E(a.location||'')}${a.index!=null?'#'+(Number(a.index)+1):''}`
   +`${n?` / ${n.toLocaleString()}種`:''}</span>`
   +(a.usable&&g?`<i>見込み ${g.run_speedup}倍</i>`:'')
   +(a.usable?'':`<em>${E(a.why||'使えません')}</em>`)+`</label>`;
 }).join('');
 $$('#tm-axis-list input.tm-axis').forEach(x=>x.addEventListener('change',tmRefreshPlan));
}
/* 始める前に「何を何回測るか」を出す。押してから知るのでは遅い。 */
function tmPlanList(){
 let list=[];
 if(!tmReuse())list.push('分割なし（基準）');
 let ax=tmAxisPick();
 tmShapes().forEach(sh=>{
  if(sh==='row'&&ax.length)ax.forEach(a=>list.push(`行${tmRowParts()}分割（${a}）`));
  else list.push(tmShapeLabel(sh));
 });
 return list;
}
// 一度に測れる上限（基準を除く）。サーバーの SPLIT_BATCH_MAX と同じ数。
// 断るのはサーバーだが、押してから断られるのでは選び直しが手戻りになる。
// 同じ数を画面でも持ち、超えた時点で押せなくして理由を出す。
const TM_MAX=8;
function tmRefreshPlan(){
 let shapes=tmShapes();
 let ax=$('#tm-axes');if(ax)ax.hidden=!shapes.includes('row');
 // 基準の行は、いま測るのか使い回すのかをその場に出す。「必ず測る」と出したまま
 // 測らないと、順位の相手がどの時点のものか分からなくなる。
 let reuse=tmReuse(),nm=$('#tm-normal-mark'),nw=$('#tm-normal-why');
 if(nm)nm.textContent=reuse?'保存済みを使う':'必ず測る';
 if(nw)nw.textContent=reuse?'前に測った時間と比べます':'ほかはすべてこの時間と比べます';
 let p=$('#tm-plan'),go=$('#tm-start');
 let list=tmPlanList(),n=list.length;
 let measured=n-(tmReuse()?0:1);
 let one=Number(masterTiming||0);
 let est=one?`／見込み 約${fmtSeconds(one*n)}`:'';
 let over=measured>TM_MAX;
 if(go)go.disabled=!shapes.length||over;
 let base=tmReuse()?'基準は保存済みを使います。':'基準（分割なし）から測ります。';
 if(p)p.textContent=over?`一度に測れるのは${TM_MAX}本までです（いま${measured}本）。軸か分け方を減らしてください`
  :shapes.length?`${base}${n}本を続けて測ります: ${list.join(' → ')}${est}`
   :(tmOpt&&!TM_SHAPES.some(s=>(tmOpt[s]||{}).ok)
     ?'いまこの対象で測れる分け方がありません。上の理由を直してから、もう一度お試しください'
     :'測るものを1つ以上選んでください');
}
/* 調査結果が届いた直後は、サーバーへ聞き直す前でも軸を出しておく（待ち時間に
   空の一覧を見せない）。判断そのものは、続けて届く options の内容で上書きする。 */
function tmFillAxes(list){
 tmRenderAxes((list||[]).filter(x=>x&&x.name).map(x=>({
  name:x.name,location:x.location,index:x.index,values:x.category_count,
  usable:x.usable!==false&&x.enough!==false,why:x.reason||''})));
 tmRefreshPlan();
 tmLoadOptions(true);
}
function tmReset(){
 tmOpt=null;tmOptErr='';tmOptFor='';
 $$('.tm-shape').forEach(x=>{x.checked=false});
 let re=$('#tm-reuse');if(re)re.checked=false;
 let ax=$('#tm-axes');if(ax)ax.hidden=true;
 tmApplyOptions();tmLoadOptions(true);
}
/* 秒数と倍率は、必ず割り算の合う組で出す。以前は「見かけの秒数」と「軸の読み直しを
   含めた実力の倍率」を並べていたため、55.3秒と0.76倍が並び、76.6÷55.3=1.39 と
   暗算しても画面の数字にならなかった。実力は別の行として、理由ごと添える。 */
function allinItemRow(x){
 let tone=x.state==='完了'?(x.identical===false?'is-ng':'is-ok'):x.state==='失敗'?'is-ng':
          x.state==='実行中'?'is-run':x.state==='中止'?'is-off':'';
 let real=(x.run_speedup&&x.axis_seconds)?
   `<small class="ai-real">本番では軸の読み直し ${fmtSeconds(x.axis_seconds)} が毎回かかるので、実力は <b>${x.run_speedup}倍</b></small>`:'';
 // 軸を名指ししないで測ったときは、実際に選ばれた軸をここに出す。出さないと
 // 「自動で測ったが、何の軸だったか分からない」ままになる（利用者からの指摘）。
 let ax=(x.axis_used&&!String(x.label||'').includes(x.axis_used))
   ?`<small class="ai-real">使った軸は <b>${E(x.axis_used)}</b>（自動で選びました）</small>`:'';
 return `<div class="ai-item ${tone}"><i>${E(x.state)}</i><b>${E(x.label)}</b>`
  +`<span>${x.elapsed?fmtSeconds(x.elapsed):E(x.error||x.why||'')}</span>`
  +`${x.speedup?`<em>${x.speedup}倍</em>`:'<em></em>'}${ax}${real}</div>`;
}
function allinRender(d){
 let box=$('#allin-state'),res=$('#allin-result');
 let items=d.items||[],sum=d.summary||{};
 if(box){
  box.hidden=!items.length;
  let ng=items.filter(x=>x.state==='失敗').length,off=items.filter(x=>x.state==='中止').length;
  box.innerHTML=items.length?`<div class="ai-head"><b>${d.running?`測定中 ${d.index}/${d.total}`
    :`測定おわり ― 完了 ${items.filter(x=>x.state==='完了').length}件`+(ng?` / 失敗 ${ng}件`:'')+(off?` / 中止 ${off}件`:'')}</b>`
   +`<span>${E(d.rne||'')}${d.elapsed?` / 経過 ${fmtSeconds(d.elapsed)}`:''}</span></div>`
   +items.map(allinItemRow).join(''):'';
 }
 let stop=$('#tm-stop'),go=$('#tm-start');
 if(stop)stop.hidden=!d.running;
 if(go){go.disabled=!!d.running||!tmShapes().length;go.textContent=d.running?'測定中…':'測る'}
 // 測っている間は選び直せなくする。走っている内容と画面の選択がずれると、
 // 出てきた結果がどの条件のものか分からなくなる。
 let panel=$('#tm-list');if(panel)panel.classList.toggle('is-busy',!!d.running);
 if(tmWasRunning&&!d.running)tmLoadOptions(true);   // 終わったら基準の新しさを取り直す
 tmWasRunning=!!d.running;
 // レールにも結果を出す。開かなくても、何がいちばん速かったかが分かる。
 if(items.length)inspState('trial',d.running?`測定中 ${d.index}/${d.total}`
   :(sum.best?`最速 ${sum.best.label}`:'使える分け方なし'),
   d.running?'run':(sum.best?'ok':'ng'));
 if(!res)return;
 let rank=sum.ranked||[];
 if(!rank.length&&!(sum.rejected||[]).length){res.hidden=true;res.innerHTML='';return}
 res.hidden=false;
 // 順位は「本番で毎回かかる時間」で付く。行を使う形は軸の読み直しが毎回いるので、
 // 影実行の秒数だけで並べると、本番では基準より遅い形が1位になってしまう。
 res.innerHTML=(sum.baseline?`<p class="ri-note">基準（分割なし）は <b>${fmtSeconds(sum.baseline)}</b>。`
   +`順位は<b>本番で毎回かかる時間</b>（行を使う形は<b>軸の読み直し</b>を足したもの）で付けています。`
   +`倍率は隣の秒数との割り算です（2倍＝半分の時間）。</p>`:'')
  +(rank.length?`<div class="ai-rank">${rank.map(x=>{
    let extra=x.axis_seconds?`<small class="ai-real">実行そのものは ${fmtSeconds(x.elapsed)}`
      +`（${x.speedup?x.speedup+'倍':'—'}）。本番はここへ軸の読み直し ${fmtSeconds(x.axis_seconds)} が毎回加わります</small>`:'';
    return `<div class="ai-row${x.rank===1?' is-best':''}">`
    +`<i class="ai-no">${x.rank}</i><b>${E(x.label)}</b>`
    +`<span class="ai-time">${fmtSeconds(x.real_elapsed??x.elapsed)}</span>`
    +`<span class="ai-up">${(x.run_speedup??x.speedup)?(x.run_speedup??x.speedup)+'倍':'—'}</span>`
    +`<span class="ai-save">${x.saved>0?`${fmtSeconds(x.saved)}短縮`:'短縮なし'}</span>`
    +`<button type="button" class="secondary ai-use" data-shape="${E(x.shape)}" data-axis="${E(x.axis||'')}">本番で使う</button>`
    +extra+`</div>`}).join('')}</div>`
   :'<p class="ri-ng">使える分け方がありませんでした。</p>')
  +((sum.rejected||[]).length?`<details class="ri-list"><summary>使えなかったもの（${sum.rejected.length}件）</summary>`
    +`<div class="ai-bad">${sum.rejected.map(x=>`<div><b>${E(x.label)}</b><span>${E(x.why)}</span></div>`).join('')}</div></details>`:'');
 // 測って選んだのに保存を押し忘れて効かない、という切れ目を作らない。
 // ここで対象の設定として確定させ、そのまま本番の動作を開いて結果を見せる。
 $$('.ai-use').forEach(b=>b.onclick=async()=>{
  let sh=b.dataset.shape,ax=b.dataset.axis;
  if($('#m-split-shape'))$('#m-split-shape').value=sh;
  if($('#m-split-mode'))$('#m-split-mode').value='auto';
  if(ax){AXIS_PICK.forEach(g=>{let n=$(g.n);if(n&&![...n.options].some(o=>o.value===ax))n.add(new Option(ax,ax))});
   if($('#m-axis-mode'))$('#m-axis-mode').value='name';
   if($('#m-axis-name'))$('#m-axis-name').value=ax;
   syncAxisPick('#m-axis-mode')}
  if(editing){editing.split_shape=sh;editing.split_mode='auto'}
  b.disabled=true;
  let saved=await applyJob(false,true);
  b.disabled=false;
  inspGo('run');loadRuntimeSplit();
  toast(saved?`本番の分け方を「${SPLIT_SHAPE_JP[sh]||sh}」${ax?`（軸 ${ax}）`:''}にして保存しました`
             :`「${SPLIT_SHAPE_JP[sh]||sh}」を選びましたが保存できませんでした。「設定を反映」を押してください`);
 });
}
const SPLIT_SHAPE_JP={column:'列分割',row:'行分割',grid:'行×列'};
/* 開き直したときに、まだ走っていれば途中から追いかける。画面を閉じても続くため。 */
async function allinResume(){
 try{
  let d=await fetch('/api/split-trial-batch/status',{cache:'no-store'}).then(r=>r.json());
  if(!d.running)return;
  if(d.job_id&&editing?.id&&String(d.job_id)!==String(editing.id))return;
  allinRender(d);
  if(allinTimer)clearInterval(allinTimer);
  allinTimer=setInterval(allinPoll,1500);
 }catch{}
}
async function allinPoll(){
 try{
  let d=await fetch('/api/split-trial-batch/status',{cache:'no-store'}).then(r=>r.json());
  // 別の対象のまとめ測定を、この画面へ出さない
  if(d.job_id&&editing?.id&&String(d.job_id)!==String(editing.id)){
   if(allinTimer){clearInterval(allinTimer);allinTimer=null}return}
  allinRender(d);
  if(d.running)splitTrialPoll();
  else if(allinTimer){clearInterval(allinTimer);allinTimer=null;loadRuntimeSplit();ilogFollow(false)}
 }catch{}
}
if($('#tm-start'))$('#tm-start').onclick=async()=>{
 let res=$('#allin-result');
 if(!editing?.id||!cfg.jobs.some(j=>j.id===editing.id))
  return toast('先に「設定を反映」で対象を保存してください');
 let shapes=tmShapes();
 if(!shapes.length)return toast('測るものを1つ以上選んでください');
 // 選べないものが混ざったまま投げない（走らせてから断られるのを無くすため）。
 let ng=shapes.filter(s=>!((tmOpt||{})[s]||{}).ok);
 if(ng.length)return toast(((tmOpt||{})[ng[0]]||{}).why||'いまその分け方は測れません');
 // 基準は必ず1本目に置く。走らせる中身は kind='methods' に統一し、行分割で軸を
 // 選んでいれば、サーバー側で軸ごとの1本へ展開される。
 let payload={job_id:editing.id,kind:'methods',parts:tmColParts(),row_parts:tmRowParts(),
              reuse_baseline:tmReuse(),shapes,axes:tmAxisPick(),...axisChoice()};
 try{
  let d=await fetch('/api/split-trial-batch',{method:'POST',headers:{'Content-Type':'application/json'},
       body:JSON.stringify(payload)}).then(r=>r.json());
  if(!d.ok)return toast(d.error||'開始できませんでした');
  if(res){res.hidden=true;res.innerHTML=''}
  inspEmpty('trial',true);inspState('trial',`測定中 0/${d.total}`,'run');
  toast(`${d.total}本の測定を開始しました。実行中も他の機能を使えます`);
  if(allinTimer)clearInterval(allinTimer);
  allinTimer=setInterval(allinPoll,1500);allinPoll();ilogFollow(true);
 }catch{toast('開始時にエラーが発生しました')}
};
if($('#tm-stop'))$('#tm-stop').onclick=async()=>{
 let d=await fetch('/api/split-trial-batch/stop',{method:'POST'}).then(r=>r.json()).catch(()=>({}));
 toast(d.ok?'いま測っている1本を終えたら止めます':(d.error||'止められませんでした'));
};
['#tm-col-parts','#tm-reuse'].forEach(id=>{
 let e=$(id);if(e)e.addEventListener('change',tmRefreshPlan)});
// 行の片数を変えたら、その片数で使える軸を聞き直す（多いほど使える軸は減る）。
if($('#tm-row-parts'))$('#tm-row-parts').addEventListener('change',()=>{tmRefreshPlan();tmLoadOptions(true)});
$$('.tm-shape').forEach(x=>x.addEventListener('change',tmRefreshPlan));
if($('#tm-axis-all'))$('#tm-axis-all').onclick=()=>{
 $$('#tm-axis-list input.tm-axis').forEach(x=>{if(!x.disabled)x.checked=true});tmRefreshPlan()};
if($('#tm-axis-none'))$('#tm-axis-none').onclick=()=>{
 $$('#tm-axis-list input.tm-axis').forEach(x=>{x.checked=false});tmRefreshPlan()};
// 対象を開く前でも、空欄ではなく「次に何をすれば選べるようになるか」を出しておく。
tmApplyOptions();

/* ============================================================
   v1.18.0 データビュワー：データ一覧 / 集計表 / グラフ の3タブ構成。
   Excelピボット互換の階層集計（行/列の多段階層・小計・総計・件数/合計/平均/最小/最大）を提供する。
   2.1.3: 組み立ては、左のカラムの札（行・列、数のカラムは値も）を押すと、上の文
   「［行］ごとに、［列］別の［値］を出す」に入る形（案 J。tests/ui-proposals/2026-10-pivot）。D&D も残す。
   ============================================================ */
let viewerData=null,viewerRows=[],viewerFiltered=[],viewerPage=1,viewerSort={col:-1,dir:1},viewerCols=[];
let viewerView='list',pivotState={rows:[],columns:[],values:[],aggregate:'count',showSubtotals:true,showGrandTotal:true};
let viewerBase=null,viewerBaseCols=[],viewerSpec={},viewerApplied=null,viewerLayout=null,viewerCondRows=null,viewerJobId='',viewerColSel='',viewerColsPop=null,condPop=null;
const viewerBaseWidth=()=>viewerBase?.headers?.length??(viewerData?.headers?.length||0);
const VIEWER_PAGE_SIZE=100,PSEP='\u001f',CSEP='\u001e';
const CHART_COLORS=['#0d8191','#3a4d9c','#0b6b4c','#b5822a','#7658ae','#c9564a','#1f6aa8','#8a5f18','#5c8a2a','#a5372c','#5a6f77','#2c9c9c'];
const AGG_LABEL={count:'件数',sum:'合計',avg:'平均',min:'最小',max:'最大'};

/* 値ごとに分けて出した対象（2.1.2）: 値ごとのファイルを「データ」の選択肢にまとまりで並べ、開いたら上の帯の下に値の札を出す
   （案 H。tests/ui-proposals/2026-10-viewer-files）。選択肢の値は「対象ID」か「対象ID＋タブ＋値」。 */
let viewerJobs=[];
const VIEWER_SEP='\t';
const viewerKey=(id,value)=>value==null||value===''?String(id):String(id)+VIEWER_SEP+value;
function viewerParse(v){v=String(v||'');let i=v.indexOf(VIEWER_SEP);return i<0?{id:v,value:null}:{id:v.slice(0,i),value:v.slice(i+1)}}
const viewerRowsText=n=>n==null?'':`${Number(n).toLocaleString()}件`;
async function loadViewerJobs(){let sel=$('#viewer-job');if(!sel)return;try{let d=await fetch('/api/data-viewer/jobs',{cache:'no-store'}).then(r=>r.json()),cur=sel.value;viewerJobs=d.items||[];
 sel.innerHTML='<option value="">対象を選択</option>'+viewerJobs.map(x=>{
  if(!(x.files||[]).length)return `<option value="${E(x.id)}" ${x.exists?'':'disabled'}>${E(x.name)} / ${E(formatName(x.format))}${x.exists?'':'（未出力）'}</option>`;
  let made=x.files.filter(f=>f.exists).length;
  return `<optgroup label="${E(x.name)}（値ごと ${made}/${x.files.length}）">${x.files.map(f=>`<option value="${E(viewerKey(x.id,f.value))}" ${f.exists?'':'disabled'}>${E(x.name)} · ${E(f.value)}（${f.exists?E(viewerRowsText(f.rows)||formatName(x.format)):'未出力'}）</option>`).join('')}</optgroup>`;
 }).join('');sel.value=cur;if(sel.value!==cur)sel.value=''}catch{showViewerError('対象一覧を取得できませんでした')}}
/* 対象を選ぶ（値ごとの対象なら、ファイルのある最初の値）。右クリックの「データビュワーで表示」から使う */
function selectViewerJob(id){let sel=$('#viewer-job');if(!sel)return;let opt=[...sel.options].find(o=>!o.disabled&&viewerParse(o.value).id===String(id));sel.value=opt?opt.value:''}
function paintViewerValues(id,value){
 let box=$('#viewer-values'),job=viewerJobs.find(x=>x.id===id),files=job?.files||[];
 box.hidden=!files.length;document.querySelector('.viewer-shell')?.classList.toggle('has-values',!!files.length);
 if(!files.length){box.innerHTML='';return}
 let made=files.filter(f=>f.exists).length;
 box.innerHTML=`<span class="vv-label">値ごとのファイル <b>${made}/${files.length}</b></span>`+files.map(f=>`<button type="button" role="tab" class="vv-chip${f.value===value?' on':''}${f.exists?'':' off'}" data-value="${E(f.value)}" aria-selected="${f.value===value}" ${f.exists?'':'disabled'} title="${E(f.exists?`${f.file}${f.modified?' · '+f.modified:''}`:'前回の実行で作られていません')}"><b>${E(f.value)}</b><small>${f.exists?E(viewerRowsText(f.rows)):'未出力'}</small></button>`).join('');
 box.querySelectorAll('.vv-chip:not(.off)').forEach(b=>b.onclick=()=>{$('#viewer-job').value=viewerKey(id,b.dataset.value);openViewer()});
}
function showViewerError(t){$('#viewer-error').hidden=false;$('#viewer-error').textContent=t;$('#viewer-empty').hidden=true;$('#viewer-list').hidden=true;$('#viewer-analysis').hidden=true}
function fieldName(i){i=Number(i);return viewerLayout?.labels?.[i]||viewerData?.headers?.[i]||'(空欄)'}
function numericVal(v){let t=String(v??'').replace(/,/g,'').trim();return t!==''&&!isNaN(t)?Number(t):null}

/* ---------- データ一覧（検索・並べ替え・ページング） ---------- */
function compareViewer(a,b,c,d){let x=a[c]??'',y=b[c]??'',nx=String(x).replace(/,/g,'').trim(),ny=String(y).replace(/,/g,'').trim(),xn=nx!==''&&!isNaN(nx),yn=ny!==''&&!isNaN(ny);return (xn&&yn?(+nx-+ny):String(x).localeCompare(String(y),'ja',{numeric:true}))*d}
function applyViewerSearch(){if(!viewerData)return;let q=($('#viewer-search').value||'').trim().toLowerCase(),base=viewerCondRows||viewerRows;viewerFiltered=q?base.filter(r=>r.some(v=>String(v??'').toLowerCase().includes(q))):base.slice();if(viewerSort.col>=0)viewerFiltered.sort((a,b)=>compareViewer(a,b,viewerSort.col,viewerSort.dir));viewerPage=1;renderViewerList();paintViewerBar();if(viewerView!=='list')renderAnalysis()}
function sortViewer(c){viewerSort=viewerSort.col===c?{col:c,dir:-viewerSort.dir}:{col:c,dir:1};applyViewerSearch()}
/* 見せる列は、表示の設定の並び・表示・表示名で（隠した列は出さない。計算列は薄い紫の見出し） */
function renderViewerList(){if(!viewerData)return;let pages=Math.max(1,Math.ceil(viewerFiltered.length/VIEWER_PAGE_SIZE));viewerPage=Math.max(1,Math.min(pages,viewerPage));let start=(viewerPage-1)*VIEWER_PAGE_SIZE,rows=viewerFiltered.slice(start,start+VIEWER_PAGE_SIZE),H=viewerData.headers,cols=viewerLayout?.shown||H.map((_,i)=>i),calc=i=>i>=viewerBaseWidth()?' is-calc':'',err=viewerApplied?.calcErrors||{};
 $('#viewer-head').innerHTML='<tr><th class="viewer-rownum">No.</th>'+cols.map(i=>`<th class="viewer-sortable${calc(i)}${viewerSort.col===i?' sorted':''}" data-col="${i}" title="${E(err[H[i]]?'式の誤り: '+err[H[i]]:H[i])}">${err[H[i]]?'<i class="vh-bad">!</i>':''}${E(fieldName(i))}<span>${viewerSort.col===i?(viewerSort.dir>0?'▲':'▼'):''}</span></th>`).join('')+'</tr>';
 let none=viewerCondRows&&!viewerCondRows.length?'条件に合う行はありません（帯の条件を見直してください）':'一致するデータはありません';
 $('#viewer-body').innerHTML=rows.length?rows.map((r,n)=>`<tr><td class="viewer-rownum">${start+n+1}</td>`+cols.map(i=>`<td class="${calc(i)}" title="${E(r[i]??'')}">${E(r[i]??'')}</td>`).join('')+'</tr>').join(''):`<tr><td class="viewer-nohit" colspan="${cols.length+1}">${none}</td></tr>`;
 $$('#viewer-head .viewer-sortable').forEach(x=>x.onclick=()=>sortViewer(+x.dataset.col));$('#viewer-page').textContent=`${viewerPage} / ${pages}`;$('#viewer-prev').disabled=viewerPage<=1;$('#viewer-next').disabled=viewerPage>=pages}

/* ---------- 3タブ切替 ---------- */
function setViewerView(view){viewerView=view;['list','pivot','chart'].forEach(v=>$('#vtab-'+v)?.classList.toggle('on',v===view));let has=!!viewerData;$('#viewer-empty').hidden=has;$('#viewer-bar').hidden=!has;$('#viewer-list').hidden=!has||view!=='list';$('#viewer-analysis').hidden=!has||view==='list';$('#chart-type-wrap').hidden=view!=='chart';$('#viewer-analysis').classList.toggle('is-chart',view==='chart');$('#viewer-pager').hidden=view!=='list';$('#viewer-cols-open').hidden=view!=='list';if(view!=='list')viewerColsPop?.(false);if(!has)return;paintViewerBar();if(view==='list'){renderViewerList();return}buildPivotFields();renderAnalysis()}

/* ---------- カラムの札と上の文 ---------- */
const PIVOT_ROLE_NAME={rows:'行',columns:'列',values:'値'},KINDS_CAP=10000;
/* カラムごとの「値の種類の数」と「数のカラムか」。行・列に向くか（種類が少ないか）、値にできるか（数か）を選ぶ手がかりにする */
function viewerColumnInfo(rows,headers,from=0){return headers.slice(from).map((_,k)=>columnInfo(rows,from+k))}
/* 日付とみなす列（2.2.0）: 空でない値の 9 割以上が日付に読めれば（DRV.dateInfo）。集計の［年・月・日］と条件の案内に使う */
function columnInfo(rows,i){let seen=new Set(),sampled=0,nums=0,samples=[];for(const r of rows){let v=r[i];if(seen.size<KINDS_CAP)seen.add(String(v??''));let t=String(v??'').trim();if(t!==''&&sampled<300){sampled++;samples.push(t);if(numericVal(t)!==null)nums++}}let d=window.DRV?DRV.dateInfo(samples):{date:false,hasTime:false};return{kinds:seen.size,many:seen.size>=KINDS_CAP,numeric:sampled>0&&nums===sampled,date:d.date,hasTime:d.hasTime}}
const kindsText=c=>c?(c.many?`${(KINDS_CAP/10000).toLocaleString()}万種類以上`:`${c.kinds.toLocaleString()} 種類`):'';
function usedRole(i){for(const r of['rows','columns','values'])if(pivotState[r].includes(i))return r;return null}
function buildPivotFields(){if(!viewerData)return;let q=($('#pivot-field-search')?.value||'').toLowerCase(),b=$('#pivot-field-list');
 b.innerHTML=viewerData.headers.map((h,i)=>({h:fieldName(i),i})).filter(x=>!q||x.h.toLowerCase().includes(q)).map(x=>{let ur=usedRole(x.i),c=viewerCols[x.i],roles=['rows','columns'].concat(c?.numeric?['values']:[]),calc=x.i>=viewerBaseWidth(),dated=c?.date&&!datePartAt(x.i);
  return `<div class="pv-f${ur?' is-used':''}${calc?' is-calc':''}${dated?' is-date':''}" draggable="true" data-col="${x.i}"><span class="pv-fn" title="${E(x.h)}"><b>${E(x.h)}</b><small class="${c&&c.kinds>50?'is-many':''}">${calc?'計算列 · ':''}${E(kindsText(c))}</small></span>${dated?`<button type="button" class="pv-d" data-col="${x.i}" aria-haspopup="dialog" title="年・年月・年月日などでまとめた列を作って行に置きます">年・月・日 ▾</button>`:''}${roles.map(r=>`<button type="button" class="pv-r r-${r}${ur===r?' on':''}" data-role="${r}" data-col="${x.i}" aria-pressed="${ur===r}" title="${ur===r?PIVOT_ROLE_NAME[r]+'から外す':PIVOT_ROLE_NAME[r]+'に入れる'}">${PIVOT_ROLE_NAME[r]}</button>`).join('')}${c?.numeric?'':'<i></i>'}</div>`}).join('');
 b.querySelectorAll('.pv-r').forEach(x=>x.onclick=()=>togglePivotField(x.dataset.role,x.dataset.col));b.querySelectorAll('.pv-d').forEach(x=>x.onclick=e=>{e.stopPropagation();openPivotDatePop(x)});bindDraggables(b)}
function bindDraggables(root){root.querySelectorAll('[draggable][data-col]').forEach(x=>{x.ondragstart=e=>{e.dataTransfer.setData('text/plain',x.dataset.col);e.dataTransfer.setData('role',x.dataset.role||'');e.dataTransfer.effectAllowed='copyMove'}})}
/* 日付からまとめた列（計算列 ym([着手日時]) など）の札は、札の中の選択でまとめ方をその場で切り替える */
function renderSlot(role){let zone=$('#pivot-'+role),arr=pivotState[role];
 zone.innerHTML=arr.length?arr.map((i,n)=>{let dp=datePartAt(i);return `<span class="pv-chip r-${role}" draggable="true" data-col="${i}" data-role="${role}" data-pos="${n}"><span title="${E(fieldName(i))}">${E(dp?dp[0]:fieldName(i))}</span>${dp?`<select class="pv-part" aria-label="まとめ方">${datePartOptions(dp[0],dp[1])}</select>`:''}<b data-remove="1" title="外す">×</b></span>`}).join(''):`<span class="pv-hole r-${role}">${role==='rows'?'行のカラム':'列のカラム（任意）'}</span>`;
 bindDraggables(zone);zone.querySelectorAll('[data-remove]').forEach(b=>b.onclick=e=>{e.stopPropagation();pivotState[role].splice(Number(b.parentElement.dataset.pos),1);refreshDesigner()});
 zone.querySelectorAll('.pv-part').forEach(sel=>{sel.onmousedown=e=>e.stopPropagation();sel.onchange=()=>{let chip=sel.closest('.pv-chip'),dp=datePartAt(Number(chip.dataset.col)),at=ensureDatePart(dp[0],sel.value);if(at<0)return;pivotState[role][Number(chip.dataset.pos)]=at;refreshDesigner()}})}
/* 値は1つの選択にまとめる（件数か、数のカラムの合計・平均・最小・最大）。集計方法と値の置き場を分けない */
function measureKey(){return pivotState.aggregate==='count'||pivotState.values[0]==null?'count':`${pivotState.aggregate}:${pivotState.values[0]}`}
function renderMeasure(){let sel=$('#pivot-measure');if(!sel||!viewerData)return;
 sel.innerHTML='<option value="count">件数</option>'+viewerData.headers.map((h,i)=>viewerCols[i]?.numeric?`<optgroup label="${E(h||'(空欄)')}">${['sum','avg','min','max'].map(k=>`<option value="${k}:${i}">${E(h||'(空欄)')} の${AGG_LABEL[k]}</option>`).join('')}</optgroup>`:'').join('');
 sel.value=measureKey();if(sel.value!==measureKey()){pivotState.aggregate='count';pivotState.values=[];sel.value='count'}}
function setMeasure(key){let [k,i]=String(key||'count').split(':');if(k==='count'||i==null){pivotState.aggregate='count';pivotState.values=[]}else{pivotState.aggregate=k;pivotState.values=[Number(i)]}refreshDesigner()}
function refreshDesigner(){['rows','columns'].forEach(renderSlot);renderMeasure();buildPivotFields();renderAnalysis()}
/* 札を押す: 入っていなければ入れ（ほかの役からは外す）、入っていれば外す。値は数のカラムの合計にする */
function togglePivotField(role,index){index=Number(index);if(Number.isNaN(index))return;
 if(role==='values'){if(pivotState.values[0]===index&&pivotState.aggregate!=='count')return setMeasure('count');return addPivotField('values',index)}
 if(pivotState[role].includes(index)){pivotState[role]=pivotState[role].filter(x=>x!==index);return refreshDesigner()}
 addPivotField(role,index)}
function addPivotField(role,index){index=Number(index);if(Number.isNaN(index))return;
 if(role==='values'){if(!viewerCols[index]?.numeric)return toast('値にできるのは数のカラムだけです（件数は、上の文の［件数］のままで数えます）');['rows','columns'].forEach(r=>pivotState[r]=pivotState[r].filter(x=>x!==index));return setMeasure(`${pivotState.aggregate==='count'?'sum':pivotState.aggregate}:${index}`)}
 ['rows','columns'].forEach(r=>pivotState[r]=pivotState[r].filter(x=>x!==index));if(pivotState.values[0]===index){pivotState.values=[];pivotState.aggregate='count'}
 pivotState[role].push(index);refreshDesigner()}
/* 何も置いていないとき、すぐ見られる組み方を出す（種類の少ないカラムどうし・数のカラムの合計） */
function pivotQuickPicks(){let H=viewerData?.headers||[],few=H.map((_,i)=>i).filter(i=>{let c=viewerCols[i];return c&&!c.numeric&&c.kinds>=2&&c.kinds<=12}).sort((a,b)=>viewerCols[a].kinds-viewerCols[b].kinds||a-b),num=H.map((_,i)=>i).find(i=>viewerCols[i]?.numeric),out=[];
 // 日付の列があれば、日ごとにまとめた組み方を先頭に（押すと「着手日時（年月日）」の計算列を作って置く）
 let d=H.findIndex((_,i)=>i<viewerBaseWidth()&&viewerCols[i]?.date);
 if(d>=0)out.push({make:[H[d],'date'],rows:[],columns:few.length?[few[0]]:[],m:'count'});
 // 同じカラムばかりにならないよう、組み合わせを散らして選ぶ
 [[0,1],[2,3],[1,2],[0,3],[0,2],[1,3]].filter(([a,b])=>few[a]!=null&&few[b]!=null).slice(0,3).forEach(([a,b])=>out.push({rows:[few[a]],columns:[few[b]],m:'count'}));
 if(num!=null)few.slice(0,2).forEach(i=>out.push({rows:[i],columns:[],m:`sum:${num}`}));
 if(!out.length&&few.length)out.push({rows:[few[0]],columns:[],m:'count'});
 return out.slice(0,5)}
function paintPivotEmpty(){let box=$('#pivot-empty'),onlyCols=!pivotState.rows.length&&pivotState.columns.length,picks=onlyCols?[]:pivotQuickPicks();
 const rowName=q=>q.make?DRV.datePartName(q.make[0],q.make[1]):fieldName(q.rows[0]);
 box.innerHTML=`<b>${onlyCols?'行のカラムを1つ以上選んでください':'カラムの［行］を押すと、値ごとの件数が出ます'}</b><span>${onlyCols?'列だけでは表になりません。いま列にあるカラムを行にするなら、そのカラムの［行］を押します。':'種類の少ないカラムが、行・列に向いています。日付の列は［年・月・日］で、年・月・日ごとにまとめられます。'+(picks.length?'すぐに見るなら:':'')}</span>`+(picks.length?`<div class="pv-quick">${picks.map((q,n)=>{let [k,i]=q.m.split(':');return `<button type="button" data-n="${n}"><b>${E(rowName(q))}${q.columns.length?' × '+E(fieldName(q.columns[0])):' ごと'}</b><small>${k==='count'?'件数':E(fieldName(i))+' の'+AGG_LABEL[k]}</small></button>`}).join('')}</div>`:'');
 box.querySelectorAll('.pv-quick button').forEach(b=>b.onclick=()=>{let q=picks[Number(b.dataset.n)],rows=q.rows.slice();if(q.make){let at=ensureDatePart(q.make[0],q.make[1]);if(at<0)return;rows=[at]}pivotState.rows=rows;pivotState.columns=q.columns.slice();setMeasure(q.m)})} // 計算列は後ろへ足すので、ほかの列の番号は変わらない
function paintAnalysisPanes(empty){$('#pivot-empty').hidden=!empty;$('#analysis-pivot-result').hidden=empty||viewerView!=='pivot';$('#analysis-chart-result').hidden=empty||viewerView!=='chart';if(empty)paintPivotEmpty()}

/* ---------- ピボット集計エンジン（階層・小計・総計） ---------- */
function leafIdsForPath(fp,depth){if(depth===0)return['ALL:'];const ids=['D:'+fp.join(PSEP)];for(let p=1;p<depth;p++)ids.push('S:'+fp.slice(0,p).join(PSEP));ids.push('G:');return ids}
function buildLeaves(records,fields,opts){opts=opts||{};const showSub=opts.subtotals!==false,showGrand=opts.grand!==false;if(!fields.length)return[{id:'ALL:',path:[],type:'all'}];const root=new Map();for(const rec of records){let node=root;for(const f of fields){const k=String(rec[f]??'');let nx=node.get(k);if(!nx){nx=new Map();node.set(k,nx)}node=nx}}const leaves=[];(function walk(node,prefix){const keys=[...node.keys()].sort((a,b)=>a.localeCompare(b,'ja',{numeric:true}));for(const k of keys){const path=[...prefix,k];if(path.length===fields.length)leaves.push({id:'D:'+path.join(PSEP),path,type:'data'});else{walk(node.get(k),path);if(showSub)leaves.push({id:'S:'+path.join(PSEP),path,type:'subtotal'})}}})(root,[]);if(showGrand)leaves.push({id:'G:',path:[],type:'grand'});return leaves}
function newAcc(){return{n:0,sn:0,sum:0,min:Infinity,max:-Infinity}}
function accAdd(a,raw,isCount){a.n++;if(!isCount){const num=numericVal(raw);if(num!==null){a.sn++;a.sum+=num;if(num<a.min)a.min=num;if(num>a.max)a.max=num}}}
function aggFromAcc(a,kind){if(!a)return null;if(kind==='count')return a.n;if(a.sn===0)return null;if(kind==='sum')return a.sum;if(kind==='avg')return a.sum/a.sn;if(kind==='min')return a.min;if(kind==='max')return a.max;return null}
function buildPivot(records,rowFields,colFields,value,kind,opts){const rowLeaves=buildLeaves(records,rowFields,opts),colLeaves=buildLeaves(records,colFields,opts),cells=new Map(),isCount=(kind==='count');for(const rec of records){const rFull=rowFields.map(f=>String(rec[f]??'')),cFull=colFields.map(f=>String(rec[f]??''));const rIds=leafIdsForPath(rFull,rowFields.length),cIds=leafIdsForPath(cFull,colFields.length),raw=isCount?1:rec[value];for(const ri of rIds)for(const ci of cIds){const key=ri+CSEP+ci;let a=cells.get(key);if(!a){a=newAcc();cells.set(key,a)}accAdd(a,raw,isCount)}}return{rowLeaves,colLeaves,cell:(rid,cid)=>aggFromAcc(cells.get(rid+CSEP+cid),kind)}}

/* ---------- 見出しのスパン計算（列＝横方向 / 行＝縦方向） ---------- */
function buildColHeaderRows(colLeaves,C,rowFieldNames,measureLabel){if(C===0){let cells=rowFieldNames.map(n=>({label:n,cls:'pivot-corner',rowspan:1,colspan:1}));cells.push({label:measureLabel,cls:'pivot-measure',rowspan:1,colspan:1});return[cells]}const rows=[];for(let L=0;L<C;L++){const cells=[];if(L===0&&rowFieldNames.length)cells.push({label:rowFieldNames.join('\n'),cls:'pivot-corner',rowspan:C,colspan:rowFieldNames.length});let i=0;while(i<colLeaves.length){const leaf=colLeaves[i];if(leaf.type==='grand'){if(L===0)cells.push({label:'総計',cls:'pivot-grand-h',rowspan:C,colspan:1});i++;continue}const hasGroup=(leaf.type==='data')||(leaf.type==='subtotal'&&L<leaf.path.length);if(hasGroup){const pref=leaf.path.slice(0,L+1).join(PSEP);let j=i;while(j<colLeaves.length){const lf=colLeaves[j],hg=(lf.type==='data')||(lf.type==='subtotal'&&L<lf.path.length);if(!hg)break;if(lf.path.slice(0,L+1).join(PSEP)!==pref)break;j++}cells.push({label:leaf.path[L]||'(空欄)',cls:'pivot-col-h',rowspan:1,colspan:j-i});i=j}else{const p=leaf.path.length;cells.push({label:(leaf.path[p-1]||'(空欄)')+' 小計',cls:'pivot-sub-h',rowspan:C-p,colspan:1});i++}}rows.push(cells)}return rows}
function computeRowHeaderCells(rowLeaves,R){const out=rowLeaves.map(()=>[]);for(let L=0;L<R;L++){let i=0;while(i<rowLeaves.length){const leaf=rowLeaves[i];if(leaf.type==='grand'){if(L===0)out[i].push({label:'総計',cls:'pivot-grand-h',colspan:R,rowspan:1,order:0});i++;continue}const hasGroup=(leaf.type==='data')||(leaf.type==='subtotal'&&L<leaf.path.length);if(!hasGroup){if(leaf.type==='subtotal'&&leaf.path.length===L)out[i].push({label:(leaf.path[L-1]||'(空欄)')+' 小計',cls:'pivot-sub-h',colspan:R-L,rowspan:1,order:L});i++;continue}const pref=leaf.path.slice(0,L+1).join(PSEP);let j=i;while(j<rowLeaves.length){const lf=rowLeaves[j],hg=(lf.type==='data')||(lf.type==='subtotal'&&L<lf.path.length);if(!hg)break;if(lf.path.slice(0,L+1).join(PSEP)!==pref)break;j++}out[i].push({label:leaf.path[L]||'(空欄)',cls:'pivot-row-h',rowspan:j-i,colspan:1,order:L});i=j}}out.forEach(cs=>cs.sort((a,b)=>a.order-b.order));return out}

/* ---------- 表示（数値整形） ---------- */
function pivotFormat(v){if(v===null||v===undefined||v==='')return '';if(typeof v!=='number')return String(v);return Number.isInteger(v)?v.toLocaleString():v.toLocaleString(undefined,{maximumFractionDigits:3})}
function cellClass(rleaf,cleaf){let c=[];if(rleaf.type==='grand')c.push('col-x');if(cleaf.type==='grand')c.push('col-grand');if(cleaf.type==='subtotal')c.push('col-subtotal');return c.join(' ')}

/* ---------- 集計表・グラフの描画 ---------- */
function renderAnalysis(){if(!viewerData)return;pivotState.showSubtotals=$('#pivot-show-subtotal')?$('#pivot-show-subtotal').checked:(pivotState.showSubtotals!==false);pivotState.showGrandTotal=$('#pivot-show-grand')?$('#pivot-show-grand').checked:(pivotState.showGrandTotal!==false);let kind=pivotState.aggregate,value=pivotState.values[0]??null;let hint=$('#pivot-hint');if(kind!=='count'&&value===null){kind='count';pivotState.aggregate='count'}
 paintAnalysisPanes(!pivotState.rows.length);if(!pivotState.rows.length){$('#pivot-head').innerHTML='';$('#pivot-body').innerHTML='';$('#pivot-chart').innerHTML='';hint.textContent='';return}
 let measureLabel=kind==='count'?'件数':`${fieldName(value)} の${AGG_LABEL[kind]}`;
 let opts={subtotals:pivotState.showSubtotals!==false,grand:pivotState.showGrandTotal!==false};
 let model=buildPivot(viewerFiltered,pivotState.rows,pivotState.columns,value,kind,opts);
 let rowData=model.rowLeaves.filter(l=>l.type==='data').length,colData=model.colLeaves.filter(l=>l.type==='data'||l.type==='all').length;
 let totalsNote=[opts.subtotals?'小計':'',opts.grand?'総計':''].filter(Boolean).join('・')||'小計・総計なし';
 hint.textContent=`行 ${rowData.toLocaleString()} × 列 ${colData.toLocaleString()} ・ ${measureLabel}（${totalsNote}）・ ${viewerFiltered.length.toLocaleString()} 行から`;
 renderPivotTable(model,measureLabel);renderPivotChart(model,measureLabel)}
function renderPivotTable(model,measureLabel){let R=pivotState.rows.length,C=pivotState.columns.length;let rowNames=pivotState.rows.map(fieldName);let headRows=buildColHeaderRows(model.colLeaves,C,rowNames,measureLabel);$('#pivot-head').innerHTML=headRows.map(cells=>'<tr>'+cells.map(c=>`<th class="${c.cls}" colspan="${c.colspan||1}" rowspan="${c.rowspan||1}">${E(c.label)}</th>`).join('')+'</tr>').join('');
 let rowHdr=computeRowHeaderCells(model.rowLeaves,R);
 $('#pivot-body').innerHTML=model.rowLeaves.map((rleaf,ri)=>{let trcls=rleaf.type==='subtotal'?'row-subtotal':rleaf.type==='grand'?'row-grand':'';let ths=rowHdr[ri].map(c=>`<th class="${c.cls}" colspan="${c.colspan||1}" rowspan="${c.rowspan||1}">${E(c.label)}</th>`).join('');let tds=model.colLeaves.map(cleaf=>{let v=model.cell(rleaf.id,cleaf.id),cls=cellClass(rleaf,cleaf),txt=pivotFormat(v);return `<td class="${cls} ${txt===''?'pivot-cell-empty':''}">${E(txt)}</td>`}).join('');return `<tr class="${trcls}">${ths}${tds}</tr>`}).join('')}
function renderPivotChart(model,measureLabel){let box=$('#pivot-chart');let cats=model.rowLeaves.filter(l=>l.type==='data');let sers=model.colLeaves.filter(l=>l.type==='data'||l.type==='all');if(!cats.length){box.innerHTML='<div class="chart-empty">グラフ化できる行グループがありません。</div>';return}
 let CATMAX=60,SERMAX=12,catTrim=cats.length>CATMAX,serTrim=sers.length>SERMAX;cats=cats.slice(0,CATMAX);sers=sers.slice(0,SERMAX);
 let serLabel=s=>s.type==='all'?measureLabel:(s.path.join(' / ')||'(空欄)');
 let matrix=cats.map(c=>sers.map(s=>{let v=model.cell(c.id,s.id);return typeof v==='number'?v:0}));
 let maxV=Math.max(1,...matrix.flat().map(v=>Math.abs(v)));
 let type=$('#chart-type').value;
 let legend=sers.length>1?`<div class="chart-legend">${sers.map((s,si)=>`<span><i style="background:${CHART_COLORS[si%CHART_COLORS.length]}"></i>${E(serLabel(s))}</span>`).join('')}</div>`:'';
 let note=(catTrim||serTrim)?`<div class="chart-legend"><span>※ 表示は先頭 ${cats.length} 行グループ${serTrim?' / '+sers.length+' 系列':''} に制限しています</span></div>`:'';
 if(type==='bar'){let body=cats.map((c,ci)=>`<div class="bar-cat"><div class="bar-cat-label" title="${E(c.path.join(' / '))}">${E(c.path.join(' / ')||'(空欄)')}</div>${sers.map((s,si)=>{let v=matrix[ci][si];return `<div class="bar-row"><span title="${E(serLabel(s))}">${E(sers.length>1?serLabel(s):measureLabel)}</span><div class="bar-track"><i style="width:${Math.abs(v)/maxV*100}%;background:${CHART_COLORS[si%CHART_COLORS.length]}"></i></div><b>${E(pivotFormat(v))}</b></div>`}).join('')}</div>`).join('');box.innerHTML=`${legend}${note}<div class="chart-scroll"><div class="bar-chart">${body}</div></div>`;return}
 if(type==='column'){let groups=cats.map((c,ci)=>`<div class="col-group"><div class="col-bars">${sers.map((s,si)=>{let v=matrix[ci][si];return `<i title="${E(serLabel(s))}: ${E(pivotFormat(v))}" style="height:${Math.abs(v)/maxV*100}%;background:${CHART_COLORS[si%CHART_COLORS.length]}"></i>`}).join('')}</div><span title="${E(c.path.join(' / '))}">${E(c.path.join(' / ')||'(空欄)')}</span></div>`).join('');box.innerHTML=`${legend}${note}<div class="chart-scroll"><div class="column-chart">${groups}</div></div>`;return}
 // line
 let w=Math.max(680,cats.length*70),h=340,padL=54,padB=48,padT=14,padR=14;let x=i=>padL+(cats.length===1?(w-padL-padR)/2:(w-padL-padR)*i/(cats.length-1));let y=v=>h-padB-(h-padB-padT)*(maxV?Math.abs(v)/maxV:0);
 let grid=[0,.25,.5,.75,1].map(f=>{let gy=h-padB-(h-padB-padT)*f;return `<line class="chart-grid" x1="${padL}" y1="${gy}" x2="${w-padR}" y2="${gy}"/><text class="chart-axis-label" x="${padL-6}" y="${gy+3}" text-anchor="end">${E(pivotFormat(maxV*f))}</text>`}).join('');
 let lines=sers.map((s,si)=>{let pts=cats.map((c,ci)=>x(ci)+','+y(matrix[ci][si])).join(' ');let col=CHART_COLORS[si%CHART_COLORS.length];return `<polyline points="${pts}" fill="none" stroke="${col}" stroke-width="2.5"/>`+cats.map((c,ci)=>`<circle cx="${x(ci)}" cy="${y(matrix[ci][si])}" r="3.2" fill="#fff" stroke="${col}" stroke-width="2"><title>${E(serLabel(s))} / ${E(c.path.join(' / '))}: ${E(pivotFormat(matrix[ci][si]))}</title></circle>`).join('')}).join('');
 let xlabels=cats.map((c,ci)=>`<text class="chart-axis-label" x="${x(ci)}" y="${h-padB+16}" text-anchor="middle">${E((c.path.join('/')||'(空欄)').slice(0,10))}</text>`).join('');
 box.innerHTML=`${legend}${note}<div class="chart-scroll"><svg viewBox="0 0 ${w} ${h}" role="img" aria-label="集計折れ線グラフ">${grid}<line class="chart-axis" x1="${padL}" y1="${h-padB}" x2="${w-padR}" y2="${h-padB}"/><line class="chart-axis" x1="${padL}" y1="${padT}" x2="${padL}" y2="${h-padB}"/>${lines}${xlabels}</svg></div>`}

/* ---------- 読み込み ---------- */
async function openViewer(){let {id,value}=viewerParse($('#viewer-job').value);if(!id)return;showWaiting('データを読み込み中','公開済みファイルを読み取り専用で確認しています...');try{let d=await fetch('/api/data-viewer/'+encodeURIComponent(id)+(value==null?'':'?value='+encodeURIComponent(value)),{cache:'no-store'}).then(r=>r.json());if(!d.ok)return showViewerError(d.error);if(d.value){$('#viewer-job').value=viewerKey(id,d.value)}paintViewerValues(id,d.value||null);condPop?.(false);viewerColsPop?.(false);setViewerTable(d,id);$('#viewer-error').hidden=true;$('#viewer-meta').hidden=false;let vname=d.value?`${d.name} · ${d.value}`:d.name;$('#viewer-name').textContent=vname;$('#viewer-name').title=d.path||vname;$('#viewer-format').textContent=formatName(d.format);$('#viewer-count').textContent=`${Number(d.total_rows??viewerRows.length).toLocaleString()}行 × ${Number(d.total_columns??d.headers.length).toLocaleString()}列`;$('#viewer-modified').textContent=(d.modified||'').replace('T',' ');$('#viewer-note').textContent=d.truncated?`先頭${Number(d.preview_limit).toLocaleString()}行を表示（全${Number(d.total_rows).toLocaleString()}行）`+(d.row_budget_limited?`／${Number(d.total_columns).toLocaleString()}列と幅があるため行数を抑えています（列はすべて出しています）`:''):d.path;applyViewerSearch();refreshDesigner();setViewerView('list')}catch(e){console.error(e);showViewerError('データを読み込めませんでした')}finally{hideWaiting()}}

/* ---------- 表示列・計算列・条件（2.2.0。WaveLog の表示列の編集とフィルタを移した作り。中身は static/viewer-model.js の DRV） ----------
   読み込んだ表（viewerBase）に、対象ごとの表示の設定（viewerSpec = cfg.jobs[i].viewer）を当てる:
   計算列を足す（viewerData.headers・viewerRows）→ 並び・表示・表示名（viewerLayout）→ 帯の条件で絞る（viewerCondRows）→ 検索。
   条件と計算列はデータ一覧・集計表・グラフのどれにも効く。日付のまとめ（年・年月・年月日…）も計算列の1つ
   （案 K。tests/ui-proposals/2026-10-viewer-columns）。集計の組み方と並べ替えは、列の名前で引き継ぐ */
const specClone=v=>JSON.parse(JSON.stringify(v&&typeof v==='object'?v:{}));
function viewerJob(){return cfg?.jobs?.find(j=>j.id===viewerJobId)||null}
function saveViewerSpec(){let j=viewerJob();if(!j)return;let v=specClone(viewerSpec);['cols','calc','filters'].forEach(k=>{if(!v[k]?.length)delete v[k]});if(!v.filters||v.join!=='or')delete v.join;j.viewer=v;dirty()}
/* 読み込んだ表を画面へ（openViewer と自己診断が使う） */
function setViewerTable(d,jobId){viewerData=d;viewerJobId=jobId||'';viewerBase={headers:d.headers||[],rows:d.rows||[]};viewerBaseCols=viewerColumnInfo(viewerBase.rows,viewerBase.headers);viewerSpec=specClone(viewerJob()?.viewer);viewerSort={col:-1,dir:1};viewerPage=1;viewerColSel='';
 pivotState={rows:[],columns:[],values:[],aggregate:'count',showSubtotals:($('#pivot-show-subtotal')?$('#pivot-show-subtotal').checked:true),showGrandTotal:($('#pivot-show-grand')?$('#pivot-show-grand').checked:true)};
 $('#viewer-search').value='';rebuildViewer();viewerFiltered=viewerCondRows.slice()}
function rebuildViewer(rename){if(!viewerBase)return;rename=rename||{};
 let oldH=viewerData?.headers||[],nameOf=i=>{let n=oldH[i];return rename[n]??n},keep={rows:pivotState.rows.map(nameOf),columns:pivotState.columns.map(nameOf),values:pivotState.values.map(nameOf)},sortName=viewerSort.col>=0?nameOf(viewerSort.col):null;
 viewerApplied=DRV.applyView(viewerBase,{calc:viewerSpec.calc});
 let H=viewerApplied.headers,at=n=>H.indexOf(n);
 viewerData={...viewerData,headers:H};viewerRows=viewerApplied.rows;viewerCols=viewerBaseCols.concat(viewerColumnInfo(viewerRows,H,viewerBase.headers.length));
 ['rows','columns','values'].forEach(r=>pivotState[r]=keep[r].map(at).filter(i=>i>=0));if(!pivotState.values.length)pivotState.aggregate='count';
 viewerSort.col=sortName==null?-1:at(sortName);
 layoutViewer();filterViewer()}
function layoutViewer(){viewerLayout=DRV.applyView({headers:viewerData.headers,rows:[]},{cols:viewerSpec.cols})}
function filterViewer(){viewerCondRows=DRV.applyFilters(viewerData.headers,viewerRows,viewerSpec.filters,viewerSpec.join).rows}
/* 表示の設定を変えたあと: calc=計算列（列が増減する）/ cols=並び・表示・表示名 / filters=条件 */
function viewerChanged(kind,opt={}){if(!viewerBase)return;
 if(kind==='calc')rebuildViewer(opt.rename);else if(kind==='cols')layoutViewer();else filterViewer();
 saveViewerSpec();
 if(kind==='cols'){renderViewerList();paintViewerBar()}else applyViewerSearch();
 if(viewerView!=='list'){['rows','columns'].forEach(renderSlot);renderMeasure();buildPivotFields();if(kind==='cols')renderAnalysis()}
 if(!$('#viewer-cols-pop').hidden){paintColsList();if(opt.detail!==false)paintColDetail()}}
/* 今の並びを、全部の列を載せた cols にする（並べ替え・表示の切り替えの土台） */
function fullCols(){let H=viewerData.headers,L=viewerLayout,shown=new Set(L.shown);return L.order.map(i=>{let c={key:H[i],show:shown.has(i)};if(L.labels[i]!==H[i])c.label=L.labels[i];return c})}
function datePartAt(i){i=Number(i);if(!(i>=viewerBaseWidth()))return null;let n=viewerData?.headers?.[i],c=(viewerSpec.calc||[]).find(x=>x.name===n);return c?DRV.datePartOf(c.formula):null}
function dateParts(col){let c=viewerCols[viewerData.headers.indexOf(col)];return DRV.DATE_PARTS.filter(p=>p[0]!=='hour'||!c||c.hasTime)}
function datePartOptions(col,cur){return dateParts(col).map(p=>`<option value="${p[0]}"${p[0]===cur?' selected':''}>${E(p[1])}</option>`).join('')}
/* 日付の列 col を k（year・ym・date…）でまとめた計算列を作る（あればそれを使う）。返すのは列の番号 */
function ensureDatePart(col,k){let name=DRV.datePartName(col,k),at=viewerData.headers.indexOf(name);if(at>=0)return at;
 let cols=fullCols(),pos=cols.findIndex(c=>c.key===col);cols.splice(pos<0?cols.length:pos+1,0,{key:name,show:true});
 viewerSpec={...viewerSpec,calc:[...(viewerSpec.calc||[]),{name,formula:DRV.datePartFormula(col,k)}],cols};
 viewerChanged('calc');return viewerData.headers.indexOf(name)}

/* ---- 帯（データ一覧・集計表・グラフで共通）: 検索｜条件の札｜件数｜表示列 ---- */
const COND_TEXT={contains:(c,v)=>`${c} に「${v}」を含む`,not_contains:(c,v)=>`${c} に「${v}」を含まない`,eq:(c,v)=>`${c} ＝ ${v}`,neq:(c,v)=>`${c} ≠ ${v}`,
 starts:(c,v)=>`${c} が「${v}」で始まる`,ends:(c,v)=>`${c} が「${v}」で終わる`,gt:(c,v)=>`${c} ＞ ${v}`,gte:(c,v)=>`${c} ≧ ${v}`,lt:(c,v)=>`${c} ＜ ${v}`,lte:(c,v)=>`${c} ≦ ${v}`,
 empty:c=>`${c} が空欄`,not_empty:c=>`${c} が空欄以外`};
function labelOf(name){let i=viewerData?.headers?.indexOf(name);return i>=0?fieldName(i):name}
const condText=f=>(COND_TEXT[f.op]||((c,v)=>`${c} ${f.op} ${v}`))(labelOf(f.column),String(f.value??''));
function paintViewerBar(){if(!viewerData)return;let F=viewerSpec.filters||[],H=viewerData.headers,or=viewerSpec.join==='or';
 $('#viewer-cond-label').innerHTML=F.length?`条件 <b>${F.length}</b>`:'条件';
 $('#viewer-conds').innerHTML=F.map((f,n)=>{let bad=!H.includes(f.column),idle=!bad&&!DRV.noValueOp(f.op)&&!String(f.value??'').trim();
  return `${n?`<button type="button" class="vb-join" title="押すと「${or?'すべて満たす（かつ）':'どれかを満たす（または）'}」に切り替えます">${or?'または':'かつ'}</button>`:''}<span class="vb-cond${bad?' is-bad':''}${idle?' is-idle':''}" data-n="${n}"><button type="button" class="vb-ct" title="${E(bad?`列「${f.column}」がありません（この条件は効いていません）`:'押すと直せます')}">${bad?'<i>!</i>':''}${E(condText(f))}</button><b class="vb-x" role="button" title="この条件を外す">×</b></span>`}).join('');
 $('#viewer-cond-clear').hidden=!F.length;
 let total=viewerRows.length,hit=viewerFiltered.length;
 $('#viewer-filter-summary').innerHTML=hit===total?`${total.toLocaleString()}行`:`<b>${hit.toLocaleString()}</b> / ${total.toLocaleString()}行`;
 let all=H.length,shown=viewerLayout?.shown?.length??all;$('#viewer-cols-count').textContent=shown===all?`${all}列`:`${all}列中${shown}`;$('#viewer-cols-open').classList.toggle('is-trim',shown<all);
 $$('#viewer-conds .vb-ct').forEach(b=>b.onclick=e=>{e.stopPropagation();openCondPop(Number(b.parentElement.dataset.n),b.parentElement)});
 $$('#viewer-conds .vb-x').forEach(b=>b.onclick=e=>{e.stopPropagation();let F2=(viewerSpec.filters||[]).slice();F2.splice(Number(b.parentElement.dataset.n),1);viewerSpec={...viewerSpec,filters:F2};condPop?.(false);viewerChanged('filters')});
 $$('#viewer-conds .vb-join').forEach(b=>b.onclick=e=>{e.stopPropagation();viewerSpec={...viewerSpec,join:viewerSpec.join==='or'?'and':'or'};viewerChanged('filters')})}

/* ---- 条件の小窓: 列・比べ方・値。値の下に、その列の値の候補（多い順・件数つき）を出す ---- */
let condEdit=-1;
function condDefaultOp(col){let c=viewerCols[viewerData.headers.indexOf(col)];return c?.date||c?.numeric?'gte':c&&c.kinds<=50?'eq':'contains'}
function openCondPop(n,anchor){if(!viewerData)return;condEdit=n;let f=n>=0?viewerSpec.filters[n]:null,H=viewerData.headers,order=viewerLayout?.order||H.map((_,i)=>i);
 $('#vcp-title').textContent=n>=0?'条件を直す':'条件を足す';$('#vcp-ok').textContent=n>=0?'直す':'足す';$('#vcp-del').hidden=n<0;
 $('#vcp-col').innerHTML=order.map(i=>`<option value="${E(H[i])}">${E(fieldName(i))}${i>=viewerBaseWidth()?'（計算列）':''}</option>`).join('')+(f&&!H.includes(f.column)?`<option value="${E(f.column)}">${E(f.column)}（ありません）</option>`:'');
 $('#vcp-op').innerHTML=DRV.OPS.map(o=>`<option value="${o[0]}">${E(o[1])}</option>`).join('');
 let guess=order.find(i=>{let c=viewerCols[i];return c&&!c.numeric&&!c.date&&c.kinds>=2&&c.kinds<=50}),col=f?f.column:H[guess??order[0]];
 $('#vcp-col').value=col;$('#vcp-op').value=f?f.op:condDefaultOp(col);$('#vcp-value').value=f?String(f.value??''):'';
 paintCondSugg();
 let bar=$('#viewer-bar'),br=bar.getBoundingClientRect(),ar=anchor.getBoundingClientRect(),pop=$('#viewer-cond-pop');
 pop.style.left=Math.max(8,Math.min(ar.left-br.left,br.width-560))+'px';condPop(true);
 (DRV.noValueOp($('#vcp-op').value)?$('#vcp-op'):$('#vcp-value')).focus()}
function paintCondSugg(){let col=$('#vcp-col').value,i=viewerData.headers.indexOf(col),c=viewerCols[i],op=$('#vcp-op').value,box=$('#vcp-sugg'),note=$('#vcp-note'),cur=$('#vcp-value').value.trim();
 let none=DRV.noValueOp(op);$('#vcp-value').hidden=none;box.innerHTML='';note.textContent='';
 if(none||i<0){note.textContent=i<0?'この列は今のファイルにありません':'値は要りません';return}
 const btn=(v,t,cnt)=>`<button type="button" data-v="${E(v)}" class="${String(v)===cur?'on':''}">${E(t)}${cnt!=null?`<small>${cnt.toLocaleString()}</small>`:''}</button>`;
 if(c?.date){let ds=viewerRows.map(r=>DRV.parseDate(r[i])).filter(Boolean).map(t=>`${t.y}-${String(t.m).padStart(2,'0')}-${String(t.d).padStart(2,'0')}`).sort();
  box.innerHTML=ds.length?`<small>この列の日付:</small>${btn(ds[0],'最初 '+ds[0])}${btn(ds[ds.length-1],'最後 '+ds[ds.length-1])}`:'';
  note.textContent='日付は「>= 以上」「<= 以下」で範囲にできます。日付だけ書くと、時刻つきの値も同じ日として一致します';return}
 if(c&&c.kinds<=200){let m=new Map();for(const r of viewerRows){let v=String(r[i]??'').trim();if(v)m.set(v,(m.get(v)||0)+1)}
  let top=[...m].sort((a,b)=>b[1]-a[1]||a[0].localeCompare(b[0],'ja',{numeric:true})).slice(0,12);
  box.innerHTML=top.length?`<small>この列の値:</small>${top.map(([v,n])=>btn(v,v,n)).join('')}${m.size>12?`<small>ほか ${(m.size-12).toLocaleString()} 種類</small>`:''}`:'';return}
 note.textContent='種類の多い列です。値を入れてください（「含む」なら一部だけでも合います）'}
function commitCond(){let f={column:$('#vcp-col').value,op:$('#vcp-op').value,value:$('#vcp-value').value.trim()};
 if(!DRV.noValueOp(f.op)&&!f.value){$('#vcp-note').textContent='値を入れるか、上の候補を押してください';$('#vcp-value').focus();return}
 if(DRV.noValueOp(f.op))f.value='';
 let F=(viewerSpec.filters||[]).slice();if(condEdit>=0)F[condEdit]=f;else F.push(f);viewerSpec={...viewerSpec,filters:F};condPop(false);viewerChanged('filters')}

/* ---- 表示列のパネル（WaveLog の2面）: 左＝列のリスト（チェックで表示・つまみで並べ替え・見本の値）、右＝選んだ列の設定 ---- */
function colSample(i){for(let n=0;n<viewerRows.length&&n<500;n++){let v=viewerRows[n][i];if(v!=null&&String(v).trim()!=='')return String(v)}return ''}
function paintColsPanel(){if(!viewerData||!viewerLayout)return;
 // 帯の下から画面の下（足元の保存の帯の上）までに収める
 let pop=$('#viewer-cols-pop'),top=$('#viewer-bar').getBoundingClientRect().bottom+6,foot=document.querySelector('footer')?.getBoundingClientRect().height||56;
 pop.style.height=Math.max(300,Math.min(600,innerHeight-top-foot-12))+'px';paintColsList();paintColDetail()}
function paintColsList(){let H=viewerData.headers,L=viewerLayout,shown=new Set(L.shown),err=viewerApplied?.calcErrors||{},w=viewerBaseWidth();
 if(!H.includes(viewerColSel))viewerColSel=H[L.order[0]]||'';
 $('#vc-sub').textContent=`${viewerJob()?.name||viewerData.name||''} · 対象ごとに保存（値ごとのファイルも同じ設定）`;
 $('#vc-list').innerHTML=L.order.map(i=>`<div class="vc-ci${H[i]===viewerColSel?' sel':''}${shown.has(i)?'':' off'}" draggable="true" data-key="${E(H[i])}" role="option" aria-selected="${H[i]===viewerColSel}"><i class="vc-grip" title="ドラッグで並べ替え">⋮⋮</i><input type="checkbox" ${shown.has(i)?'checked':''} aria-label="${E(fieldName(i))} を表示"><span class="vc-cn"><b>${E(fieldName(i))}</b>${i>=w?'<i class="vc-tag calc">計算列</i>':''}${viewerCols[i]?.date?'<i class="vc-tag date">日付</i>':''}${err[H[i]]?'<i class="vc-tag bad">式の誤り</i>':''}</span><small>${E(colSample(i))}</small></div>`).join('');
 $$('#vc-list .vc-ci').forEach(row=>{let key=row.dataset.key;
  row.onclick=e=>{if(e.target.matches('input'))return;viewerColSel=key;paintColsList();paintColDetail()};
  row.querySelector('input').onchange=e=>{let cols=fullCols(),c=cols.find(x=>x.key===key);if(!e.target.checked&&cols.filter(x=>x.show).length<=1){e.target.checked=true;return toast('少なくとも1列は表示します')}c.show=e.target.checked;viewerSpec={...viewerSpec,cols};viewerChanged('cols',{detail:false})};
  row.ondragstart=e=>{e.dataTransfer.setData('text/plain',key);e.dataTransfer.effectAllowed='move';row.classList.add('dragging')};
  row.ondragend=()=>row.classList.remove('dragging');
  row.ondragover=e=>{e.preventDefault();let r=row.getBoundingClientRect();row.classList.toggle('drop-before',e.clientY<r.top+r.height/2);row.classList.toggle('drop-after',e.clientY>=r.top+r.height/2)};
  row.ondragleave=()=>row.classList.remove('drop-before','drop-after');
  row.ondrop=e=>{e.preventDefault();let after=row.classList.contains('drop-after');row.classList.remove('drop-before','drop-after');moveCol(e.dataTransfer.getData('text/plain'),key,after)}})}
function moveCol(key,target,after){if(!key||key===target)return;let cols=fullCols(),from=cols.findIndex(c=>c.key===key);if(from<0)return;let [c]=cols.splice(from,1),to=cols.findIndex(x=>x.key===target);if(to<0)return;cols.splice(after?to+1:to,0,c);viewerSpec={...viewerSpec,cols};viewerChanged('cols',{detail:false})}
function stepCol(dir){let cols=fullCols(),i=cols.findIndex(c=>c.key===viewerColSel),j=i+dir;if(i<0||j<0||j>=cols.length)return;[cols[i],cols[j]]=[cols[j],cols[i]];viewerSpec={...viewerSpec,cols};viewerChanged('cols',{detail:false})}
function calcKnownBefore(name){let calc=viewerSpec.calc||[],k=calc.findIndex(c=>c.name===name);return viewerBase.headers.concat(calc.slice(0,k<0?calc.length:k).map(c=>c.name))}
function paintColCheck(i){let el=$('#vc-check');if(!el)return;let H=viewerData.headers,err=viewerApplied?.calcErrors?.[H[i]];
 el.className='vc-check '+(err?'is-bad':'is-ok');el.textContent=err?`✕ ${err}`:`✓ 式は正しく読めます · 見本: ${colSample(i)||'（空）'}`}
function paintColDetail(){let box=$('#vc-detail'),H=viewerData.headers,i=H.indexOf(viewerColSel);if(i<0){box.innerHTML='';return}
 let w=viewerBaseWidth(),calc=i>=w,spec=calc?(viewerSpec.calc||[]).find(c=>c.name===H[i]):null,dp=spec?DRV.datePartOf(spec.formula):null,src=dp?dp[0]:(!calc&&viewerCols[i]?.date?H[i]:null),L=viewerLayout;
 let made=src?new Set(dateParts(src).filter(p=>H.includes(DRV.datePartName(src,p[0]))).map(p=>p[0])):null;
 box.innerHTML=`<div class="vc-cdh"><b>${E(fieldName(i))}</b>${calc?'<i class="vc-tag calc">計算列</i>':''}${viewerCols[i]?.date?'<i class="vc-tag date">日付</i>':''}</div>`
  +(calc?`<label class="vc-fl">列の名前<input id="vc-name" value="${E(H[i])}" maxlength="100"></label><label class="vc-fl">作り方の式<input id="vc-formula" class="mono" value="${E(spec?.formula||'')}" spellcheck="false" maxlength="${DRV.MAX_LEN}"></label><small id="vc-check" class="vc-check"></small>
   <div class="vc-ins"><select id="vc-insert" aria-label="式に列を入れる"><option value="">式に列を入れる…</option>${calcKnownBefore(H[i]).map(n=>`<option value="${E(n)}">${E(n)}</option>`).join('')}</select><details class="vc-fx"><summary>使える関数</summary><div>${DRV.sigs.map(s=>`<button type="button" data-fn="${s[0]}" title="${E(s[2])}">${s[0]}(${E(s[1])})</button>`).join('')}</div></details></div>`
   :`<label class="vc-fl">表示名<input id="vc-label" value="${E(L.labels[i]!==H[i]?L.labels[i]:'')}" placeholder="${E(H[i])}" maxlength="100"></label><small class="vc-muted">元の名前: ${E(H[i])}（空にすると元の名前）</small>`)
  +(src?`<div class="vc-fl"><span>日付から作る（${E(src)}）</span><div class="vc-parts">${dateParts(src).map(p=>`<button type="button" data-part="${p[0]}" class="${made.has(p[0])?'on':''}${dp&&dp[1]===p[0]?' cur':''}" title="${E(made.has(p[0])?'作ってあります（押すとその列へ）':`「${DRV.datePartName(src,p[0])}」の列を作ります`)}">${E(p[1])}</button>`).join('')}</div><small class="vc-muted">作った列は、一覧・条件・集計表・グラフで使えます</small></div>`:'')
  +`<div class="vc-row"><button id="vc-up" type="button" class="secondary" ${L.order[0]===i?'disabled':''}>↑ 上へ</button><button id="vc-down" type="button" class="secondary" ${L.order[L.order.length-1]===i?'disabled':''}>↓ 下へ</button>${calc?'<button id="vc-del" type="button" class="secondary vc-danger">この列を消す</button>':''}<span class="pv-sp"></span><button id="vc-close" type="button">閉じる</button></div>`;
 if(calc)paintColCheck(i);
 $('#vc-up').onclick=()=>stepCol(-1);$('#vc-down').onclick=()=>stepCol(1);$('#vc-close').onclick=()=>viewerColsPop(false);
 box.querySelectorAll('[data-part]').forEach(b=>b.onclick=()=>{let name=DRV.datePartName(src,b.dataset.part);ensureDatePart(src,b.dataset.part);viewerColSel=name;paintColsList();paintColDetail()});
 if(!calc){$('#vc-label').oninput=e=>{let cols=fullCols(),c=cols.find(x=>x.key===H[i]),v=e.target.value.trim();if(v&&v!==H[i])c.label=v;else delete c.label;viewerSpec={...viewerSpec,cols};viewerChanged('cols',{detail:false})};return}
 let name=H[i],timer=0,inp=$('#vc-formula');
 inp.oninput=()=>{clearTimeout(timer);timer=setTimeout(()=>{let r=DRV.check(inp.value,calcKnownBefore(name)),el=$('#vc-check');if(!r.ok){el.className='vc-check is-bad';el.textContent=`✕ ${r.error}`;return}
  viewerSpec={...viewerSpec,calc:viewerSpec.calc.map(c=>c.name===name?{...c,formula:inp.value.trim()}:c)};viewerChanged('calc',{detail:false});paintColCheck(viewerData.headers.indexOf(name))},250)};
 const put=t=>{let a=inp.selectionStart??inp.value.length,b=inp.selectionEnd??a;inp.value=inp.value.slice(0,a)+t+inp.value.slice(b);inp.focus();inp.selectionStart=inp.selectionEnd=a+t.length;inp.dispatchEvent(new Event('input'))};
 $('#vc-insert').onchange=e=>{if(e.target.value)put(`[${e.target.value}]`);e.target.value=''};
 box.querySelectorAll('[data-fn]').forEach(b=>b.onclick=()=>put(b.dataset.fn+'('));
 $('#vc-name').onchange=e=>{let v=e.target.value.trim();if(v===name)return;if(!v||viewerData.headers.includes(v)){e.target.value=name;return toast(v?`「${v}」は、ほかの列と同じ名前です`:'列の名前を入れてください')}
  const swap=t=>String(t).split(`[${name}]`).join(`[${v}]`);
  viewerSpec={...viewerSpec,calc:viewerSpec.calc.map(c=>c.name===name?{...c,name:v}:{...c,formula:swap(c.formula)}),cols:viewerSpec.cols?.map(c=>c.key===name?{...c,key:v}:c),filters:viewerSpec.filters?.map(f=>f.column===name?{...f,column:v}:f)};
  viewerColSel=v;viewerChanged('calc',{rename:{[name]:v}})};
 $('#vc-del').onclick=()=>{let cols=fullCols(),k=cols.findIndex(c=>c.key===name);viewerSpec={...viewerSpec,calc:viewerSpec.calc.filter(c=>c.name!==name),cols:cols.filter(c=>c.key!==name)};viewerColSel=(cols[k+1]||cols[k-1]||{}).key||'';viewerChanged('calc');toast(`「${name}」を消しました`)}}
function addCalcColumn(){if(!viewerData)return;let H=viewerData.headers,n=1;while(H.includes(`計算列${n}`))n++;let name=`計算列${n}`,base=H.includes(viewerColSel)?viewerColSel:H[0];
 let cols=fullCols(),pos=cols.findIndex(c=>c.key===base);cols.splice(pos<0?cols.length:pos+1,0,{key:name,show:true});
 viewerSpec={...viewerSpec,calc:[...(viewerSpec.calc||[]),{name,formula:`[${base}]`}],cols};viewerColSel=name;viewerChanged('calc');
 let inp=$('#vc-formula');if(inp){inp.focus();inp.select()}}

/* ---- 集計表のカラムの［年・月・日 ▾］: まとめ方を選ぶと計算列を作り（あれば使い）、行に置く ---- */
function openPivotDatePop(btn){let pop=$('#pivot-date-pop'),i=Number(btn.dataset.col),col=viewerData.headers[i],placed=new Set(pivotState.rows.concat(pivotState.columns).map(datePartAt).filter(d=>d&&d[0]===col).map(d=>d[1]));
 pop.innerHTML=`<b>「${E(fieldName(i))}」をまとめる</b><small>選ぶと「${E(DRV.datePartName(col,'ym'))}」のような列を作って行に置きます（一覧・条件でも使えます）</small><div class="vc-parts">${dateParts(col).map(p=>`<button type="button" data-part="${p[0]}" class="${placed.has(p[0])?'on':''}">${E(p[1])}</button>`).join('')}</div>`;
 // 下に入りきらなければ、ボタンの上に出す（カラムの一覧の下の方でも切れない）
 pop.hidden=false;let box=(pop.offsetParent||pop.parentElement).getBoundingClientRect(),r=btn.getBoundingClientRect(),h=pop.offsetHeight,below=r.bottom-box.top+4;
 pop.style.top=(below+h>box.height-6?Math.max(6,r.top-box.top-h-4):below)+'px';btn.setAttribute('aria-expanded','true');
 pop.querySelectorAll('[data-part]').forEach(b=>b.onclick=e=>{e.stopPropagation();pop.hidden=true;placeDatePart(col,b.dataset.part,i)})}
function placeDatePart(col,k,src){let at=ensureDatePart(col,k);if(at<0)return;if(pivotState.rows.includes(at)||pivotState.columns.includes(at))return refreshDesigner();
 // 元の列か、同じ列の別のまとめ方が行・列にあれば、そこを置き換える。無ければ行の最後へ
 for(const r of['rows','columns']){let p=pivotState[r].findIndex(x=>{let d=datePartAt(x);return x===src||(d&&d[0]===col)});if(p>=0){pivotState[r][p]=at;return refreshDesigner()}}
 addPivotField('rows',at)}

/* ---------- イベント結線 ---------- */
if($('#viewer-load'))$('#viewer-load').onclick=openViewer;
if($('#viewer-job'))$('#viewer-job').onchange=()=>{$('#viewer-job').value&&openViewer()};
if($('#viewer-search'))$('#viewer-search').oninput=applyViewerSearch;
/* 帯の条件と表示列の小窓（2.2.0） */
condPop=bindPopover('#viewer-cond-add','#viewer-cond-pop');
if($('#viewer-cond-add'))$('#viewer-cond-add').onclick=e=>{e.stopPropagation();if(!$('#viewer-cond-pop').hidden&&condEdit<0)return condPop(false);openCondPop(-1,e.currentTarget)};
if($('#viewer-cond-clear'))$('#viewer-cond-clear').onclick=()=>{viewerSpec={...viewerSpec,filters:[]};delete viewerSpec.join;condPop?.(false);viewerChanged('filters')};
if($('#vcp-col'))$('#vcp-col').onchange=()=>{$('#vcp-op').value=condDefaultOp($('#vcp-col').value);$('#vcp-value').value='';paintCondSugg()};
if($('#vcp-op'))$('#vcp-op').onchange=paintCondSugg;
if($('#vcp-value'))$('#vcp-value').addEventListener('keydown',e=>{if(e.key==='Enter'&&!e.isComposing){e.preventDefault();commitCond()}});
if($('#vcp-sugg'))$('#vcp-sugg').addEventListener('click',e=>{let b=e.target.closest('[data-v]');if(!b)return;$('#vcp-value').value=b.dataset.v;if(['contains','not_contains','starts','ends'].includes($('#vcp-op').value)&&viewerCols[viewerData.headers.indexOf($('#vcp-col').value)]?.kinds<=50)$('#vcp-op').value='eq';paintCondSugg()});
if($('#vcp-sugg'))$('#vcp-sugg').addEventListener('dblclick',e=>{if(e.target.closest('[data-v]'))commitCond()});
if($('#vcp-ok'))$('#vcp-ok').onclick=commitCond;
if($('#vcp-del'))$('#vcp-del').onclick=()=>{let F=(viewerSpec.filters||[]).slice();if(condEdit>=0)F.splice(condEdit,1);viewerSpec={...viewerSpec,filters:F};condPop(false);viewerChanged('filters')};
viewerColsPop=bindPopover('#viewer-cols-open','#viewer-cols-pop',paintColsPanel);
if($('#vc-add'))$('#vc-add').onclick=addCalcColumn;
if($('#vc-all'))$('#vc-all').onclick=()=>{viewerSpec={...viewerSpec,cols:fullCols().map(c=>({...c,show:true}))};viewerChanged('cols')};
if($('#vc-reset'))$('#vc-reset').onclick=()=>{let v={...viewerSpec};delete v.cols;viewerSpec=v;viewerChanged('cols')};
/* 集計表の［年・月・日 ▾］の小窓は、外を押すか Esc で閉じる */
document.addEventListener('click',e=>{let p=$('#pivot-date-pop');if(p&&!p.hidden&&!p.contains(e.target)){p.hidden=true;$$('#pivot-field-list .pv-d').forEach(b=>b.setAttribute('aria-expanded','false'))}});
document.addEventListener('keydown',e=>{let p=$('#pivot-date-pop');if(e.key==='Escape'&&p&&!p.hidden)p.hidden=true});
if($('#viewer-prev'))$('#viewer-prev').onclick=()=>{viewerPage--;renderViewerList()};
if($('#viewer-next'))$('#viewer-next').onclick=()=>{viewerPage++;renderViewerList()};
['list','pivot','chart'].forEach(v=>{let b=$('#vtab-'+v);if(b)b.onclick=()=>setViewerView(v)});
if($('#pivot-field-search'))$('#pivot-field-search').oninput=buildPivotFields;
$$('.viewer-v118 .axis-drop').forEach(z=>{z.ondragover=e=>{e.preventDefault();z.classList.add('over')};z.ondragleave=()=>z.classList.remove('over');z.ondrop=e=>{e.preventDefault();z.classList.remove('over');addPivotField(z.dataset.role,e.dataTransfer.getData('text/plain'))}});
if($('#pivot-measure'))$('#pivot-measure').onchange=()=>setMeasure($('#pivot-measure').value);
if($('#chart-type'))$('#chart-type').onchange=renderAnalysis;
if($('#pivot-clear'))$('#pivot-clear').onclick=()=>{pivotState={rows:[],columns:[],values:[],aggregate:'count',showSubtotals:($('#pivot-show-subtotal')?$('#pivot-show-subtotal').checked:true),showGrandTotal:($('#pivot-show-grand')?$('#pivot-show-grand').checked:true)};refreshDesigner()};
if($('#pivot-show-subtotal'))$('#pivot-show-subtotal').onchange=()=>{pivotState.showSubtotals=$('#pivot-show-subtotal').checked;renderAnalysis()};
if($('#pivot-show-grand'))$('#pivot-show-grand').onchange=()=>{pivotState.showGrandTotal=$('#pivot-show-grand').checked;renderAnalysis()};
/* 出力の形式は「出力…」の小窓で選ぶ（いつも使う設定ではないので、上の文の欄に並べない） */
const pivotExportPop=bindPopover('#pivot-export-open','#pivot-export-pop');
if($('#pivot-export'))$('#pivot-export').onclick=()=>{pivotExportPop?.(false);exportPivot()};
/* ---------- 集計結果のファイル出力（CSV / TXT / EXCEL）。現在の小計・総計の表示設定を反映した集計結果を出力する。 ---------- */
function buildFlatPivotMatrix(){
 if(!viewerData)return null;
 let kind=pivotState.aggregate,value=pivotState.values[0]??null;
 if(!pivotState.rows.length)return null;
 if(kind!=='count'&&value===null)return null;
 let measureLabel=kind==='count'?'件数':`${fieldName(value)} の${AGG_LABEL[kind]}`;
 let opts={subtotals:pivotState.showSubtotals!==false,grand:pivotState.showGrandTotal!==false};
 let model=buildPivot(viewerFiltered,pivotState.rows,pivotState.columns,value,kind,opts);
 let R=pivotState.rows.length,C=pivotState.columns.length,rowNames=pivotState.rows.map(fieldName);
 let colLabel=cl=>cl.type==='all'?measureLabel:cl.type==='grand'?'総計':cl.type==='subtotal'?((cl.path[cl.path.length-1]||'(空欄)')+' 小計'):(cl.path.join(' / ')||'(空欄)');
 let header=rowNames.map(n=>n||'(空欄)');
 if(C===0)header.push(measureLabel);else model.colLeaves.forEach(cl=>header.push(colLabel(cl)));
 let matrix=[header];
 model.rowLeaves.forEach(rl=>{
  let cells=[];
  if(rl.type==='grand'){cells.push('総計');for(let k=1;k<R;k++)cells.push('');}
  else if(rl.type==='subtotal'){let p=rl.path.length;for(let k=0;k<R;k++){if(k<p-1)cells.push(rl.path[k]||'(空欄)');else if(k===p-1)cells.push((rl.path[k]||'(空欄)')+' 小計');else cells.push('');}}
  else{for(let k=0;k<R;k++)cells.push(rl.path[k]!==undefined?(rl.path[k]||'(空欄)'):'');}
  model.colLeaves.forEach(cl=>{let v=model.cell(rl.id,cl.id);cells.push(v===null||v===undefined?'':(typeof v==='number'?String(v):String(v)));});
  matrix.push(cells);
 });
 return {matrix};
}
async function exportPivot(){
 let built=buildFlatPivotMatrix();
 if(!built){toast('先に、カラムの［行］を押して表を作ってください');return}
 let fmt=$('#pivot-export-format')?$('#pivot-export-format').value:'csv',base=(viewerData&&viewerData.name)||'集計結果';
 showWaiting('集計結果を出力中','ファイルを作成しています...');
 try{
  let r=await fetch('/api/data-viewer/export-pivot',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({format:fmt,matrix:built.matrix,name:base})});
  if(!r.ok){let d=await r.json().catch(()=>({}));toast(d.error||'出力に失敗しました');return}
  let blob=await r.blob(),cd=r.headers.get('Content-Disposition')||'',m=cd.match(/filename\*=UTF-8''([^;]+)/),fname=m?decodeURIComponent(m[1]):`${base}.${fmt}`;
  let url=URL.createObjectURL(blob),a=document.createElement('a');a.href=url;a.download=fname;document.body.appendChild(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(url),4000);
  toast('集計結果を出力しました');
 }catch{toast('出力に失敗しました')}finally{hideWaiting()}
}


/* ==== マスタの一覧（読取マスタ・ファイル結合・Power Query で共通）=========================
   1件1行（名前と、右に短い形）にして、数十件を一度に見渡せるようにする（2.8.0。それまでは名前・形・用途メモを
   積んだ札で、1件が5〜6行あり、30件のうち6件しか見えなかった）。用途メモや形の詳しいことは、名前にかざすと出る。
   種類があるもの（読取マスタの固定長／区切り）は、行の左の色の帯と、種類ごとの見出し（件数と意味つき・上に残る）で示し、
   上の札で種類を絞り込める。印の文字を行ごとに並べないのは、そのぶん名前が切れるため。
   opt: items・query・current（選んでいる id）・text(x)（検索の対象）・meta(x)・title(x)・empty・open(id)
        groups: [{key,label,cls,note,of(x)}]（無ければ見出しも絞り込みも出さない）・warn(x)（形の代わりに出す注意） */
const masterFilter={};
function renderMasterList(box,opt){
 if(!box)return;
 let q=String(opt.query||'').trim().toLowerCase();
 let all=opt.items||[],hit=all.filter(x=>!q||opt.text(x).toLowerCase().includes(q));
 let groups=opt.groups||[],key=box.id,pick=groups.find(g=>g.key===masterFilter[key]);
 let shown=pick?hit.filter(pick.of):hit;
 let chips=groups.length?`<div class="ml-chips" role="radiogroup" aria-label="種類で絞り込む">`
   +[{key:'',label:'すべて',n:''},...groups.map(g=>({key:g.key,label:g.label,n:hit.filter(g.of).length}))]
    .map(c=>`<button type="button" role="radio" data-k="${E(c.key)}" class="${(pick?.key||'')===c.key?'on':''}" aria-checked="${(pick?.key||'')===c.key}">${E(c.label)} <b>${c.n}</b></button>`).join('')+'</div>':'';
 let row=(x,g)=>{let w=opt.warn?.(x);
  return `<button type="button" class="ml-row${g?' ml-'+g.cls:''}${opt.current===x.id?' on':''}" data-id="${E(x.id)}" title="${E(opt.title(x))}">`
   +`<span class="ml-name">${E(x.name)}</span><span class="ml-meta${w?' is-warn':''}">${E(w||opt.meta(x))}</span></button>`};
 let body;
 if(!shown.length)body=`<p class="lay-empty-note">${q?'見つかりませんでした':pick?`${E(pick.label)}のものはありません`:E(opt.empty)}</p>`;
 else if(groups.length)body=(pick?[pick]:groups).map(g=>{let xs=shown.filter(g.of);if(!xs.length)return '';
   return `<div class="ml-group ml-${g.cls}"><i class="lay-tag ${g.cls}">${E(g.label)}</i><b>${xs.length}件</b><span>${E(g.note||'')}</span></div>`+xs.map(x=>row(x,g)).join('')}).join('');
 else body=shown.map(x=>row(x)).join('');
 // 件数・種類の札・絞り込みの要約は、画面の上の道具の段（対象ファイルと同じ形。2.10.0）に出す。
 let sec=box.closest('section'),slot=sec?.querySelector('.ml-chips-slot');
 if(slot)slot.innerHTML=chips;
 box.innerHTML=`<div class="ml-scroll${groups.length&&!pick?' has-group':''}">${body}</div>`;
 let count=sec?.querySelector('.ml-count');
 if(count)count.innerHTML=(q||pick?`${shown.length} / ${all.length}`:`${all.length}`)+'<small>件</small>';
 let sum=sec?.querySelector('[data-filter-summary]');
 if(sum)sum.textContent=[q?`「${String(opt.query).trim()}」`:'',pick?pick.label:''].filter(Boolean).join('・')||'すべて';
 sec?.querySelector('[data-filter-btn]')?.classList.toggle('is-set',!!(q||pick));
 sec?.querySelector('[data-search-btn]')?.classList.toggle('is-set',!!q);
 (slot||box).querySelectorAll('.ml-chips button').forEach(b=>b.onclick=()=>{masterFilter[key]=b.dataset.k;renderMasterList(box,opt)});
 box.querySelectorAll('.ml-row').forEach(b=>b.onclick=()=>opt.open(b.dataset.id));
 // 選んでいる行を見える所へ（開き直したとき・保存したあとに見失わない）。
 // 止める位置は行の頭にそろえる（上に残る見出しの下に、欠けた行を残さない）。
 let on=box.querySelector('.ml-row.on'),sc=box.querySelector('.ml-scroll');
 if(on&&sc&&(on.offsetTop<sc.scrollTop||on.offsetTop+on.offsetHeight>sc.scrollTop+sc.clientHeight)){
  let gh=sc.classList.contains('has-group')?(sc.querySelector('.ml-group')?.offsetHeight||0):0;
  let top=x=>Math.max(0,x.offsetTop-(x.classList.contains('ml-group')?0:gh)),max=sc.scrollHeight-sc.clientHeight;
  let want=on.offsetTop-sc.clientHeight/3,fit=[...sc.querySelectorAll('.ml-row,.ml-group')].filter(x=>top(x)<=max);
  let r=fit.find(x=>x.offsetTop>=want)||fit[fit.length-1];
  if(r)sc.scrollTop=top(r);
 }
}
/* ==== テキスト: 入力の種類と、読取マスタ ============================
   RNEはサーバーが表の形を知っているが、テキストは知らない。どこで切るかを
   こちらで決めて名前を付けて持つ ―― それが読取マスタ。対象の登録からは
   「どのファイルを」「どのマスタで切るか」の2つだけを選ぶ。 */
function currentSource(){return $('.src-btn.on')?.dataset.src||'rne'}
function setSource(src){
 src=$$('.src-btn').some(b=>b.dataset.src===src)?src:'rne';
 $$('.src-btn').forEach(b=>{let on=b.dataset.src===src;b.classList.toggle('on',on);b.setAttribute('aria-selected',String(on))});
 $$('.src-pane').forEach(x=>x.classList.toggle('on',x.dataset.src===src));
 // RNEを調べる道具は、RNEのときだけ意味がある。出したままにすると、押しても
 // 何も起きないボタンが並ぶ（押せるのに効かない、がいちばん分かりにくい）。
 let tool=$('.editor-tab[data-etab="inspect"]');
 if(tool){tool.hidden=(src!=='rne');if(src!=='rne'&&tool.classList.contains('on'))setEditorTab('basic')}
 let period=$('.editor-tab[data-etab="period"]');
 if(period)period.hidden=(src!=='rne');
 // 値ごとに分けて出すのも RNE だけ（条件と表側を API で変えるため）。同じ理由で隠す
 let vtab=$('.editor-tab[data-etab="variant"]');
 if(vtab){vtab.hidden=(src!=='rne');if(src!=='rne'&&vtab.classList.contains('on'))setEditorTab('basic')}
 // 番号は「上から何番目か」を表す。隠したぶんを飛ばすと 1・2・4 と並び、
 // 3が押せないのかと探すことになる。見えているものへ振り直す。
 // 出力の表の名前は、入力の種類で自然な既定が違う。RNEは業務の呼び名（仕掛など）が
 // そのまま入るが、手元のファイルから作るもの（テキスト・結合）にはその手がかりが
 // 無いので DATA を既定にする。
 // 書き換えるのは、まだ既定のままのときだけ（利用者が入れた名前には触らない）。
 let tb=$('#m-table');
 if(tb){
  let now=tb.value.trim(),local=(src!=='rne');
  if(local&&(!now||now==='仕掛'))tb.value=TEXT_TABLE_DEFAULT;
  else if(!local&&now===TEXT_TABLE_DEFAULT)tb.value='仕掛';
 }
 let n=0;
 $$('.editor-tab:not(.etab-tool)').forEach(t=>{
  let badge=t.querySelector('.etab-badge');
  if(t.hidden||!badge)return;
  badge.textContent=String(++n);
 });
 refreshTypeHint();
}
$$('.src-btn').forEach(b=>b.onclick=()=>{setSource(b.dataset.src);folderDefaults(b.dataset.src);askFolder(true);dirty()});
/* ---- 入力の種類「フォルダー」（中を下の階層まで読んで、1 件 1 行の一覧にする） ----
   選ぶだけで全部を一覧にし、条件は足したぶんだけを出す（既定で済む物を最初から並べない）。
   条件は folderSpec に持ち、変えるたびに試し読み（/api/folder-peek）をやり直す。条件を増やすときは FOLDER_CONDS に 1 行足す。 */
const FOLDER_INCLUDE=[['all','両方'],['file','ファイルだけ'],['folder','フォルダーだけ']];
const FOLDER_DEPTHS=[[0,'すべての階層'],[1,'この直下だけ'],[2,'2 階層まで'],[3,'3 階層まで'],[4,'4 階層まで'],[5,'5 階層まで']];
const folderDepth=n=>(FOLDER_DEPTHS.find(x=>x[0]===n)||[n,n+' 階層まで'])[1];
const FOLDER_CONDS=[
 {k:'depth',add:'深さを決める',none:0,say:v=>folderDepth(v),label:'深さ',
  field:v=>`<select>${[...FOLDER_DEPTHS,...(v>5?[[v,folderDepth(v)]]:[])].map(([n,t])=>`<option value="${n}" ${n===v?'selected':''}>${E(t)}</option>`).join('')}</select>`,read:i=>Number(i.value)||0},
 {k:'pattern',add:'ファイル名で絞る',none:[],say:v=>v.join('; ')+' だけ',label:'ファイル名',ph:'例: *.xlsx; *.csv',note:'; で区切る・* は何文字でも'},
 {k:'exclude',add:'フォルダーを除く',none:[],say:v=>v.join('; ')+' を除く',label:'除くフォルダー',ph:'例: tmp; backup',note:'; で区切る・その中も読みません'},
 {k:'hidden',add:'隠しファイルも入れる',none:false,say:()=>'隠しファイルも入れる'}];
let folderSpec={},folderEditing='',folderSeq=0,folderTimer=0,folderPeek=null,folderWide=false,folderAuto=false,folderUnread=false;
const folderHas=(f,c)=>Array.isArray(c.none)?!!f?.[c.k]?.length:!!f?.[c.k];
// 一覧の行での短い言い方。brief は行に出す文（「ファイルだけ・条件 2」。窓の「条件」の段と同じ数え方）、full は載せたときに出す中身
function folderRules(f){
 let only=f?.include&&f.include!=='all'?FOLDER_INCLUDE.find(x=>x[0]===f.include)?.[1]:'';
 let conds=FOLDER_CONDS.filter(c=>folderHas(f,c)).map(c=>c.say(f[c.k]));
 return {brief:[only,conds.length?`条件 ${conds.length}`:''].filter(Boolean).join('・'),full:[only,...conds].filter(Boolean)};
}
function currentFolder(){let path=($('#m-folder-path')?.value||'').trim();return path?{...folderSpec,path}:{}}
function fillFolder(f){
 folderSpec={include:f?.include||'all',depth:f?.depth||0,pattern:[...(f?.pattern||[])],exclude:[...(f?.exclude||[])],hidden:!!f?.hidden};
 $('#m-folder-path').value=f?.path||'';folderEditing='';folderPeek=null;folderWide=false;folderAuto=false;folderUnread=false;renderFolderRule();
}
function renderFolderRule(){renderFolderConds();renderFolderEdit()}
function renderFolderConds(){
 $('#m-folder-include').innerHTML=FOLDER_INCLUDE.map(([v,t])=>`<button type="button" role="radio" aria-checked="${folderSpec.include===v}" data-v="${v}">${t}</button>`).join('');
 // 並びは変えない（足した条件も同じ場所で色だけが変わる。探し直させない）
 $('#m-folder-conds').innerHTML=FOLDER_CONDS.map(c=>{let on=folderHas(folderSpec,c),open=folderEditing===c.k;
  return `<span class="fd-cond${on?' on':''}${open?' open':''}"><button type="button" data-k="${c.k}" ${c.label?`aria-expanded="${open}"`:`aria-pressed="${on}"`} title="${on&&c.label?'押すと直せます':''}">${on?E(c.say(folderSpec[c.k]))+(c.label?'<i>▾</i>':''):'＋ '+c.add}</button>${on?`<button type="button" class="fd-off" data-off="${c.k}" aria-label="${E(c.say(folderSpec[c.k]))}を外す" title="外す">×</button>`:''}</span>`}).join('');
}
function renderFolderEdit(){
 let c=FOLDER_CONDS.find(x=>x.k===folderEditing&&x.label),box=$('#m-folder-edit');box.hidden=!c;
 if(!c){box.innerHTML='';return}
 let v=folderSpec[c.k];
 box.innerHTML=`<label><span>${c.label}</span>${c.field?c.field(v):`<input value="${E(v.join('; '))}" placeholder="${E(c.ph)}"><small>${c.note}</small>`}</label>`;
 let i=box.querySelector('input,select');
 // 打っているあいだは札だけを描き直す（欄を描き直すと、文字の位置と、続けて押した札が失われる）
 i.oninput=()=>{folderSpec[c.k]=c.read?c.read(i):i.value.split(/[;,、\n]/).map(x=>x.trim()).filter(Boolean);renderFolderConds();askFolder()};
 i.onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing){e.preventDefault();folderEditing='';renderFolderRule()}};
 i.focus();
}
// 試し読み。続けて直しているあいだは待ち、最後に頼んだ答えだけを出す
function askFolder(now){
 let n=++folderSeq,f=currentFolder(),box=$('#m-folder-peek');clearTimeout(folderTimer);
 $('.src-pane[data-src="folder"]').classList.toggle('is-first',!f.path);   // 場所が決まるまでは、次にすることだけを出す
 box.hidden=currentSource()!=='folder';$('#m-folder-line').hidden=box.hidden||!f.path;if(box.hidden)return;
 if(!f.path){folderPeek=null;return renderFolderPeek()}
 box.classList.add('is-reading');if(!folderPeek)renderFolderPeek();
 folderTimer=setTimeout(async()=>{
  let d=await fetch('/api/folder-peek',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({folder:f})}).then(r=>r.json()).catch(()=>null);
  if(n!==folderSeq)return;
  folderPeek=d||{ok:false,error:'読み取れませんでした'};box.classList.remove('is-reading');renderFolderPeek();
 },now?0:350);
}
const folderBytes=n=>n===''||n==null?'':Number(n)>=1073741824?(n/1073741824).toFixed(1)+' GB':relBytes(n);
function renderFolderPeek(){
 let box=$('#m-folder-peek'),d=folderPeek,path=($('#m-folder-path').value||'').trim();
 if(!d||!d.ok){
  box.classList.toggle('is-reading',!!path&&!d);
  box.innerHTML=`<p class="fd-empty${d?' is-ng':''}">${!path?'フォルダーを選ぶと、下の階層まで読んだ一覧がここに出ます':d?E(d.error||'読み取れませんでした'):'フォルダーを読んでいます…'}</p>`;return}
 let at=Object.fromEntries(d.columns.map((c,i)=>[c.name,i])),cell=(r,n)=>r[at[n]]??'',isDir=r=>cell(r,'種類')==='フォルダー',num=n=>Number(n).toLocaleString('ja-JP');
 let fileOnly=folderSpec.include==='file',noted=d.rows.some(r=>cell(r,'状態')),unread=new Set(d.unread_at.map(x=>x.path)),isBad=r=>unread.has(cell(r,'相対パス')),parent=r=>cell(r,'親フォルダー')==='.'?'（直下）':cell(r,'親フォルダー');
 let below=(r,k,f)=>cell(r,k)===''?'<span class="fd-none">—</span>':f(cell(r,k));
 // 見る列は、選んだ物で意味を持つものだけ（ファイルだけなら「配下のファイル」の代わりに場所を出す）
 let cols=folderWide?d.columns.map(c=>({t:c.name+(/サイズ$/.test(c.name)?'<small>バイト</small>':''),n:c.type==='integer',v:r=>E(c.name==='親フォルダー'?parent(r):cell(r,c.name))})):[
  {t:'名前',v:r=>`<i class="fd-ic${isDir(r)?' is-dir':''}"></i>${E(cell(r,'名前'))}`,tree:!fileOnly},
  ...(fileOnly?[{t:'親フォルダー',v:r=>E(parent(r))}]:[]),
  {t:'サイズ',n:1,v:r=>isDir(r)?below(r,'配下のサイズ',folderBytes):folderBytes(cell(r,'サイズ'))},{t:'更新日時',v:r=>E(cell(r,'更新日時'))},
  ...(fileOnly?[]:[{t:'配下のファイル数',n:1,v:r=>isDir(r)?below(r,'配下のファイル数',num):''}]),
  ...(noted?[{t:'状態',v:r=>`<span class="${isBad(r)?'fd-bad':'fd-state'}">${E(cell(r,'状態'))}</span>`}]:[])];
 let counts=[...(fileOnly?[]:[`フォルダー <b>${num(d.folders)}</b>`]),...(folderSpec.include==='folder'?[]:[`ファイル <b>${num(d.files)}</b>`])].join('・');
 let f=normalizeFormat($('#m-format')?.value),table=$('#m-table').value.trim();
 box.innerHTML=`<header><b>できる一覧</b><span class="fd-count">${counts}${d.cut?'（ここまでで試し読みを止めました。実行のときは全部読みます）':''}</span>`
  +(d.unread?`<button type="button" class="fd-unread" aria-expanded="${folderUnread}">⚠ 読めない所 ${num(d.unread)}<i>${folderUnread?'▴':'▾'}</i></button>`:'')
  +`<span class="fd-gap"></span><span class="fd-more">右に続きの列あり</span><span class="fd-to" title="形式とファイル名は、タブ「ファイル名」で変えられます">出力 <b>${E(formatName(f))}</b>${['sqlite3','accdb'].includes(f)&&table?`・テーブル <b>${E(table)}</b>`:''}</span><button type="button" class="fd-wide" aria-pressed="${folderWide}">${folderWide?'おもな列だけにする':`全 ${d.columns.length} 列を見る`}</button></header>`
  +(d.unread&&folderUnread?`<ul class="fd-places">${d.unread_at.map(x=>`<li><b>${E(folderName(d.folder)+(d.folder.includes('\\')?'\\':'/')+x.path)}</b>${E(x.why)}</li>`).join('')}${d.unread>d.unread_at.length?`<li>ほか ${num(d.unread-d.unread_at.length)} か所</li>`:''}<li class="fd-note">この中の物は一覧に入りません</li></ul>`:'')
  +(d.rows.length?`<div class="fd-wrap"><div class="fd-scroll"><table class="${folderWide?'is-wide':''}"><thead><tr>${cols.map(c=>`<th class="${c.n?'num':''}">${c.t}</th>`).join('')}</tr></thead><tbody>${d.rows.map(r=>`<tr class="${isDir(r)?'is-dir':''}${isBad(r)?' is-bad':''}">${cols.map(c=>`<td class="${c.n?'num':''}"${c.tree?` style="--lv:${Number(cell(r,'階層'))||0}"`:''}>${c.v(r)}</td>`).join('')}</tr>`).join('')}</tbody></table></div></div>`
   :'<p class="fd-empty">条件に合う物がありません。上の条件を見直してください</p>')
  +(d.total>d.rows.length?`<footer>先頭の ${num(d.rows.length)} 行だけを見せています（実行すると全部が出ます）</footer>`:'');
 let sc=box.querySelector('.fd-scroll'),more=()=>box.classList.toggle('has-more',!!sc&&sc.scrollLeft+sc.clientWidth<sc.scrollWidth-4);
 more();if(sc)sc.onscroll=more;   // 右に列が残っているあいだだけ、続きの印を出す
}
if($('#m-folder-path')){
 let i=$('#m-folder-path');enhancePathInput(i,'folder');
 i.addEventListener('input',()=>{folderPeek=null;askFolder()});i.addEventListener('change',()=>{nameFromFolder();askFolder(true)});
 $('#m-folder-pick').onclick=async()=>{let p=await browse('folder',i.value);if(!p)return;let rel=wasRelativePath(i);i.value=p;if(rel)await convertPath(i,'relative');i._refreshPathControl?.();folderPeek=null;nameFromFolder();askFolder(true);
  $('.sect-input').scrollIntoView({block:'start',behavior:'smooth'})};   // 選んだ場所と、できる一覧がひと目で入る位置へ
 $('#m-folder-include').onclick=e=>{let b=e.target.closest('[data-v]');if(!b)return;folderSpec.include=b.dataset.v;renderFolderRule();askFolder(true)};
 $('#m-folder-conds').onclick=e=>{let b=e.target.closest('button');if(!b)return;let c=FOLDER_CONDS.find(x=>x.k===(b.dataset.off||b.dataset.k));
  if(b.dataset.off||!c.label){folderSpec[c.k]=b.dataset.off?structuredClone(c.none):!folderSpec[c.k];if(folderEditing===c.k)folderEditing='';renderFolderRule();return askFolder(true)}
  folderEditing=folderEditing===c.k?'':c.k;renderFolderRule()};
 $('#m-folder-peek').onclick=e=>{if(e.target.closest('.fd-wide')){folderWide=!folderWide;renderFolderPeek()}
  else if(e.target.closest('.fd-unread')){folderUnread=!folderUnread;renderFolderPeek()}};
 ['#m-format','#m-table'].forEach(s=>$(s).addEventListener('change',()=>{folderAuto=false;if(folderPeek)renderFolderPeek()}));
}
/* 新しい対象でフォルダーを選んだら、形式・名前まで先に埋める（利用者が触った値には触らない）。
   一覧は「データベースとして引く」ための物なので、形式の既定は SQLite3。 */
const isNewJob=()=>!cfg.jobs.some(j=>j.id===editing?.id);
function folderDefaults(src){
 let f=$('#m-format');if(!isNewJob())return;
 if(src==='folder'&&normalizeFormat(f.value)===DEFAULT_FORMAT){f.value='sqlite3';folderAuto=true}
 else if(src!=='folder'&&folderAuto&&normalizeFormat(f.value)==='sqlite3'){f.value=DEFAULT_FORMAT;folderAuto=false}
 else return;
 syncOutputExtension();
}
function nameFromFolder(){
 let n=folderName($('#m-folder-path').value).replace(/[:*?"<>|]/g,'');if(!isNewJob()||!n||/^\.+$/.test(n))return;
 if($('#m-name').value.trim()==='新しい対象')$('#m-name').value=n+'の一覧';
 let o=$('#m-output-file');if(outputStem(o.value)==='NEW'){o.value=n+'の一覧';syncOutputExtension()}
}
async function loadLayouts(force){
 if(layoutCache.length&&!force)return layoutCache;
 try{
  let d=await fetch('/api/text-layouts',{cache:'no-store'}).then(r=>r.json());
  layoutCache=d.items||[];layoutMeta={encodings:d.encodings||[],units:d.units||[],trims:d.trims||[],
   modes:d.modes||[],delimiters:d.delimiters||[],quotes:d.quotes||[],
   types:d.types||[],stamp_formats:d.stamp_formats||[],max_scale:d.max_scale||9,
   date_format_default:d.date_format_default||'YYYYMMDD',datetime_format_default:d.datetime_format_default||'YYYYMMDDHHMMSS',
   type_formats:d.type_formats||{}};
 }catch{layoutCache=[]}
 return layoutCache;
}
async function fillLayoutPicker(selected){
 let sel=$('#m-layout');if(!sel)return;
 let items=await loadLayouts();
 sel.innerHTML='<option value="">選択してください</option>'+items.map(x=>
  `<option value="${E(x.id)}">${E(x.name)}（${E(x.shape||x.columns.length+'列')}）</option>`).join('');
 sel.value=selected||'';
 let note=$('#m-layout-note');
 if(note){
  let cur=items.find(x=>x.id===sel.value);
  let typed=cur?(cur.columns||[]).filter(c=>(c.type||'text')!=='text').length:0;
  let fmt=$('#m-format')?.value||'';
  let keeps=layoutMeta.type_formats&&layoutMeta.type_formats[fmt];
  note.textContent=cur?`${cur.name}: ${cur.columns.map(c=>c.name).slice(0,6).join('・')}${cur.columns.length>6?' ほか':''}`
    +(typed?` ／ 型あり ${typed}列（${keeps===false?'この形式は型を持てません。値の形だけそろいます':'数値・日付として出ます'}）`:'')
   :(items.length?'どの位置で切るかは「読取マスタ」で決めます。上から選んでください。'
    :'読取マスタがまだありません。上の「マスタを開く」から作成してください。');
 }
}
if($('#m-layout'))$('#m-layout').onchange=()=>{fillLayoutPicker($('#m-layout').value);dirty()};
if($('#m-layout-open'))$('#m-layout-open').onclick=()=>{$('#editor').close();document.querySelector('[data-p="layouts"]')?.click()};
if($('#m-text-pick'))$('#m-text-pick').onclick=async()=>{
 let p=await browse('file',$('#m-text-path').value,[['テキスト','*.txt'],['すべて','*.*']],'テキストファイル');
 if(p){let i=$('#m-text-path'),wasRel=wasRelativePath(i);i.value=p;if(wasRel)await convertPath(i,'relative');i._refreshPathControl?.()}};
if($('#m-text-check'))$('#m-text-check').onclick=async()=>{
 let path=($('#m-text-path')?.value||'').trim();
 if(!path)return toast('テキストファイルを入れてください');
 let lay=layoutCache.find(x=>x.id===$('#m-layout')?.value);
 if(!lay)return toast('先に読取マスタを選んでください');
 let d=await fetch('/api/text-preview',{method:'POST',headers:{'Content-Type':'application/json'},
   body:JSON.stringify({path,layout:lay,lines:5})}).then(r=>r.json()).catch(()=>null);
 if(!d||!d.ok)return toast(d?.error||'読み取れませんでした');
 toast(`読めました: ${d.stat.rows}行を切り出しました（${d.headers.length}列）`);
};
/* ---- 読取マスタの画面 ----
   読み方は2通り（2.8.0）。固定長は「開始・長さ」で切り、区切りは「区切りで分けた何番目の項目か」で取る。
   画面は1つにして、違うところ（区切りの欄・位置の数え方と囲み文字・列の欄）だけを読み方で出し分ける。
   並びは仕事の順: ① 読み方 → 見本のファイル → ② 切り出す列 → ③ できあがり。保存は見出しの右に置き、
   取り消せない削除は下へ離す（隣に並べると押し間違える）。 */
function layBlank(){return {id:'',name:'',description:'',mode:'fixed',delimiter:'comma',delimiter_text:'',quote:'double',collapse:false,
 encoding:'cp932',unit:'byte',trim:'both',skip_head:0,skip_tail:0,skip_blank:true,header_row:false,sample_path:'',
 columns:[{name:'列1',start:1,length:10,field:1,type:'text',scale:0,format:'',note:''}]}}
const layIsDelim=l=>(l&&l.mode)==='delimited';
/* 区切りの呼び名（navi_text.delimiter_label と同じ言い方）。 */
function layDelimLabel(){
 let k=layEditing?.delimiter,t=$('#lay-delim-text')?.value||'';
 if(k==='custom')return `「${t}」`;if(k==='regex')return `正規表現 ${t}`;
 return String((layoutMeta.delimiters.find(x=>x.value===k)||{}).label||k).split('（')[0];
}
/* 型ごとの「詳細」欄。小数は桁数、日付・日時は書式。文字と整数には無い（押しても効かない
   欄は、空にするのではなく使えないと分かる見た目にする）。 */
function layTypeDefaultFormat(t){
 return t==='date'?layoutMeta.date_format_default:t==='datetime'?layoutMeta.datetime_format_default:'';
}
function layTypeLabel(t){return (layoutMeta.types.find(x=>x.value===t)||{}).label||t}
function layTypeNote(t){return (layoutMeta.types.find(x=>x.value===t)||{}).note||''}
function layFillSelect(el,items,value){
 if(!el)return;el.innerHTML=items.map(x=>`<option value="${E(x.value)}">${E(x.label)}</option>`).join('');el.value=value;
}
/* 何も選んでいないときの右側（読取マスタ・ファイル結合・Power Query で共通）。作り方の入口と、最近直した物。
   opt: title・note・ways [{label,note,run}]・items・line(x)（中身の1行）・open(id) */
function renderMasterGuide(el,opt){
 if(!el)return;
 let recent=(opt.items||[]).filter(x=>x.updated_at).sort((a,b)=>String(b.updated_at).localeCompare(String(a.updated_at))).slice(0,6);
 let used=x=>(x.used_by||[]).length?` · <i class="is-used">${x.used_by.length}件の対象が使用中</i>`:'';
 el.innerHTML=`<h2>${E(opt.title)}</h2><div class="mst-cards is-ways">`
  +opt.ways.map((w,i)=>`<button type="button" class="secondary" data-way="${i}"><b>${E(w.label)}</b><small>${E(w.note)}</small></button>`).join('')+'</div>'
  +(recent.length?'<h3>最近直した物</h3><div class="mst-cards is-recent">'+recent.map(x=>`<button type="button" class="secondary"${x.mode?` data-kind="${E(x.mode)}"`:''} data-id="${E(x.id)}" title="${E(x.name)}">`
    +`<b>${E(x.name)}</b><small>${E(opt.line(x))}</small>${x.description?`<small>${E(x.description)}</small>`:''}<small>${E(layWhen(x.updated_at))} に保存${used(x)}</small></button>`).join('')+'</div>':'')
  +`<p>${E(opt.note)}</p>`;
 el.querySelectorAll('[data-way]').forEach(b=>b.onclick=()=>opt.ways[Number(b.dataset.way)].run());
 el.querySelectorAll('[data-id]').forEach(b=>b.onclick=()=>opt.open(b.dataset.id));
}
/* 読み方の印。一覧・切り替え・まとめの見出しで同じ言葉と色にする（固定長＝青緑、区切り＝紫）。 */
function layRenderList(){
 renderMasterList($('#lay-list'),{items:layoutCache,query:laySearch,current:layEditing?.id,
  text:x=>[x.name,x.description,...(x.columns||[]).map(c=>c.name)].join(' '),
  groups:[{key:'fixed',label:'固定長',cls:'fx',note:'位置で切る',of:x=>!layIsDelim(x)},
          {key:'delimited',label:'区切り',cls:'dl',note:'記号・決まりで分ける',of:layIsDelim}],
  meta:x=>`${x.columns.length}列`,
  title:x=>[x.name,x.shape,x.encoding,(x.used_by||[]).length?`${x.used_by.length}件の対象が使用中`:'',x.description].filter(Boolean).join('\n'),
  empty:'まだ登録がありません。「新規作成」から作れます。',
  open:layPick});
 renderMasterGuide($('#lay-empty'),{title:'読取マスタを開くか、作ります',items:layoutCache,line:x=>x.shape||`${x.columns.length}列`,open:layPick,
  note:'作ったマスタは、対象ファイルの登録で「テキスト」を選ぶと使えます。',
  ways:[{label:'見本のファイルから作る',note:'見本から、区切りと列を見つけます',run:layFromSample},
        {label:'位置で切る決まりを作る',note:'開始位置と長さを、1列ずつ決めます',run:async()=>{if(await layLeave())layOpen(null)}},
        {label:'ファイルから取り込む',note:'書き出した EXCEL・JSON を読みます',run:()=>$('#lay-import').click()}]});
}
async function layPick(id){if(id!==layEditing?.id&&await layLeave())layOpen(layoutCache.find(x=>x.id===id))}
/* 型の詳細欄は、型によって意味が変わる1つの欄にした。列を2つに増やすと、300本並ぶ
   一覧で横に伸びすぎる。小数なら桁数、日付・日時なら書式、それ以外では使えない。 */
function layFmtCell(c){
 let t=c.type||'text';
 if(t==='real')return `<input class="lay-fmt" type="number" min="0" max="${layoutMeta.max_scale}" step="1" value="${Number(c.scale||0)}" title="小数の桁数。小数点が書かれていない値に、右から何桁ぶんの小数を入れるか（0012345 で 2 なら 123.45）。">`;
 if(t==='date'||t==='datetime')
  return `<input class="lay-fmt" list="lay-fmt-list" value="${E(c.format||layTypeDefaultFormat(t))}" placeholder="${E(layTypeDefaultFormat(t))}" title="読み方の並び。YYYY・YY・MM・DD・HH・MI・SS を並べます。区切り文字は何でも読み飛ばします。">`;
 return `<input class="lay-fmt" value="" disabled tabindex="-1" title="この型には設定するものがありません">`;
}
/* 列の欄。読み方で違うのは「どこを取るか」の欄だけ（固定長は開始・長さ・終了、区切りは項目と見本の値）。 */
const LAY_COLS={
 fixed:{head:['列名',['開始','1文字目を1として数えます'],'長さ','終了'],
  cells:c=>`<input class="lay-start" type="number" min="1" step="1" value="${Number(c.start||1)}"><input class="lay-len" type="number" min="1" step="1" value="${Number(c.length||0)}"><input class="lay-end" value="${Number(c.start||1)+Number(c.length||0)-1}" readonly tabindex="-1">`},
 delimited:{head:['列名',['項目','区切りで分けた何番目か（1から）'],'見本の値（1件目）'],
  cells:(c,i)=>`<input class="lay-field" type="number" min="1" step="1" value="${Number(c.field||i+1)}" title="区切りで分けた何番目の項目か（1から）"><span class="lay-smp" title="${E(laySampleOf(c,i))}">${E(laySampleOf(c,i))}</span>`},
};
let laySample=null;   // 見本の1件目（区切りのとき、列の横に値を出すため）。{fields:[...]}
function laySampleOf(c,i){let f=laySample?.fields||[];let k=Number(c.field||i+1)-1;return k>=0&&k<f.length?f[k]:''}
function layRenderCols(){
 let box=$('#lay-cols');if(!box)return;
 let mode=layIsDelim(layEditing)?'delimited':'fixed',spec=LAY_COLS[mode];
 let opts=(layoutMeta.types.length?layoutMeta.types:[{value:'text',label:'文字'}]);
 $('#lay-edit').dataset.mode=mode;
 $('#lay-cols-head').innerHTML=spec.head.concat([['型','型を決めた列は、SQLite3・EXCEL・ACCESS では数値・日付として出ます（CSV・TXT は値の形だけそろいます）'],'書式・小数桁','メモ','']).map(h=>[].concat(h)).map(([h,t])=>`<span${t?` title="${E(t)}"`:''}>${E(h)}</span>`).join('');
 box.innerHTML=(layEditing.columns||[]).map((c,i)=>`<div class="lay-col${(c.type&&c.type!=='text')?' is-typed':''}" data-i="${i}">`
  +`<input class="lay-name" value="${E(c.name||'')}" placeholder="列名">`
  +spec.cells(c,i)
  +`<select class="lay-type" title="${E(layTypeNote(c.type||'text'))}">`
   +opts.map(o=>`<option value="${E(o.value)}" ${((c.type||'text')===o.value)?'selected':''}>${E(o.label)}</option>`).join('')
  +`</select>`
  +layFmtCell(c)
  +`<input class="lay-memo" value="${E(c.note||'')}" placeholder="メモ">`
  +`<button type="button" class="lay-del" title="この列を消す">×</button></div>`).join('');
 $$('#lay-cols .lay-col').forEach(row=>{
  let i=Number(row.dataset.i);
  let read=()=>{
   let c=layEditing.columns[i];
   c.name=row.querySelector('.lay-name').value;
   if(mode==='delimited'){
    c.field=Math.max(1,Number(row.querySelector('.lay-field').value)||1);
    let v=laySampleOf(c,i),s=row.querySelector('.lay-smp');s.textContent=v;s.title=v;
   }else{
    c.start=Math.max(1,Number(row.querySelector('.lay-start').value)||1);
    c.length=Math.max(0,Number(row.querySelector('.lay-len').value)||0);
    row.querySelector('.lay-end').value=c.start+c.length-1;
   }
   layChanged();
  };
  row.querySelectorAll('.lay-name,.lay-start,.lay-len,.lay-field').forEach(x=>x.oninput=read);
  row.querySelector('.lay-memo').oninput=()=>{layEditing.columns[i].note=row.querySelector('.lay-memo').value;layChanged(false)};
  row.querySelector('.lay-type').onchange=e=>{
   let c=layEditing.columns[i];c.type=e.target.value;
   // 型を変えたら、その型の既定の詳細に入れ替える（前の型の桁数や書式を持ち越さない）。
   c.scale=c.type==='real'?(Number(c.scale)||0):0;
   c.format=layTypeDefaultFormat(c.type);
   row.classList.toggle('is-typed',c.type!=='text');
   row.querySelector('.lay-fmt').outerHTML=layFmtCell(c);
   layBindFmt(row,i);layChanged();
  };
  layBindFmt(row,i);
  row.querySelector('.lay-del').onclick=()=>layBulk(`「${layEditing.columns[i].name||'名前なし'}」の削除`,()=>layEditing.columns.splice(i,1));
 });
 layRenderWidth();
}
function layBindFmt(row,i){
 let f=row.querySelector('.lay-fmt');if(!f||f.disabled)return;
 f.oninput=()=>{
  let c=layEditing.columns[i];
  if(c.type==='real')c.scale=Math.max(0,Math.min(layoutMeta.max_scale,Number(f.value)||0));
  else c.format=f.value;
  layChanged();
 };
}
function layRenderWidth(){
 let cols=layEditing?.columns||[],delim=layIsDelim(layEditing);
 let at=c=>delim?[Number(c.field||1),Number(c.field||1)]:[Number(c.start||1),Number(c.start||1)+Number(c.length||0)-1];
 let width=cols.reduce((m,c)=>Math.max(m,at(c)[1]),0);
 let typed=cols.filter(c=>(c.type||'text')!=='text').length;
 let w=$('#lay-width');
 if(w)w.textContent=(delim?`${cols.length}列 / 項目${width}個目まで使用`:`1行あたり ${width}${$('#lay-unit')?.value==='byte'?'バイト':'文字'} / ${cols.length}列`)+(typed?` / 型あり ${typed}列`:'');
 // 重なりと隙間は、間違いとは限らない（日付の全体と年だけ、など）。知らせるだけにする。
 let sorted=cols.slice().sort((a,b)=>at(a)[0]-at(b)[0]);let over=[],gap=[],pos=1;
 sorted.forEach(c=>{let [s,e]=at(c);
  if(s<pos)over.push(c.name);else if(s>pos)gap.push(s-1>pos?`${pos}〜${s-1}`:`${pos}`);pos=Math.max(pos,e+1)});
 let note=$('#lay-cols-note');
 if(note)note.textContent=[over.length?(delim?`同じ項目を取る列: `:`重なり: `)+over.slice(0,3).join('・'):'',
   gap.length?(delim?`取っていない項目: `:`どの列にも入らない範囲: `)+gap.slice(0,3).join('・'):''].filter(Boolean).join(' / ')
;
}
/* 読み方は、決まっていれば1行の文にたたむ（列とできあがりに場所を使う）。変えるときだけ欄を出す。 */
let layFold=false;
function layRenderRead(){
 let label=id=>$(id).selectedOptions[0]?.textContent||'',path=$('#lay-sample').value.trim(),n=id=>Number($(id).value)||0;
 $('#lay-read').classList.toggle('is-fold',layFold);
 $('#lay-edit').classList.toggle('no-sample',!path);
 $('#lay-fold').textContent=layFold?'読み方を変える':'たたむ';$('#lay-fold').setAttribute('aria-expanded',String(!layFold));
 $('#lay-says').innerHTML=[label('#lay-enc'),layIsDelim(layEditing)?layDelimLabel()+'区切り':label('#lay-unit'),label('#lay-trim'),
   $('#lay-header-row').checked?'1行目は見出し':'見出しなし',n('#lay-skip-head')?`先頭 ${n('#lay-skip-head')}行を飛ばす`:'',n('#lay-skip-tail')?`末尾 ${n('#lay-skip-tail')}行を飛ばす`:'']
  .filter(Boolean).map(t=>`<b>${E(t)}</b>`).join('')+`<b title="${E(path)}"><small>見本</small>${E(path?jnBase(path):'なし')}</b>`;
}
/* 列をまとめて変える・消す操作。保存は自動なので、次に何かを変えるまでは1回で戻せるようにする。 */
let layUndo=null;
function layRenderUndo(){let b=$('#lay-undo');b.hidden=!layUndo;b.textContent=layUndo?`元に戻す（${layUndo.label}）`:''}
function layBulk(label,run){
 let before=structuredClone(layEditing.columns||[]);
 run();layRenderCols();layChanged();
 layUndo={label,before};layRenderUndo();
}
/* いま直している列を、できあがりの表でも示す（列が多いときは、そこまで横に送る）。 */
let layAt=-1;
function layMarkCol(){
 let sc=$('#lay-preview-result .lay-scroll');if(!sc)return;
 sc.querySelectorAll('tr').forEach(r=>[...r.cells].forEach((c,n)=>c.classList.toggle('is-at',layAt>=0&&n===layAt+1)));
 let c=sc.querySelector('th.is-at');
 if(c&&(c.offsetLeft<sc.scrollLeft||c.offsetLeft+c.offsetWidth>sc.scrollLeft+sc.clientWidth))sc.scrollLeft=c.offsetLeft-sc.clientWidth/3;
}
/* 読み方の切り替え。列の取り決めは消さずに持ち替える（固定長の開始・長さも、区切りの項目番号も残る）。
   区切りへ初めて切り替えたときは、並び順を項目番号にする（1列目は1番目）。 */
function laySetMode(mode){
 layEditing.mode=mode==='delimited'?'delimited':'fixed';
 if(layEditing.mode==='delimited')(layEditing.columns||[]).forEach((c,i)=>{if(!Number(c.field))c.field=i+1});
 layRenderMode();layRenderCols();layChanged();
}
function layRenderMode(){
 let delim=layIsDelim(layEditing);
 $$('#lay-mode button').forEach(b=>{let on=b.dataset.mode===layEditing.mode;b.classList.toggle('on',on);b.setAttribute('aria-selected',String(on))});
 $('#lay-delim-row').hidden=!delim;
 $$('#lay-edit [data-for]').forEach(x=>x.hidden=(x.dataset.for!==layEditing.mode));
 $$('#lay-delims button').forEach(b=>{let on=b.dataset.v===layEditing.delimiter;b.classList.toggle('on',on);b.setAttribute('aria-checked',String(on))});
 let t=$('#lay-delim-text'),k=layEditing.delimiter;
 t.hidden=!(delim&&(k==='custom'||k==='regex'));
 t.placeholder=k==='regex'?'例 \\s*[;/]\\s*（決まりに当たったところで分けます）':'例 ::（この文字で分けます）';
 if(document.activeElement!==t)t.value=layEditing.delimiter_text||'';
 if(!delim)$('#lay-found').hidden=true;
}
/* 保存は自動（2.8.0）。アプリの他の設定と同じく、変えたら少し待って保存し、見出しの右に状態だけを出す
   （押す保存を置くと、下の帯の「変更はすべて自動で保存されます」と食い違い、押す要るのかを迷わせる）。
   保存できない形（名前が無い・列名が重なる など）は保存せず、その理由を同じ場所に出す。 */
let laySaved='',layPreviewTimer=0,layAutoTimer=0,laySaving=null;
function layWhen(iso){
 let d=new Date(iso||'');if(isNaN(d))return '';
 let now=new Date(),hm=d.toTimeString().slice(0,5);
 return d.toDateString()===now.toDateString()?hm:`${d.getMonth()+1}/${d.getDate()} ${hm}`;
}
function layAutoState(kind,text,when=''){
 let el=$('#lay-autosave');if(!el)return;
 el.className='lay-autosave'+(kind?' is-'+kind:'');
 el.innerHTML=E(text)+(when?` <small>${E(when)}</small>`:'');
}
function layScheduleSave(){
 if(!layEditing)return;
 clearTimeout(layAutoTimer);
 if(JSON.stringify(layCollect())===laySaved){layAutoTimer=0;return}
 layAutoState('wait','変更を保存します…');
 layAutoTimer=setTimeout(layAutoSave,700);
}
async function layAutoSave(){
 layAutoTimer=0;
 if(laySaving){await laySaving;return layScheduleSave()}
 let body=layCollect(),snap=JSON.stringify(body);
 if(snap===laySaved)return;
 if(!body.name)return layAutoState('wait','マスタ名を入れると保存します');
 layAutoState('busy','保存しています…');
 laySaving=fetch('/api/text-layouts',{method:'POST',headers:{'Content-Type':'application/json'},
   body:snap}).then(r=>r.json()).catch(()=>null);
 let d=await laySaving;laySaving=null;
 if(!d||!d.ok)return layAutoState('ng','保存できません: '+(d?.error||'通信に失敗しました'));
 // 開き直さずに続ける（打っている途中の欄を描き直さない）。新規なら id を受け取り、一覧に足す。
 let first=!layEditing.id;
 layEditing.id=d.layout.id;
 laySaved=JSON.stringify({...body,id:d.layout.id});
 let i=layoutCache.findIndex(x=>x.id===d.layout.id),keep=i>=0?{used_by:layoutCache[i].used_by}:{used_by:[]};
 if(i>=0)layoutCache[i]={...d.layout,...keep};else layoutCache.push({...d.layout,...keep});
 $('#lay-delete').hidden=false;
 layRenderList();
 layEditing.updated_at=d.layout.updated_at;
 layAutoState('ok',first?'作成して保存しました':'自動で保存しました',layWhen(d.layout.updated_at));
 if(JSON.stringify(layCollect())!==laySaved)layScheduleSave();
}
/* 別のマスタへ移る前に、待っている保存を済ませる。保存できない変更が残っているなら、捨ててよいかを聞く。 */
async function layLeave(){
 if(!layEditing)return true;
 if(layAutoTimer){clearTimeout(layAutoTimer);await layAutoSave()}
 if(laySaving)await laySaving;
 if(JSON.stringify(layCollect())!==laySaved&&!confirm('保存できない変更があります（'+($('#lay-autosave')?.textContent||'')+'）。捨てて移りますか？'))return false;
 return true;
}
function layChanged(refresh=true){
 layUndo=null;layRenderUndo();
 layRenderWidth();layRenderRead();layScheduleSave();
 // 見本があれば、直すたびに「できあがり」を取り直す（下読みを押しに行かなくても結果が見える）。
 if(refresh&&$('#lay-sample').value.trim()){clearTimeout(layPreviewTimer);layPreviewTimer=setTimeout(()=>layPreview(true),500)}
}
function layOpen(l){
 if(!l?.id||l.id!==layEditing?.id)layFold=!!l?.id;      // 同じマスタの開き直しでは、たたみ方を変えない
 layEditing=structuredClone(l||layBlank());
 clearTimeout(layPreviewTimer);layUndo=null;layAt=-1;
 if(!layEditing.mode)layEditing.mode='fixed';
 laySample=null;
 $('#lay-empty').hidden=true;$('#lay-edit').hidden=false;
 $('#lay-name').value=layEditing.name||'';$('#lay-desc').value=layEditing.description||'';
 layFillSelect($('#lay-enc'),layoutMeta.encodings,layEditing.encoding);
 layFillSelect($('#lay-unit'),layoutMeta.units,layEditing.unit);
 layFillSelect($('#lay-trim'),layoutMeta.trims,layEditing.trim);
 layFillSelect($('#lay-quote'),layoutMeta.quotes,layEditing.quote||'double');
 layFillSelect($('#lay-type-pick'),layoutMeta.types,'integer');
 $('#lay-delims').innerHTML=(layoutMeta.delimiters||[]).map(d=>`<button type="button" role="radio" data-v="${E(d.value)}">${E(d.value==='regex'?'正規表現':d.label)}</button>`).join('');
 $$('#lay-delims button').forEach(b=>b.onclick=()=>{layEditing.delimiter=b.dataset.v;layRenderMode();layChanged();
  if(b.dataset.v==='custom'||b.dataset.v==='regex')$('#lay-delim-text').focus()});
 let fl=$('#lay-fmt-list');
 if(fl)fl.innerHTML=(layoutMeta.stamp_formats||[]).map(x=>`<option value="${E(x)}">`).join('');
 $('#lay-skip-head').value=layEditing.skip_head||0;$('#lay-skip-tail').value=layEditing.skip_tail||0;
 $('#lay-skip-blank').checked=layEditing.skip_blank!==false;$('#lay-header-row').checked=!!layEditing.header_row;
 $('#lay-collapse').checked=!!layEditing.collapse;
 $('#lay-sample').value=layEditing.sample_path||'';
 $('#lay-preview-result').innerHTML=`<p class="hint">${layEditing.sample_path?'見本を読んでいます…':'見本のファイルを入れると、切った結果がここに出ます。'}</p>`;
 $('#lay-found').hidden=true;$('#lay-found').dataset.sniffed='';
 $('#lay-delete').hidden=!layEditing.id;
 $('#lay-state').textContent=(l&&l.used_by&&l.used_by.length)?`${l.used_by.length}件の対象が使用中`:'';
 $('#lay-state').title=(l&&l.used_by||[]).join('\n');
 layRenderMode();layRenderCols();layRenderList();layRenderRead();layRenderUndo();
 laySaved=JSON.stringify(layCollect());clearTimeout(layAutoTimer);layAutoTimer=0;
 // いつ保存したかを出す（決まりの説明ではなく状態を。下の帯が決まりを言っている）。
 if(layEditing.id)layAutoState('ok','自動で保存しました',layWhen(layEditing.updated_at));else layAutoState('wait','マスタ名を入れると保存します');
 if(layEditing.sample_path)layPreview(true);
}
function layCollect(){
 return {...layEditing,name:$('#lay-name').value.trim(),description:$('#lay-desc').value.trim(),
  encoding:$('#lay-enc').value,unit:$('#lay-unit').value,trim:$('#lay-trim').value,quote:$('#lay-quote').value,
  delimiter_text:$('#lay-delim-text').value,collapse:$('#lay-collapse').checked,
  skip_head:Number($('#lay-skip-head').value)||0,skip_tail:Number($('#lay-skip-tail').value)||0,
  skip_blank:$('#lay-skip-blank').checked,header_row:$('#lay-header-row').checked,
  sample_path:$('#lay-sample').value.trim()};
}
async function layDelete(){
 if(!layEditing?.id)return;
 if(!confirm(`読取マスタ「${layEditing.name}」を削除しますか？`))return;
 let d=await fetch('/api/text-layouts/'+encodeURIComponent(layEditing.id),{method:'DELETE'}).then(r=>r.json()).catch(()=>null);
 if(!d||!d.ok)return toast(d?.error||'削除できませんでした');
 toast('削除しました');layEditing=null;
 await loadLayouts(true);layRenderList();
 $('#lay-edit').hidden=true;$('#lay-empty').hidden=false;
}
/* 見本から列を作る（区切り）。区切りの記号と、1行目が見出しなら列名まで見つけて入れる。
   すでに列があるときは、置き換えてよいかを先に聞く（型やメモを丁寧に入れた列が一度で消えるため）。 */
async function laySniff(){
 let path=$('#lay-sample').value.trim(),ed=layEditing;
 if(!path)return toast('見本のファイルを入れてください');
 let d=await fetch('/api/text-sniff',{method:'POST',headers:{'Content-Type':'application/json'},
   body:JSON.stringify({path,layout:layCollect()})}).then(r=>r.json()).catch(()=>null);
 if(layEditing!==ed)return;      // 返事を待つ間に、別のマスタを開いた
 if(!d||!d.ok)return toast(d?.error||'見本を読めませんでした');
 let had=(layEditing.columns||[]).filter(c=>String(c.name||'').trim()).length;
 let keepCols=had>1&&!confirm(`見本から ${d.columns.length}列を見つけました（${d.label}区切り）。いまの ${had}列を置き換えますか？\n「キャンセル」なら、区切りだけを入れ替えて列はそのままにします。`);
 Object.assign(layEditing,{delimiter:d.delimiter,delimiter_text:d.delimiter_text||'',collapse:d.collapse,quote:d.quote});
 $('#lay-collapse').checked=!!d.collapse;$('#lay-quote').value=d.quote;$('#lay-delim-text').value=d.delimiter_text||'';
 laySample={fields:d.columns.map(c=>c.sample)};
 let f=$('#lay-found');f.hidden=false;
 f.dataset.sniffed='1';
 f.innerHTML=`<span class="ok">見本から見つけました</span>${E(d.label)}区切り · ${d.columns.length}列${$('#lay-header-row').checked?' · 1行目の見出しを列名にしました':''}${keepCols?' · 列はそのまま':''}`;
 layRenderMode();
 if(keepCols){layRenderCols();return layChanged()}
 layBulk('見本からの作り直し',()=>{layEditing.columns=d.columns.map(c=>({name:c.name,field:c.field,start:1,length:0,type:'text',scale:0,format:'',note:''}))});
 if(!had){layUndo=null;layRenderUndo()}
}
const LAY_SAMPLE_KINDS=[['テキスト','*.txt;*.csv;*.tsv;*.dat'],['すべて','*.*']];
/* 見本を選ぶ。区切りで列がまだ無いなら、そのまま列まで作る。 */
async function layPickSample(){
 let p=await browse('file',$('#lay-sample').value,LAY_SAMPLE_KINDS,'見本のファイル');if(!p)return;
 $('#lay-sample').value=p;layChanged();
 if(layIsDelim(layEditing)&&!(layEditing.columns||[]).some(c=>String(c.name||'').trim()))await laySniff();
}
async function layFromSample(){
 if(!(await layLeave()))return;
 let p=await browse('file','',LAY_SAMPLE_KINDS,'見本のファイル');if(!p)return;
 layOpen({...layBlank(),mode:'delimited',columns:[],sample_path:p,encoding:await layGuessEncoding(p)});
 let ed=layEditing;
 await laySniff();
 if(layEditing===ed&&layLooksLikeHead(laySample?.fields)){ed.columns=[];$('#lay-header-row').checked=true;await laySniff()}
 $('#lay-name').focus();
}
/* 見本の文字コードの見当。UTF-8 として読んで壊れる字が無ければ UTF-8（Shift-JIS の日本語は、まず UTF-8 として読めない）。
   日本語が無くて決められないときと読めないときは、既定のまま。 */
async function layGuessEncoding(path){
 let base=layBlank(),d=await fetch('/api/text-preview',{method:'POST',headers:{'Content-Type':'application/json'},
   body:JSON.stringify({path,lines:30,layout:{...base,mode:'delimited',encoding:'utf-8-sig'}})}).then(r=>r.json()).catch(()=>null);
 let t=(d&&d.ok&&d.raw||[]).join('\n');
 return /[^\x00-\x7f]/.test(t)&&!t.includes('\ufffd')?'utf-8-sig':base.encoding;
}
/* 1行目が見出しらしいか: 空も重なりも数字も無い。迷うときは見出しにしない（1件目のデータを捨てるほうが困るため）。 */
function layLooksLikeHead(f){return !!f&&f.length>1&&new Set(f).size===f.length&&f.every(v=>String(v).trim()&&!/[0-9０-９]/.test(v))}
let layPreviewSeq=0;
async function layPreview(quiet){
 let path=$('#lay-sample').value.trim(),seq=++layPreviewSeq,ed=layEditing;
 if(!path){if(!quiet)toast('見本のファイルを入れてください');return}
 let box=$('#lay-preview-result');
 let d=await fetch('/api/text-preview',{method:'POST',headers:{'Content-Type':'application/json'},
   body:JSON.stringify({path,layout:layCollect(),lines:5})}).then(r=>r.json()).catch(()=>null);
 // 返事が来るまでに、設定を変えた・別のマスタを開いたなら、この結果は古い。捨てる
 // （2.239.0 まで、遅れて届いた前のマスタの結果が、いま開いているマスタの所に出ることがあった）
 if(seq!==layPreviewSeq||layEditing!==ed)return;
 if(!d)return box.innerHTML='<p class="lay-note is-ng">下読みできませんでした（通信に失敗しました）</p>';
 if(!d.ok)return box.innerHTML=`<p class="lay-note is-ng">${E(d.error||'読み取れませんでした')}</p>`;
 // 見本の値（区切りの列の横に出す）は、項目番号で引けるよう、取った列ではなく1件目の項目そのものを持つ。
 if(layIsDelim(layEditing)&&d.fields){
  laySample={fields:d.fields};
  // 見本から何が決まったかを、開いたときも出す（見本から列を作ったときは、その結果の言葉のまま残す）。
  let f=$('#lay-found');
  if(f.hidden||!f.dataset.sniffed){f.hidden=false;f.dataset.sniffed='';
   f.innerHTML=`<span class="ok">見本を読みました</span>${E(layDelimLabel())}区切り · 1件目は ${d.fields.length}項目${$('#lay-header-row').checked?' · 1行目は見出し':''}`}
 }
 $$('#lay-cols .lay-col').forEach(row=>{let i=Number(row.dataset.i),s=row.querySelector('.lay-smp');
  if(s){let v=laySampleOf(layEditing.columns[i],i);s.textContent=v;s.title=v}});
 let head='<tr><th>#</th>'+d.headers.map((h,i)=>{let t=(d.types||[])[i]||'text';
   return `<th>${E(h)}${t!=='text'?`<small class="lay-th-type">${E(layTypeLabel(t))}</small>`:''}</th>`}).join('')+'</tr>';
 let rows=d.rows.map((r,i)=>`<tr><td>${i+1}</td>`+r.map(v=>`<td>${E(v)}</td>`).join('')+'</tr>').join('');
 let unit=d.stat.mode==='delimited'?'項目':d.stat.unit==='byte'?'バイト':'文字';
 box.innerHTML=`<div class="lay-scroll"><table>${head}${rows}</table></div>`
  +`<p class="hint">${d.stat.rows}行を切り出しました（読んだ行 ${d.stat.lines} / 1行あたり ${d.stat.width}${unit}必要）</p>`
  +(d.notes||[]).map(n=>`<p class="lay-note">${E(n)}</p>`).join('')
  +(d.raw&&d.raw.length?`<p class="lay-raw hint">元の1行目: <code>${E(d.raw[0])}</code></p>`:'');
 layMarkCol();
}
async function openLayouts(){
 if(layEditing&&(layAutoTimer||laySaving)){clearTimeout(layAutoTimer);await layAutoSave()}
 await loadLayouts(true);layRenderList();
 if(layEditing){let cur=layoutCache.find(x=>x.id===layEditing.id);if(cur)layOpen(cur)}
}
if($('#lay-add'))$('#lay-add').onclick=async()=>{if(await layLeave())layOpen(null)};
if($('#lay-delete'))$('#lay-delete').onclick=layDelete;
if($('#lay-preview'))$('#lay-preview').onclick=()=>layPreview(false);
if($('#lay-sniff'))$('#lay-sniff').onclick=laySniff;
if($('#lay-sample-pick'))$('#lay-sample-pick').onclick=layPickSample;
if($('#lay-ask-sample'))$('#lay-ask-sample').onclick=layPickSample;
if($('#lay-fold'))$('#lay-fold').onclick=()=>{layFold=!layFold;layRenderRead()};
if($('#lay-undo'))$('#lay-undo').onclick=()=>{let u=layUndo;if(!u)return;layEditing.columns=u.before;layRenderCols();layChanged()};
if($('#lay-cols'))$('#lay-cols').addEventListener('focusin',e=>{let r=e.target.closest('.lay-col');if(r){layAt=Number(r.dataset.i);layMarkCol()}});
$$('#lay-mode button').forEach(b=>b.onclick=()=>laySetMode(b.dataset.mode));
if($('#lay-search'))$('#lay-search').oninput=e=>{laySearch=e.target.value;layRenderList()};
// 列以外の欄（名前・文字コード・読み飛ばし・見出し・区切りの文字 など）を直したときも、未保存の印と「できあがり」を取り直す。
['#lay-name','#lay-desc','#lay-delim-text','#lay-skip-head','#lay-skip-tail','#lay-sample'].forEach(s=>{if($(s))$(s).addEventListener('input',()=>layChanged(s!=='#lay-name'&&s!=='#lay-desc'))});
['#lay-enc','#lay-unit','#lay-trim','#lay-quote','#lay-skip-blank','#lay-header-row','#lay-collapse'].forEach(s=>{if($(s))$(s).addEventListener('change',()=>layChanged())});
if($('#lay-col-add'))$('#lay-col-add').onclick=()=>{
 let cols=layEditing.columns||[];
 let next=cols.reduce((m,c)=>Math.max(m,Number(c.start||1)+Number(c.length||0)),1);
 let field=cols.reduce((m,c)=>Math.max(m,Number(c.field||0)),0)+1;
 cols.push({name:'列'+(cols.length+1),start:next,length:10,field,type:'text',scale:0,format:'',note:''});
 layEditing.columns=cols;layRenderCols();layChanged();
};
/* 型をまとめて設定する。1本ずつ選ぶのは300列では現実的でない。
   すでに型を決めてある列は残す（上書きすると、丁寧に入れた設定が一度で消える）。
   全部を戻したいときは「文字」を選ぶ ―― そのときだけは上書きする。 */
if($('#lay-type-all'))$('#lay-type-all').onclick=()=>{
 let cols=(layEditing&&layEditing.columns)||[];
 if(!cols.length)return toast('列がありません');
 let t=$('#lay-type-pick').value||'text';
 let target=t==='text'?cols.filter(c=>(c.type||'text')!=='text'):cols.filter(c=>(c.type||'text')==='text');
 if(!target.length)return toast(t==='text'?'型を決めている列がありません':`型を決めていない列がありません（すでに全${cols.length}列に型があります）`);
 layBulk('型の変更',()=>target.forEach(c=>{c.type=t;c.scale=t==='real'?(Number(c.scale)||0):0;c.format=layTypeDefaultFormat(t)}));
 let kept=cols.length-target.length;
 toast(`${target.length}列を「${layTypeLabel(t)}」にしました`
  +(kept?(t==='text'?`（もともと文字の${kept}列はそのまま）`:`（すでに型を決めていた${kept}列はそのまま）`):''));
};
/* 列名とメモの入れ替え。固定長のレイアウト表は「定義名（ADDYMD）」と
   「日本語項目名（登録年月日）」の2つの呼び名を持っていることが多く、出力の列名を
   どちらにするかは後から変えたくなる。1本ずつ打ち直すのは200列では現実的でない。
   メモが空の列は触らない（入れ替えると名前が消えてしまうため）。もう一度押せば戻る。 */
if($('#lay-swap'))$('#lay-swap').onclick=()=>{
 let cols=(layEditing&&layEditing.columns)||[];
 if(!cols.length)return toast('列がありません');
 let target=cols.filter(c=>String(c.note||'').trim());
 if(!target.length)return toast('メモが入っている列がありません。入れ替えるものがありません');
 layBulk('列名とメモの入れ替え',()=>target.forEach(c=>{let n=String(c.name||'');c.name=String(c.note).trim();c.note=n}));
 let names=cols.map(c=>String(c.name||''));
 let dupes=[...new Set(names.filter((x,i)=>names.indexOf(x)!==i))];
 let skipped=cols.length-target.length;
 toast(`${target.length}列の名前とメモを入れ替えました`
  +(skipped?`（メモが空の${skipped}列はそのまま）`:'')
  +(dupes.length?` ／ 同じ名前になった列があります: ${dupes.slice(0,3).join('・')}${dupes.length>3?' ほか':''}。このままでは保存できません`:''));
};
/* ---- マスタの出し入れ ------------------------------------------------------
   JSONは機械には正しいが、人には読めない。読取マスタの列定義は300行を超えることが
   あり、そういうものは実際にはEXCELで作られている（仕様書がEXCELなのだから当然）。
   だからEXCELでも出し入れできるようにし、そのうえで、落とすだけでも取り込めるようにする。

   取り込む側では形式を選ばせない ―― 落としたものが何なのかは中身を見れば分かる。
   選ぶ必要があるのは書き出すときだけ。 */
async function importMaster(kind,file){
 let url=kind==='layout'?'/api/text-layouts/import':'/api/join-recipes/import';
 let body=await file.arrayBuffer();
 let d=await fetch(url,{method:'POST',headers:{'Content-Type':'application/octet-stream'},body})
   .then(r=>r.json()).catch(()=>null);
 if(!d||!d.ok)return toast(d?.error||'取り込めませんでした');
 if(kind==='layout'){await loadLayouts(true);layRenderList()}
 else{await loadJoins(true);jnRenderList()}
 toast(`取り込みました: 追加${d.added.length}件 / 置き換え${d.replaced.length}件`
   +(d.skipped&&d.skipped.length?` / 読めなかったもの${d.skipped.length}件`:''));
}
function bindMasterIO(kind,ids){
 let ex=$('#'+ids.export),im=$('#'+ids.import),fi=$('#'+ids.file),fm=$('#'+ids.format);
 let base=kind==='layout'?'/api/text-layouts/export':'/api/join-recipes/export';
 if(ex)ex.onclick=()=>{location.href=base+'?format='+(fm?.value||'xlsx')};
 if(im)im.onclick=()=>fi?.click();
 if(fi)fi.onchange=async e=>{
  let f=e.target.files&&e.target.files[0];e.target.value='';
  if(f)await importMaster(kind,f);
 };
}
bindMasterIO('layout',{export:'lay-export',import:'lay-import',file:'lay-file',format:'lay-format'});

/* ---- 登録内容の持ち出し・持ち込み（一式／部分） -----------------------------
   別のPCへ移すとき、新しく組むとき、控えを取っておくとき。画面を見ながら打ち直すのは
   時間がかかるうえに必ず取りこぼす。どれを入れるかは選べる ―― 1つだけ選べば、それが
   個別の書き出しになる。取り込む側では形式を選ばせない（中身を見れば分かる）。 */
const BUNDLE_PARTS=['jobs','schedules','layouts','recipes','queries'];
const BUNDLE_LABEL={jobs:'対象の登録',schedules:'自動実行の予定',layouts:'読取マスタ',recipes:'結合マスタ',queries:'クエリ'};
let bundleInfo=null;
async function loadBundleInfo(){
 try{bundleInfo=await fetch('/api/bundle/info',{cache:'no-store'}).then(r=>r.json())}catch{bundleInfo=null}
 renderBundle();
}
function bundleChosen(){
 return BUNDLE_PARTS.filter(p=>$('#bundle-part-'+p)?.checked);
}
function renderBundle(){
 let box=$('#bundle-parts');if(!box)return;
 let parts=bundleInfo?.parts||[];
 if(!parts.length){box.innerHTML='<p class="hint">持ち出せるものを読み込めませんでした</p>';return}
 /* 既に選ばれているものは覚えておく。描き直しで選択が飛ぶと、選び直しになる。 */
 let had=new Set(bundleChosen());
 let first=!box.dataset.ready;
 box.innerHTML=parts.map(p=>`<label class="bundle-part${p.count?'':' is-empty'}">`
  +`<input type="checkbox" id="bundle-part-${p.part}" data-part="${p.part}"`
  +`${(first?p.count>0:had.has(p.part))?' checked':''}${p.count?'':' disabled'}>`
  +`<span><b>${E(p.label)}</b><small>${p.count}件 / ${E(p.file)}</small></span></label>`).join('');
 box.dataset.ready='1';
 box.querySelectorAll('input[type=checkbox]').forEach(x=>x.onchange=updateBundleNote);
 updateBundleNote();
}
function updateBundleNote(){
 let chosen=bundleChosen(),n=$('#bundle-export-note'),b=$('#bundle-export');
 let total=chosen.reduce((a,p)=>a+((bundleInfo?.counts||{})[p]||0),0);
 if(b)b.disabled=!chosen.length;
 if(n)n.textContent=chosen.length?`${chosen.length}種類 / 合計${total}件`:'出すものを選んでください';
 /* 右上の札は「このPCに何が登録されているか」。選んだ数ではなく、あるものの数を出す。 */
 let all=$('#bundle-total');
 if(all){
  let c=bundleInfo?.counts||{};
  all.textContent=bundleInfo?`対象${c.jobs||0} / 予定${c.schedules||0} / 読取${c.layouts||0} / 結合${c.recipes||0}`:'読み込めません';
 }
}
function bundleResult(d){
 let box=$('#bundle-result');if(!box)return;
 let rows=BUNDLE_PARTS.filter(p=>d.result&&d.result[p]).map(p=>{
  let r=d.result[p],add=(r.added||[]).length,rep=(r.replaced||[]).length,skip=(r.skipped||[]).length;
  return `<tr><th>${E(BUNDLE_LABEL[p])}</th><td>追加 ${add}</td><td>置き換え ${rep}</td>`
   +`<td class="${skip?'bundle-warn':''}">${skip?'読めなかったもの '+skip:'—'}</td></tr>`;
 }).join('');
 let notes=[...(d.notes||[]),...BUNDLE_PARTS.flatMap(p=>((d.result||{})[p]||{}).skipped||[])];
 box.innerHTML=`<p class="bundle-sum"><b>取り込みました</b>${d.exported_at?`<small>書き出し ${E(d.exported_at)}${d.app_version?' / 版 '+E(d.app_version):''}</small>`:''}</p>`
  +`<table class="bundle-table">${rows}</table>`
  +(notes.length?`<details class="bundle-notes"><summary>気をつけること ${notes.length}件</summary><ul>${notes.map(x=>`<li>${E(x)}</li>`).join('')}</ul></details>`:'');
 box.hidden=false;
}
/* 取り込む前の下見。登録の置き換え・出力先の変更・動き出す予定は、取り込んだあとでは元に戻しにくいので、
   落としただけでは書かず、何が変わるかを見せてから押してもらう。 */
const bundleSend=(body,q='')=>fetch('/api/bundle/import'+q,{method:'POST',headers:{'Content-Type':'application/octet-stream'},body}).then(r=>r.json()).catch(()=>null);
function bundlePreviewHtml(d){
 const names=(label,a)=>a.length?`<details class="bundle-notes"><summary>${label} ${a.length}件</summary><ul>${a.map(x=>`<li>${x}</li>`).join('')}</ul></details>`:'';
 let of=k=>BUNDLE_PARTS.flatMap(p=>((d.result||{})[p]?.[k]||[]).map(n=>`${E(BUNDLE_LABEL[p])}: ${E(n)}`));
 let rows=BUNDLE_PARTS.filter(p=>d.result?.[p]).map(p=>{
  let r=d.result[p],rep=r.replaced.length;
  return `<tr><th>${E(BUNDLE_LABEL[p])}</th><td>追加 ${r.added.length}</td><td class="${rep?'bundle-warn':''}">置き換え ${rep}</td></tr>`}).join('');
 let where=v=>v?`<code>${E(v)}</code>`:'共通の出力先',outs=(d.outputs||[]).map(o=>`${E(o.name)}: ${o.from==null?'':where(o.from)+' → '}${where(o.to)}`);
 return `<p class="bundle-sum"><b>まだ取り込んでいません。変わる所を確かめてください</b>${d.exported_at?`<small>書き出し ${E(d.exported_at)}${d.app_version?' / 版 '+E(d.app_version):''}</small>`:''}</p>`
  +`<table class="bundle-table">${rows}</table>`
  +(d.rules?`<p class="bundle-say">取り込むと、自動実行の予定 <b>${d.rules}件</b> が、このPCで動き出します。</p>`:'')
  +names('置き換わる登録',of('replaced'))+names('出力先が決まる・変わる対象',outs)+names('読めなかったもの',BUNDLE_PARTS.flatMap(p=>((d.result||{})[p]?.skipped||[]).map(E)))
  +'<div class="bundle-actions"><button type="button" id="bundle-go">この内容で取り込む</button><button type="button" class="secondary" id="bundle-stop">やめる</button></div>';
}
async function importBundle(file){
 if(!file)return;
 let body=await file.arrayBuffer(),box=$('#bundle-result'),see=await bundleSend(body,'?preview=1');
 if(!see||!see.ok){if(box)box.hidden=true;return toast(see?.error||'読み込めませんでした')}
 box.innerHTML=bundlePreviewHtml(see);box.classList.add('is-ask');box.hidden=false;box.scrollIntoView({block:'nearest'});
 const close=()=>{box.hidden=true;box.innerHTML='';box.classList.remove('is-ask')};
 $('#bundle-stop').onclick=()=>{close();toast('取り込みをやめました（何も変えていません）')};
 $('#bundle-go').onclick=async()=>{$('#bundle-go').disabled=true;if(await applyBundle(body))box.classList.remove('is-ask');else if($('#bundle-go'))$('#bundle-go').disabled=false};
 $('#bundle-go').focus();
}
async function applyBundle(body){
 let d=await bundleSend(body);
 if(!d||!d.ok){toast(d?.error||'取り込めませんでした');return false}
 /* 取り込んだものは、画面のどこからでもすぐ見えるようにする。 */
 layoutCache=[];joinCache=[];
 await init();await loadBundleInfo();
 bundleResult(d);
 toast('取り込みました: '+(d.summary||''));
 return true;
}
function bindBundleIO(){
 let ex=$('#bundle-export'),im=$('#bundle-import'),fi=$('#bundle-file'),drop=$('#bundle-drop');
 if(ex)ex.onclick=()=>{
  let chosen=bundleChosen();
  if(!chosen.length)return toast('出すものを選んでください');
  location.href='/api/bundle/export?parts='+encodeURIComponent(chosen.join(','));
 };
 if(im)im.onclick=()=>fi?.click();
 if(fi)fi.onchange=async e=>{let f=e.target.files&&e.target.files[0];e.target.value='';await importBundle(f)};
 if(drop){
  ['dragenter','dragover'].forEach(t=>drop.addEventListener(t,e=>{e.preventDefault();drop.classList.add('is-over')}));
  ['dragleave','drop'].forEach(t=>drop.addEventListener(t,e=>{e.preventDefault();drop.classList.remove('is-over')}));
  drop.addEventListener('drop',async e=>{await importBundle(e.dataTransfer?.files?.[0])});
 }
}
bindBundleIO();

/* 一覧の「入力」欄。RNEはRNE名、固定長テキストはファイル名と読取マスタを出す。
   ここを1つの書き方で済ませると、テキストの行にだけ空欄が並ぶ。 */
const pathLine=(p,full)=>`<div class="subtext pathtext" data-fit="${E(p||'')}" title="${E(full||p||'')}">${E(p||'')}</div>`;
function sourceCell(j){return sourceCellBase(j)+postCellLine(j)}
function sourceCellBase(j){
 if((j.source||'rne')==='mquery'){
  let q=mqCache.find(x=>x.id===j.query_id);
  return `<div class="primarytext"><i class="src-tag src-tag-pq">PQ</i>${E(q?q.name:'クエリ未選択')}</div>`
   +`<div class="subtext pathtext">${E(q?('出す: '+(j.query_out||q.output||q.main||'')):'')}</div>`;
 }
 if((j.source||'rne')==='join'){
  let r=joinCache.find(x=>x.id===j.recipe_id);
  return `<div class="primarytext"><i class="src-tag">結合</i>${E(r?r.name:'結合マスタ未選択')}</div>`
   +`<div class="subtext pathtext">${E(r?(r.sources||[]).map(s=>jnBase(s.path)).join(' → '):'')}</div>`;
 }
 if(j.source==='folder'){
  let rules=folderRules(j.folder);
  return `<div class="primarytext" title="${E([j.folder?.path,...rules.full].filter(Boolean).join('\n'))}"><i class="src-tag src-tag-dir">フォルダー</i>${E(folderName(j.folder?.path)||'（未設定）')}${rules.brief?`<small class="fd-n">${E(rules.brief)}</small>`:''}</div>`
   +pathLine(j.folder?.path);
 }
 if((j.source||'rne')!=='text')
  return `<div class="primarytext" title="${E(j.rne_path||j.rne)}">${E(j.rne)}</div>`
   +pathLine(String(j.rne_path||'').replace(/[\\/][^\\/]*$/,''),j.rne_path);      // ファイル名は上の行に出ているので、場所だけ
 let lay=layoutCache.find(x=>x.id===j.layout_id);
 let file=String(j.text_path||'').split(/[\\/]/).pop()||'（未設定）';
 return `<div class="primarytext" title="${E(j.text_path||'')}"><i class="src-tag">テキスト</i>${E(file)}</div>`
  +`<div class="subtext pathtext">${E(lay?lay.name+'（'+lay.columns.length+'列）':'読取マスタ未選択')}</div>`;
}

/* ==== ファイル結合（複数ファイルをキーでつなぐ）=============================
   つながっているものは、つながって見えるように置く。カードを左から右へ並べ、
   その「あいだ」につなぎ方そのもの（キーと結合の種類と一致の内訳）を置く。
   設定欄と線が離れていると、頭の中で結び直す作業が要る ―― それを無くす。

   いちばん効くのは「一致の内訳」。結合の失敗は静かで、キーを1つ間違えただけで
   0件になったり何倍にも膨らんだりする。しかもファイルは出来上がってしまうので、
   走らせる前に必ず数字で見せる。 */
const JN_ALIAS='ABCDEFGH';
function jnBase(p){return String(p||'').split(/[\\/]/).pop()}
async function loadJoins(force){
 if(joinCache.length&&!force&&joinMeta.types.length)return joinCache;
 try{
  let d=await fetch('/api/join-recipes',{cache:'no-store'}).then(r=>r.json());
  joinCache=d.items||[];
  joinMeta={types:d.types||[],formats:d.formats||[],layouts:d.layouts||[],max_sources:d.max_sources||8};
 }catch{joinCache=[]}
 return joinCache;
}
function jnBlank(){return {id:'',name:'',description:'',
 sources:[{alias:'A',path:'',format:'csv',table:'',sheet:'',layout_id:''},
          {alias:'B',path:'',format:'csv',table:'',sheet:'',layout_id:''}],
 joins:[{type:'inner',keys:[{left:'',right:''}]}],columns:[]}}
/* カードの印（2.10.1）。読み取りの結果・入れ方は、カードの番号ではなくこの印で覚える ――
   番号で覚えると、途中のカードを外したとき、別のカードに前の結果が付いた。 */
let jnFold=new Set();   // 名前と中身だけにたたんでいるカード（印で覚える）
function jnKey(s){if(s&&!s._k)s._k=uid();return s?s._k:''}
function jnProbeOf(i){let s=jnEditing?.sources[i];return (s&&jnProbe[jnKey(s)])||null}
function jnColsOf(i){return jnProbeOf(i)?.columns||[]}
function jnKeyCols(i){
 // その表がキーとして使われている列名。カードの列チップに印を付ける。
 let out=new Set();
 (jnEditing.joins||[]).forEach((j,n)=>{
  (j.keys||[]).forEach(k=>{if(n>=i&&k.left)out.add(k.left);if(n===i-1&&k.right)out.add(k.right)});
 });
 return out;
}
function jnRenderList(){
 renderMasterList($('#jn-list'),{items:joinCache,query:jnSearch,current:jnEditing?.id,
  text:x=>[x.name,x.description,...(x.sources||[]).map(s=>s.path)].join(' '),
  meta:x=>`${(x.sources||[]).length}ファイル`,
  title:x=>[x.name,`${(x.sources||[]).length}ファイル / つなぎ目 ${(x.joins||[]).length}`,(x.sources||[]).map(s=>jnBase(s.path)).join(' → '),
   (x.used_by||[]).length?`${x.used_by.length}件の対象が使用中`:'',x.description].filter(Boolean).join('\n'),
  empty:'まだ登録がありません。「新規作成」から作れます。',
  open:jnPick});
 renderMasterGuide($('#jn-empty'),{title:'結合マスタを開くか、作ります',items:joinCache,line:x=>(x.sources||[]).map(s=>jnBase(s.path)).join(' ＋ '),open:jnPick,
  note:'作った結合マスタは、対象ファイルの登録で「複数ファイルの結合」を選ぶと使えます。',
  ways:[{label:'2つのファイルをつなぐ',note:'つなぐ列は、中身を見て候補を出します',run:async()=>{if(await jnLeave())jnOpen(null)}},
        {label:'ファイルから取り込む',note:'書き出した EXCEL・JSON を読みます',run:()=>$('#jn-import').click()}]});
}
async function jnPick(id){if(id!==jnEditing?.id&&await jnLeave())jnOpen(joinCache.find(x=>x.id===id))}
/* ---- つなぐ相手を「選ぶ」 ----------------------------------------------------
   場所を手で打たせるのは、いちばん間違えやすく、いちばん確かめにくい。打ち間違えても
   画面は何も言わず、実行して初めて「ファイルがありません」になる。
   出力先はこちらが知っているのだから、まず候補として出す ―― 打つのは、そこに無いものを
   指したいときだけでよい。

   ただし「候補しか選べない」にはしない。共有の受領ファイルなど、このアプリが作って
   いないものもつなぐ。そこで2つの入れ方を並べず、切り替えにした。画面に出ているのは
   常に1つだけなので、見るものは増えない。 */
async function jnLoadCandidates(force){
 if(jnCandLoaded&&!force)return jnCandidates;
 try{
  let d=await fetch('/api/join-candidates',{cache:'no-store'}).then(r=>r.json());
  jnCandidates=d.items||[];jnCandLoaded=true;
 }catch{jnCandidates=[]}
 return jnCandidates;
}
function jnBytes(n){
 if(n==null)return '';
 if(n<1024)return n+'B';
 if(n<1048576)return (n/1024).toFixed(0)+'KB';
 return (n/1048576).toFixed(n<10485760?1:0)+'MB';
}
function jnWhen(t){
 if(!t)return '';
 let d=new Date(t*1000),now=new Date(),ms=now-d;
 if(ms<3600e3)return Math.max(1,Math.round(ms/60e3))+'分前';
 if(ms<86400e3)return Math.round(ms/3600e3)+'時間前';
 if(ms<7*86400e3)return Math.round(ms/86400e3)+'日前';
 return `${d.getMonth()+1}/${d.getDate()}`;
}
/* いま入っている場所が候補のどれかなら、その候補。無ければ null。
   これがあるので、直接入力で打った場所でも候補側に切り替えれば選択済みに見える。 */
function jnCandOf(path){
 let v=String(path||'').trim().toLowerCase();
 if(!v)return null;
 return jnCandidates.find(x=>String(x.path).toLowerCase()===v)||null;
}
/* そのファイルの入れ方。開いた時点で決める ―― 手で打った場所なら直接入力で開く。
   自分が打ったものが別の見た目で出てくると、入れた場所が消えたのかと思う。

   見分けるのは「このアプリが作るファイルか」。ほかの結合マスタが使っている場所も
   一覧には出すが（別のつなぎ方でも使い回せる）、それは開き方を変える理由にはしない
   ―― 1回保存しただけで、手で打った場所まで候補側で開くようになってしまう。 */
function jnModeOf(i){
 let k=jnKey(jnEditing?.sources[i]);
 if(jnMode[k])return jnMode[k];
 let p=jnEditing&&jnEditing.sources[i]&&jnEditing.sources[i].path;
 if(!p)return 'pick';
 let c=jnCandOf(p);
 return (c&&c.role!=='recipe')?'pick':'manual';
}
function jnPickList(){
 let q=jnPickQ.trim().toLowerCase();
 let items=jnCandidates.filter(x=>!q||[x.name,x.job,x.path].join(' ').toLowerCase().includes(q));
 return items.slice(0,120);
}
function jnRenderPick(){
 let box=$('#jn-pick-list');if(!box)return;
 let items=jnPickList(),cur=jnPickFor>=0?String(jnEditing.sources[jnPickFor].path||'').toLowerCase():'';
 if(!items.length){
  box.innerHTML='<p class="jn-pick-none">'+(jnPickQ?'見つかりませんでした。「直接入力する」で場所を打てます。'
   :'候補がありません。対象ファイルを1回実行すると、その出力先がここに並びます。')+'</p>';
 }else{
  let wasMissing=false;
  box.innerHTML=items.map((x,n)=>{
   let head='';
   if(!x.exists&&!wasMissing){wasMissing=true;head='<div class="jn-pick-sep">まだ作られていません（次の実行で出来ます）</div>'}
   return head+`<button type="button" class="jn-pick-item${n===jnPickIdx?' on':''}${x.exists?'':' is-missing'}${String(x.path).toLowerCase()===cur?' is-cur':''}" data-n="${n}">`
    +`<b>${E(x.name)}</b>`
    +`<span class="jn-pick-meta"><i class="jn-fmt">${E((x.format||'').toUpperCase())}</i>`
    +(x.job?`<em>${E(x.job)}</em>`:'')
    +(x.exists?`<span>${E(jnBytes(x.size))} ・ ${E(jnWhen(x.mtime))}</span>`:'<span class="is-ng">まだありません</span>')
    +`</span><small title="${E(x.path)}">${E(x.path)}</small></button>`;
  }).join('');
 }
 $$('#jn-pick-list .jn-pick-item').forEach(b=>b.onclick=()=>jnPickChoose(Number(b.dataset.n)));
 let note=$('#jn-pick-note');
 if(note)note.textContent=`${items.length}件`+(jnCandidates.length>items.length?` / 全${jnCandidates.length}件`:'');
 let on=box.querySelector('.jn-pick-item.on');if(on)on.scrollIntoView({block:'nearest'});
}
async function jnOpenPick(i,anchor){
 jnPickFor=i;jnPickQ='';jnPickIdx=0;
 let pop=$('#jn-pick');if(!pop)return;
 pop.hidden=false;
 $('#jn-pick-q').value='';
 // 押したところの真下へ出す。画面の下や右にはみ出すときだけ寄せる。
 let r=anchor.getBoundingClientRect(),w=Math.max(r.width,340);
 pop.style.width=w+'px';
 pop.style.left=Math.max(8,Math.min(r.left,window.innerWidth-w-8))+'px';
 pop.style.top=Math.min(r.bottom+6,window.innerHeight-120)+'px';
 $('#jn-pick-q').focus();
 jnRenderPick();
 await jnLoadCandidates(!jnCandidates.length);
 jnRenderPick();
}
function jnClosePick(){let p=$('#jn-pick');if(p)p.hidden=true;jnPickFor=-1}
function jnPickChoose(n){
 let x=jnPickList()[n];if(!x||jnPickFor<0)return;
 let i=jnPickFor,s=jnEditing.sources[i];
 s.path=x.path;
 if(x.format&&x.format!=='fixed')s.format=x.format;
 s.table='';s.sheet='';
 jnMode[jnKey(s)]='pick';delete jnHints[i];delete jnHints[i-1];
 jnClosePick();jnRenderFlow();jnProbeSource(i);
}
/* ---- 1枚＝1ファイル ---- */
function jnCardHtml(s,i){
 let p=jnProbeOf(i)||{};
 let keys=jnKeyCols(i);
 let extra='';
 if(s.format==='sqlite3')
  extra=`<select class="jn-table">${(p.tables||[]).map(t=>`<option${t===s.table?' selected':''}>${E(t)}</option>`).join('')||'<option value="">（テーブル）</option>'}</select>`;
 else if(s.format==='xlsx')
  extra=`<select class="jn-sheet">${(p.sheets||[]).map(t=>`<option${t===s.sheet?' selected':''}>${E(t)}</option>`).join('')||'<option value="">（シート）</option>'}</select>`;
 else if(s.format==='fixed')
  extra=`<select class="jn-layout"><option value="">読取マスタを選ぶ</option>`
   +joinMeta.layouts.map(l=>`<option value="${E(l.id)}"${l.id===s.layout_id?' selected':''}>${E(l.name)}</option>`).join('')+`</select>`;
 // 先頭だけを写して読んでいるときは、件数もその範囲の数字。そう言わずに数字だけ出すと、
 // 5万行のファイルが4千行に見える。数字は、どこまで読んだかとセットでなければ嘘になる。
 let stat=p.error?`<span class="is-ng">${E(p.error)}</span>`
  :p.columns?`<span><b>${p.rows==null?'—':Number(p.rows).toLocaleString()}</b>行${p.partial?'（読んだぶん）':''}</span><span><b>${p.columns.length}</b>列</span>`
   +(p.copy&&p.copy.ok?`<i class="jn-local${p.partial?' is-part':''}" title="${E(p.copy.note||'')}">${p.partial?'先頭だけローカル':'ローカル'}</i>`:'')
  :'<span>ファイルを選ぶと列が出ます</span>';
 let mode=jnModeOf(i),cand=jnCandOf(s.path);
 // 入れ方は2つあるが、画面に出るのは常に片方だけ。並べて置くと、どちらが効いているのかを
 // 毎回読み解くことになる ―― それが認知の負荷そのものなので、切り替えにしている。
 let picker=mode==='pick'
  ? `<button type="button" class="jn-pick-btn${s.path?'':' is-empty'}">`
    +(s.path?`<b>${E(jnBase(s.path))}</b>`+(cand&&cand.job?`<span>${E(cand.job)}</span>`:'<span>一覧に無い場所</span>')
            :'<b>ファイルを選ぶ</b><span>作ったファイルから選べます</span>')
    +`<i>▾</i></button>`
  : `<input class="jn-path" value="${E(s.path)}" placeholder="例: .\\output\\juchu.csv">`;
 // 保存してあるファイルは名前と中身だけにたたむ。選び直すときと、読めないときは欄を出す
 let fold=s.path&&!p.error&&jnFold.has(jnKey(s)),kind=joinMeta.formats.find(f=>f.value===s.format)?.label||s.format;
 let part=s.format==='sqlite3'?s.table:s.format==='xlsx'?s.sheet:s.format==='fixed'?joinMeta.layouts.find(l=>l.id===s.layout_id)?.name:'';
 let cols=`<div class="jn-cols">${(p.columns||[]).map(c=>`<span class="${keys.has(c)?'is-key':''}">${E(c)}</span>`).join('')}</div>`;
 let edit=s.path&&!p.error?`<button type="button" class="secondary mbtn jn-card-edit">${fold?'ファイルを変える':'たたむ'}</button>`:'';
 return `<div class="jn-card" data-i="${i}">`
  +`<div class="jn-card-head"><i class="jn-alias">${E(s.alias)}</i><b title="${E(s.path)}">${E(jnBase(s.path)||'ファイル'+(i+1))}</b>${edit}`
  +(jnEditing.sources.length>2?'<button type="button" class="jn-card-del" title="このファイルを外す">×</button>':'')+`</div>`
  +(fold?`<div class="jn-card-stat"><span>${E([kind,part].filter(Boolean).join(' · '))}</span>${stat}</div>${cols}</div>`
  :`<div class="mseg jn-how"><button type="button" class="${mode==='pick'?'on':''}" data-how="pick">候補から選ぶ</button>`
  +`<button type="button" class="${mode==='manual'?'on':''}" data-how="manual">直接入力</button></div>`
  +picker
  +`<div class="jn-card-extra"><select class="jn-format">`
  +joinMeta.formats.map(f=>`<option value="${E(f.value)}"${f.value===s.format?' selected':''}>${E(f.label)}</option>`).join('')
  +`</select>${extra}</div>`
  +`<div class="jn-card-stat${p.error?' is-ng':''}">${stat}</div>`
  +cols+`</div>`);
}
/* ---- つなぎ目＝つなぎ方の帯 ---- */
function jnLinkHtml(j,i){
 let left=jnColsOf(i),right=jnColsOf(i+1);
 let opt=(cols,v)=>`<option value="">（列を選ぶ）</option>`+cols.map(c=>`<option value="${E(c)}"${c===v?' selected':''}>${E(c)}</option>`).join('');
 let m=(jnEditing._match||[])[i];
 let bar='';
 if(m&&m.both!=null){
  let tot=Math.max(1,(m.left_only||0)+(m.both||0)+(m.right_only||0));
  let pct=n=>((n||0)/tot*100).toFixed(1)+'%';
  bar=`<div class="jn-match${m.both?'':' is-ng'}"><div class="jn-bar">`
   +`<i class="b-left" style="width:${pct(m.left_only)}"></i><i class="b-both" style="width:${pct(m.both)}"></i><i class="b-right" style="width:${pct(m.right_only)}"></i>`
   +`</div><small>両方にある <b>${Number(m.both||0).toLocaleString()}</b> / 左だけ ${Number(m.left_only||0).toLocaleString()} / 右だけ ${Number(m.right_only||0).toLocaleString()}</small>`
   +(m.why?`<small>${E(m.why)}</small>`:'')+`</div>`;
 }
 return `<div class="jn-link" data-i="${i}">`
  +`<div class="jn-link-head"><i class="jn-alias">${E(jnEditing.sources[i].alias)}</i>と<i class="jn-alias">${E(jnEditing.sources[i+1].alias)}</i>をつなぐ</div>`
  +`<div class="mseg jn-types">`+joinMeta.types.map(t=>`<button type="button" class="${t.value===j.type?'on':''}" data-type="${E(t.value)}" title="${E(t.note)}">${E(t.label)}</button>`).join('')+`</div>`
  +`<div class="jn-keys"><small>キー</small>`
  +(j.keys||[]).map((k,n)=>`<div class="jn-key" data-n="${n}"><select class="jn-key-l">${opt(left,k.left)}</select>`
    +`<i>&#8660;</i><select class="jn-key-r">${opt(right,k.right)}</select>`
    +((j.keys||[]).length>1?'<button type="button" title="このキーを外す">×</button>':'')+`</div>`).join('')
  +`<button type="button" class="secondary mbtn jn-key-add">＋ キーを追加</button></div>`
  +jnHintHtml(i)
  +bar+`</div>`;
}
/* ---- キーの見当 ------------------------------------------------------------
   300列あるファイルを2つ並べて「突き合わせる列を選んでください」は、あまりに酷い。
   名前が似ているとも限らない（品番／品目コード／ITEM_CD は同じものを指す）。
   ローカルへ写してあるのだから、中身を実際に見て、値が重なっている組を出す。
   探すのは機械の仕事で、決めるのは人 ―― 押すまで何も変えない。 */
function jnHintHtml(i){
 if(jnHintBusy[i])return '<div class="jn-hint is-busy">実データからキーを探しています…</div>';
 // キーが決まっているなら、見当は用済み。出したままにすると、下の選択欄と同じことが
 // 2か所に出て、どちらが効いているのか読み解く手間だけが残る。呼べば戻ってくる。
 let j=jnEditing.joins[i]||{};
 if((j.keys||[]).some(k=>k.left&&k.right)&&!jnHintOpen[i])
  return '<button type="button" class="secondary mbtn jn-hint-again" title="両方のファイルの中身を見て、値が重なっている列の組を出します">キーを探す</button>';
 let h=jnHints[i];
 if(!h)return '';
 if(h.error)return `<div class="jn-hint is-ng">${E(h.error)}</div>`;
 if(!h.items||!h.items.length)
  return '<div class="jn-hint is-none">値が重なっている列は見つかりませんでした。'
   +'キーの書き方が違うのかもしれません（前ゼロ・空白・全角）</div>';
 return `<div class="jn-hint"><div class="jn-hint-head">実データで重なっている列</div>`
  +h.items.map((x,n)=>`<button type="button" class="jn-hint-item" data-n="${n}">`
   +`<b>${E(x.left)} <i>&#8660;</i> ${E(x.right)}</b>`
   +`<span>一致 ${Math.round(x.score*100)}% ・ ${Number(x.left_distinct).toLocaleString()}種類`
   +(x.unique?' ・ 右で1件に決まる':' ・ <em>右に重複あり（行が増えます）</em>')+`</span></button>`).join('')
  +`</div>`;
}
async function jnSuggestKeys(i,force){
 let ed=jnEditing,a=ed.sources[i],b=ed.sources[i+1];
 if(!a||!b||!a.path||!b.path)return;
 if(jnHintBusy[i]||(jnHints[i]&&!force))return;
 let pa=a.path,pb=b.path;
 jnHintBusy[i]=true;jnRenderFlow();
 let got;
 try{
  let d=await fetch('/api/join-keys',{method:'POST',headers:{'Content-Type':'application/json'},
    body:JSON.stringify({recipe:jnCollect(),index:i})}).then(r=>r.json());
  got=d.ok?{items:d.items||[]}:{error:d.error||'探せませんでした'};
 }catch{got={error:'探せませんでした（通信に失敗しました）'}}
 // 返事が来るまでに、開いているマスタ・両側のファイルが変わっていたら、この見当は古い。捨てる
 if(jnEditing!==ed)return;
 jnHintBusy[i]=false;
 if(ed.sources[i]===a&&ed.sources[i+1]===b&&a.path===pa&&b.path===pb)jnHints[i]=got;
 jnRenderFlow();
}
function jnRenderFlow(){
 let box=$('#jn-flow');if(!box||!jnEditing)return;
 // 描き直す前に、いま打っている欄を覚えておく（値は打つたびに jnEditing へ入れてあるので、描き直しても消えない。
 // 戻すのはフォーカスとカーソルの位置）。2.10.1 まで、打っている途中に返事が届くと、打った文字が消えていた
 let act=document.activeElement,keep=null;
 if(act&&box.contains(act)&&act.matches('input,select')){
  let host=act.closest('[data-i]'),row=act.closest('[data-n]');
  keep={sel:`.${host.className.split(' ')[0]}[data-i="${host.dataset.i}"] `+(row?`[data-n="${row.dataset.n}"] `:'')+'.'+act.className.split(' ')[0],
        a:act.selectionStart,b:act.selectionEnd};
 }
 box.innerHTML='<div class="jn-cards">'+jnEditing.sources.map(jnCardHtml).join('')+'</div>'
  +jnEditing.sources.slice(1).map((_,i)=>jnLinkHtml(jnEditing.joins[i]||{type:'inner',keys:[{left:'',right:''}]},i)).join('');
 if(keep){let el=box.querySelector(keep.sel);if(el){el.focus();try{if(keep.a!=null)el.setSelectionRange(keep.a,keep.b)}catch{}}}
 let note=$('#jn-flow-note');
 if(note)note.textContent=`${jnEditing.sources.length}ファイル / つなぎ目 ${jnEditing.joins.length}`
  +((jnEditing._rows!=null)?` / できあがり ${Number(jnEditing._rows).toLocaleString()}行`:'');
 // カードの操作
 $$('#jn-flow .jn-card').forEach(card=>{
  let i=Number(card.dataset.i),s=jnEditing.sources[i];
  // 入れ方を切り替えても、入っている場所はそのまま持ち越す。切り替えで消えると、
  // 「戻せない」不安から片方しか使えなくなる。
  let on=(sel,f)=>{let x=card.querySelector(sel);if(x)x.onchange=f};      // たたんだカードには欄が無い
  card.querySelectorAll('.jn-how button').forEach(b=>b.onclick=()=>{
   jnMode[jnKey(s)]=b.dataset.how;jnRenderFlow();
   if(jnMode[jnKey(s)]==='pick'&&!s.path)jnOpenPick(i,card.querySelector('.jn-pick-btn'));
  });
  let ed=card.querySelector('.jn-card-edit');
  if(ed)ed.onclick=()=>{let k=jnKey(s);jnFold.has(k)?jnFold.delete(k):jnFold.add(k);jnRenderFlow()};
  let pb=card.querySelector('.jn-pick-btn');
  if(pb)pb.onclick=()=>jnOpenPick(i,pb);
  let pi=card.querySelector('.jn-path');
  // 打つたびに覚える（描き直しで消えない）。読み取りは、欄を離れたときに1回
  if(pi){pi.oninput=e=>{s.path=e.target.value.trim()};
   pi.onchange=e=>{s.path=e.target.value.trim();delete jnHints[i];delete jnHints[i-1];jnProbeSource(i)}}
  on('.jn-format',e=>{s.format=e.target.value;jnProbeSource(i)});
  on('.jn-table',e=>{s.table=e.target.value;jnProbeSource(i)});
  on('.jn-sheet',e=>{s.sheet=e.target.value;jnProbeSource(i)});
  on('.jn-layout',e=>{s.layout_id=e.target.value;jnProbeSource(i)});
  let d=card.querySelector('.jn-card-del');
  if(d)d.onclick=()=>{
   let gone=jnEditing.sources.splice(i,1)[0];jnEditing.joins.splice(Math.max(0,i-1),1);
   jnEditing.sources.forEach((x,n)=>x.alias=JN_ALIAS[n]||('S'+(n+1)));
   // 残ったカードの読み取りの結果はそのまま使う（印で覚えているので、番号がずれても付け違えない）。
   // つなぎ目の見当と一致の数は、つなぎ目の番号が変わるので捨てる
   delete jnProbe[jnKey(gone)];jnHints={};jnHintBusy={};jnHintOpen={};jnEditing._match=[];
   jnEditing.columns=[];jnRenderFlow();jnRenderColumns();jnRefresh();
  };
 });
 // つなぎ目の操作
 $$('#jn-flow .jn-link').forEach(link=>{
  let i=Number(link.dataset.i),j=jnEditing.joins[i];
  link.querySelectorAll('.jn-types button').forEach(b=>b.onclick=()=>{j.type=b.dataset.type;jnRenderFlow();jnRefresh()});
  link.querySelectorAll('.jn-key').forEach(row=>{
   let n=Number(row.dataset.n);
   row.querySelector('.jn-key-l').onchange=e=>{
    j.keys[n].left=e.target.value;
    // 同じ名前の列が右にもあれば、そのまま埋める。ほとんどの結合は同名どうしなので、
    // ここで1回ぶんの操作と「どれだったか」を思い出す手間が消える。
    if(!j.keys[n].right&&jnColsOf(i+1).includes(e.target.value))j.keys[n].right=e.target.value;
    jnRenderFlow();jnRefresh();
   };
   row.querySelector('.jn-key-r').onchange=e=>{j.keys[n].right=e.target.value;jnRenderFlow();jnRefresh()};
   let del=row.querySelector('button');
   if(del)del.onclick=()=>{j.keys.splice(n,1);jnRenderFlow();jnRefresh()};
  });
  link.querySelector('.jn-key-add').onclick=()=>{j.keys.push({left:'',right:''});jnRenderFlow()};
  // 見当を押したら、そのままキーに入れる。押すまでは何も変えない。
  let again=link.querySelector('.jn-hint-again');
  if(again)again.onclick=()=>{jnHintOpen[i]=true;jnSuggestKeys(i,true)};
  link.querySelectorAll('.jn-hint-item').forEach(b=>b.onclick=()=>{
   let x=(jnHints[i]&&jnHints[i].items||[])[Number(b.dataset.n)];if(!x)return;
   jnHintOpen[i]=false;
   let empty=(j.keys||[]).findIndex(k=>!k.left&&!k.right);
   if(empty<0){j.keys=j.keys||[];j.keys.push({left:'',right:''});empty=j.keys.length-1}
   j.keys[empty]={left:x.left,right:x.right};
   jnRenderFlow();jnRefresh();
  });
 });
 // 両側の列がそろっていて、まだキーが決まっていないつなぎ目は、こちらから探しにいく。
 // 「探す」を押させると、押せることに気付かない人はずっと300列を目で追うことになる。
 jnEditing.joins.forEach((j,i)=>{
  let has=(j.keys||[]).some(k=>k.left&&k.right);
  if(!has&&jnColsOf(i).length&&jnColsOf(i+1).length)jnSuggestKeys(i);
 });
}
function jnRenderColumns(){
 let box=$('#jn-columns');if(!box||!jnEditing)return;
 box.classList.toggle('is-auto',jnColMode==='auto');
 let picked=new Set((jnEditing.columns||[]).map(c=>c.source+' '+c.name));
 // 「自動」のときは、同じ名前の列は先に出たほうだけを出す（キーの列が2度出ない）。
 // 全部を光らせると、実際には出ない列まで出るように見えてしまう。
 let auto=new Set(),used=new Set();
 jnEditing.sources.forEach((s,i)=>jnColsOf(i).forEach(c=>{
  if(used.has(c))return;used.add(c);auto.add(s.alias+' '+c);
 }));
 box.innerHTML=jnEditing.sources.map((s,i)=>{
  let cols=jnColsOf(i);
  if(!cols.length)return '';
  return `<div class="jn-colgroup" data-i="${i}"><i class="jn-alias jn-src">${E(s.alias)}</i>`
   +cols.map(c=>`<button type="button" class="${(jnColMode==='auto'?auto.has(s.alias+' '+c):picked.has(s.alias+' '+c))?'on':''}" data-col="${E(c)}">${E(c)}</button>`).join('')
   +`</div>`;
 }).join('')||'<p class="hint">ファイルを選ぶと、出せる列がここに並びます。</p>';
 $$('#jn-columns .jn-colgroup').forEach(g=>{
  let i=Number(g.dataset.i),s=jnEditing.sources[i];
  g.querySelectorAll('button').forEach(b=>b.onclick=()=>{
   let key=s.alias+' '+b.dataset.col;
   let cur=(jnEditing.columns||[]).filter(c=>c.source+' '+c.name!==key);
   if(cur.length===(jnEditing.columns||[]).length)cur.push({source:s.alias,name:b.dataset.col,as:''});
   jnEditing.columns=cur;jnRenderColumns();jnRefresh();
  });
 });
}
let jnProbeSeq={};
async function jnProbeSource(i){
 let ed=jnEditing,s=ed.sources[i],k=jnKey(s);
 // このファイルが変われば、その両隣のつなぎ目の見当はもう古い。持ち越すと、
 // 前のファイルの列名を勧め続けることになる。
 delete jnHints[i];delete jnHints[i-1];
 let seq=jnProbeSeq[k]=(jnProbeSeq[k]||0)+1;
 if(!s.path){jnProbe[k]=null;jnRenderFlow();jnRenderColumns();jnRefresh();return}
 let got;
 try{
  let d=await fetch('/api/join-source',{method:'POST',headers:{'Content-Type':'application/json'},
    body:JSON.stringify(jnSourceBody(s))}).then(r=>r.json());
  got=d.ok?d:{error:d.error||'読み取れませんでした'};
 }catch{got={error:'読み取れませんでした（通信に失敗しました）'}}
 // 返事が来るまでに、このカードを選び直した・外した・別のマスタを開いたなら、この返事は古い。捨てる
 // （2.10.1 まで、遅れて届いた前のファイルの列が、新しく選んだファイルの列を上書きしていた）
 if(jnEditing!==ed||!ed.sources.includes(s)||jnProbeSeq[k]!==seq)return;
 jnProbe[k]=got;
 if(got.ok){
  if(got.format&&got.format!==s.format&&got.format!=='fixed')s.format=got.format;
  if(got.tables&&got.tables.length&&!s.table)s.table=got.tables[0];
  if(got.sheets&&got.sheets.length&&!s.sheet)s.sheet=got.sheets[0];
 }
 jnRenderFlow();jnRenderColumns();jnRefresh();
}
function jnSourceBody(s){let {_k,...x}=s;return x}
function jnCollect(){
 // 送る・比べるのは保存する中身だけ（画面の都合の印・一致の数・使っている対象は入れない）
 let e=jnEditing;
 return {id:e.id||'',name:$('#jn-name').value.trim(),description:$('#jn-desc').value.trim(),
  sources:e.sources.map(jnSourceBody),joins:e.joins,columns:(jnColMode==='auto'?[]:(e.columns||[]))};
}
function jnRefresh(){
 clearTimeout(jnPreviewTimer);
 jnPreviewTimer=setTimeout(()=>{jnPreview();jnRenderOrder()},350);
 jnScheduleSave();
}
/* 保存は自動（2.10.1。読取マスタ 2.8.0 と同じ）。変えたら少し待って保存し、状態だけを出す。
   保存できない形（名前が無い・キーが無い など）は保存せず、その理由を同じ場所に出す。
   保存しても開き直さない ―― 2.10.0 までは［保存］のたびに開き直し、全部のファイルを読み直して、
   その間に打っていた欄も描き直していた。 */
let jnSaved='',jnAutoTimer=0,jnSaving=null,jnPreviewSeq=0,jnOrderSeq=0;
function jnAutoState(kind,text,when=''){
 let el=$('#jn-autosave');if(!el)return;
 el.className='lay-autosave'+(kind?' is-'+kind:'');
 el.innerHTML=E(text)+(when?` <small>${E(when)}</small>`:'');
}
function jnScheduleSave(){
 if(!jnEditing)return;
 clearTimeout(jnAutoTimer);
 if(JSON.stringify(jnCollect())===jnSaved){jnAutoTimer=0;return}
 jnAutoState('wait','変更を保存します…');
 jnAutoTimer=setTimeout(jnAutoSave,800);
}
async function jnAutoSave(){
 jnAutoTimer=0;
 if(jnSaving){await jnSaving;return jnScheduleSave()}
 if(!jnEditing)return;
 let ed=jnEditing,body=jnCollect(),snap=JSON.stringify(body);
 if(snap===jnSaved)return;
 if(!body.name)return jnAutoState('wait','結合マスタ名を入れると保存します');
 jnAutoState('busy','保存しています…');
 jnSaving=fetch('/api/join-recipes',{method:'POST',headers:{'Content-Type':'application/json'},body:snap})
  .then(r=>r.json()).catch(()=>null);
 let d=await jnSaving;jnSaving=null;
 if(jnEditing!==ed)return;
 if(!d||!d.ok)return jnAutoState('ng','保存できません: '+(d?.error||'通信に失敗しました'));
 let first=!ed.id;
 ed.id=d.recipe.id;ed.updated_at=d.recipe.updated_at;
 jnSaved=JSON.stringify({...body,id:d.recipe.id});
 let i=joinCache.findIndex(x=>x.id===d.recipe.id),keep={used_by:i>=0?joinCache[i].used_by:[]};
 if(i>=0)joinCache[i]={...d.recipe,...keep};else joinCache.push({...d.recipe,...keep});
 $('#jn-delete').hidden=false;jnRenderList();
 jnAutoState('ok',first?'作成して保存しました':'自動で保存しました',layWhen(d.recipe.updated_at));
 if(JSON.stringify(jnCollect())!==jnSaved)jnScheduleSave();
}
/* 別のマスタへ移る前に、待っている保存を済ませる。保存できない変更が残っているなら、捨ててよいかを聞く。 */
async function jnLeave(){
 if(!jnEditing)return true;
 if(jnAutoTimer){clearTimeout(jnAutoTimer);await jnAutoSave()}
 if(jnSaving)await jnSaving;
 if(JSON.stringify(jnCollect())!==jnSaved&&!confirm('保存できない変更があります（'+($('#jn-autosave')?.textContent||'')+'）。捨てて移りますか？'))return false;
 return true;
}
/* ---- 実行の順番 ------------------------------------------------------------
   結合の材料が、このアプリのほかの対象の出力であることは珍しくない。そのときは
   材料を作る側が先に走らないと、正しい形をした「1回ぶん古いファイル」が出来上がる。
   順番は実行時に自動で決まるが、決まったことが見えないと信用できない ――
   組み立てているその場に出す。 */
async function jnRenderOrder(){
 let box=$('#jn-order');if(!box||!jnEditing)return;
 let seq=++jnOrderSeq;
 let d=await fetch('/api/join-order',{method:'POST',headers:{'Content-Type':'application/json'},
   body:JSON.stringify({recipe:jnCollect()})}).then(r=>r.json()).catch(()=>null);
 if(seq!==jnOrderSeq)return;
 if(!d||!d.ok||!d.made_count){box.hidden=true;return}
 box.hidden=false;
 let made=d.sources.filter(x=>x.made_by.length);
 box.innerHTML=`<div class="jn-order-head"><i>順</i>`
  +`<b>${made.length}件の材料は、このアプリのほかの対象が作ります</b>`
  +`<span>その対象を先に実行し、作成中・まもなく作成なら${d.wait.enabled?`終わるまで待ってから`:''}結合します</span></div>`
  +made.map(x=>`<div class="jn-order-row"><i>${E(x.alias)}</i><b>${E(x.name)}</b>`
    +`<span>${x.made_by.map(m=>E(m.name)+(m.enabled?'':'（無効）')).join('、')}</span></div>`).join('')
  +(d.wait.enabled?`<small>実行の${d.wait.lookahead}秒後までの予定を見ます。最大${d.wait.max_wait}秒待ちます。`
    +`待ちきれないときは止めずに実行し、材料が古いかもしれないとログへ残します</small>`
   :`<small class="is-ng">「材料がそろうのを待つ」が切られています。順番だけ整えて、待たずに実行します（共通設定で変えられます）</small>`);
}
function jnColFrom(headers){
 let cols=jnEditing.columns||[];
 if(jnColMode!=='auto')return cols.length===headers.length?cols.map(c=>c.source):[];
 return headers.map(h=>jnEditing.sources.find((s,i)=>jnColsOf(i).includes(h))?.alias||'');
}
async function jnPreview(){
 let box=$('#jn-preview');if(!box||!jnEditing)return;
 let seq=++jnPreviewSeq;
 let ready=jnEditing.sources.every(s=>s.path)&&jnEditing.joins.every(j=>(j.keys||[]).some(k=>k.left&&k.right));
 if(!ready){box.innerHTML='<p class="hint">ファイルとキーがそろうと、できあがりの先頭12行がここに出ます。</p>';return}
 box.innerHTML='<p class="hint">つないでいます…</p>';
 let d=await fetch('/api/join-preview',{method:'POST',headers:{'Content-Type':'application/json'},
   body:JSON.stringify({recipe:jnCollect(),lines:12})}).then(r=>r.json()).catch(()=>null);
 // 返事が来るまでに設定を変えていたら、この結果は古い。捨てる（新しい頼みの返事を待つ）
 if(seq!==jnPreviewSeq||!jnEditing)return;
 if(!d)return box.innerHTML='<p class="lay-note is-ng">できあがりを取得できませんでした（通信に失敗しました）</p>';
 if(!d.ok){
  jnEditing._match=[];jnEditing._rows=null;jnRenderFlow();
  return box.innerHTML=`<p class="lay-note is-ng">${E(d.error||'つなげませんでした')}</p>`;
 }
 jnEditing._match=(d.stats.joins||[]);jnEditing._rows=d.stats.rows;
 jnRenderFlow();
 // 見出しに、どのファイルの列かの印を付ける（決められないときは付けない）
 let from=jnColFrom(d.headers);
 let head='<tr>'+d.headers.map((h,i)=>`<th>${from[i]?`<i class="jn-alias jn-src">${E(from[i])}</i>`:''}${E(h)}</th>`).join('')+'</tr>';
 let rows=d.rows.map(r=>'<tr>'+r.map(v=>`<td>${E(v)}</td>`).join('')+'</tr>').join('');
 box.innerHTML=`<div class="lay-scroll"><table>${head}${rows}</table></div>`
  +`<p class="hint">${Number(d.stats.rows).toLocaleString()}行 × ${d.headers.length}列（先頭${d.rows.length}行を表示）</p>`
  +(d.notes||[]).map(n=>`<p class="lay-note">${E(n)}</p>`).join('');
 let sql=$('#jn-sql');if(sql)sql.textContent=d.stats.sql||'';
}
function jnOpen(r){
 jnEditing=structuredClone(r||jnBlank());
 jnEditing.columns=jnEditing.columns||[];
 jnFold=new Set(jnEditing.sources.filter(s=>s.path).map(jnKey));
 jnEditing.sources.forEach(jnKey);
 clearTimeout(jnAutoTimer);jnAutoTimer=0;jnProbeSeq={};
 jnColMode=(jnEditing.columns.length?'pick':'auto');
 $$('#jn-col-mode button').forEach(b=>b.classList.toggle('on',b.dataset.colmode===jnColMode));
 jnProbe={};jnMode={};jnHints={};jnHintBusy={};jnHintOpen={};jnClosePick();
 $('#jn-empty').hidden=true;$('#jn-edit').hidden=false;
 $('#jn-name').value=jnEditing.name||'';$('#jn-desc').value=jnEditing.description||'';
 $('#jn-delete').hidden=!jnEditing.id;
 $('#jn-state').textContent=(r&&r.used_by&&r.used_by.length)?`${r.used_by.length}件の対象が使用中`:'';
 $('#jn-state').title=(r&&r.used_by||[]).join('\n');
 $('#jn-preview').innerHTML='';
 // 開いたときの形を覚える（新規でも。何も変えていないのに「保存します」と出さない・移るときに聞かない）
 jnSaved=JSON.stringify(jnCollect());
 jnAutoState(r?(r.updated_at?'ok':''):'wait',r&&r.updated_at?'自動で保存しました':(r?'':'結合マスタ名を入れると保存します'),r&&r.updated_at?layWhen(r.updated_at):'');
 jnRenderFlow();jnRenderColumns();jnRenderList();jnRenderOrder();
 jnEditing.sources.forEach((_,i)=>jnProbeSource(i));
}
async function jnDelete(){
 if(!jnEditing?.id)return;
 if(!confirm(`結合マスタ「${jnEditing.name}」を削除しますか？`))return;
 let d=await fetch('/api/join-recipes/'+encodeURIComponent(jnEditing.id),{method:'DELETE'}).then(r=>r.json()).catch(()=>null);
 if(!d||!d.ok)return toast(d?.error||'削除できませんでした');
 toast('削除しました');jnEditing=null;jnSaved='';clearTimeout(jnAutoTimer);jnAutoTimer=0;
 await loadJoins(true);jnRenderList();
 $('#jn-edit').hidden=true;$('#jn-empty').hidden=false;
}
async function openJoins(){
 await loadJoins(true);jnLoadCandidates(true);jnRenderList();
 // 開いているマスタは開き直さない。2.10.0 までは、ほかの画面から戻るたびに保存済みの形で開き直し、
 // 保存前の変更を捨て、全部のファイルを読み直していた。使っている対象の数だけ新しくする
 if(jnEditing&&jnEditing.id){let cur=joinCache.find(x=>x.id===jnEditing.id);
  if(cur)$('#jn-state').textContent=(cur.used_by&&cur.used_by.length)?`${cur.used_by.length}件の対象が使用中`:''}
}
/* 候補の一覧: 打って絞り、上下で選び、Enterで決める。マウスへ持ち替えずに済ませる。 */
if($('#jn-pick-q'))$('#jn-pick-q').oninput=e=>{jnPickQ=e.target.value;jnPickIdx=0;jnRenderPick()};
if($('#jn-pick-q'))$('#jn-pick-q').onkeydown=e=>{
 let n=jnPickList().length;
 if(e.key==='ArrowDown'){e.preventDefault();jnPickIdx=Math.min(n-1,jnPickIdx+1);jnRenderPick()}
 else if(e.key==='ArrowUp'){e.preventDefault();jnPickIdx=Math.max(0,jnPickIdx-1);jnRenderPick()}
 else if(e.key==='Enter'){e.preventDefault();if(n)jnPickChoose(jnPickIdx)}
 else if(e.key==='Escape'){e.preventDefault();jnClosePick()}
};
if($('#jn-pick-close'))$('#jn-pick-close').onclick=jnClosePick;
if($('#jn-pick-manual'))$('#jn-pick-manual').onclick=()=>{
 // 「一覧に無い」は行き止まりにしない。そのまま直接入力へ切り替えて、打てる状態で返す。
 let i=jnPickFor;jnClosePick();
 if(i>=0){jnMode[jnKey(jnEditing.sources[i])]='manual';jnRenderFlow();
  let el=document.querySelector(`#jn-flow .jn-card[data-i="${i}"] .jn-path`);if(el)el.focus()}
};
document.addEventListener('mousedown',e=>{
 let p=$('#jn-pick');
 if(p&&!p.hidden&&!p.contains(e.target)&&!e.target.closest('.jn-pick-btn'))jnClosePick();
});
if($('#jn-add'))$('#jn-add').onclick=async()=>{if(await jnLeave())jnOpen(null)};
['jn-name','jn-desc'].forEach(k=>{if($('#'+k))$('#'+k).oninput=jnScheduleSave});
if($('#jn-delete'))$('#jn-delete').onclick=jnDelete;
if($('#jn-search'))$('#jn-search').oninput=e=>{jnSearch=e.target.value;jnRenderList()};
if($('#jn-add-source'))$('#jn-add-source').onclick=()=>{
 if(jnEditing.sources.length>=joinMeta.max_sources)return toast(`ファイルは${joinMeta.max_sources}つまでです`);
 let n=jnEditing.sources.length;
 jnEditing.sources.push({alias:JN_ALIAS[n]||('S'+(n+1)),path:'',format:'csv',table:'',sheet:'',layout_id:''});
 jnEditing.joins.push({type:'inner',keys:[{left:'',right:''}]});
 jnRenderFlow();jnRenderColumns();
 // 足した直後にすることは1つしかない ―― どのファイルかを決めること。だから開いておく。
 let btn=document.querySelector(`#jn-flow .jn-card[data-i="${n}"] .jn-pick-btn`);
 if(btn){btn.scrollIntoView({block:'nearest',inline:'center'});jnOpenPick(n,btn)}
};
$$('#jn-col-mode button').forEach(b=>b.onclick=()=>{
 jnColMode=b.dataset.colmode;
 $$('#jn-col-mode button').forEach(x=>x.classList.toggle('on',x===b));
 jnRenderColumns();jnRefresh();
});
bindMasterIO('join',{export:'jn-export',import:'jn-import',file:'jn-file',format:'jn-format'});

/* ---- 落として取り込む ------------------------------------------------------
   受けているのはいまの画面。読取マスタを開いているなら読取マスタ、ファイル結合を
   開いているなら結合マスタ ―― どちらに入るのかを、落とす前に文字で出す。
   「落としたら何かが起きた」を作らない。 */
function dropKind(){
 if($('#layouts')?.classList.contains('on'))return 'layout';
 if($('#joins')?.classList.contains('on'))return 'join';
 return '';
}
let dropDepth=0;
function showVeil(on){
 let v=$('#drop-veil');if(!v)return;
 v.hidden=!on;
 if(!on)return;
 let k=dropKind();
 $('#drop-title').textContent=k==='layout'?'ここに落とすと読取マスタを取り込みます'
                                          :'ここに落とすと結合マスタを取り込みます';
 $('#drop-note').textContent='EXCEL（.xlsx）でも JSON でも受けます。同じ名前のものは置き換えます';
}
// dragenter/leave は子要素をまたぐたびに飛んでくる。数えておかないと、
// 中の要素の上を通っただけで案内が消える。
window.addEventListener('dragenter',e=>{
 if(!dropKind()||![...(e.dataTransfer?.types||[])].includes('Files'))return;
 e.preventDefault();dropDepth++;showVeil(true);
});
window.addEventListener('dragover',e=>{if(dropKind()&&$('#drop-veil')&&!$('#drop-veil').hidden)e.preventDefault()});
window.addEventListener('dragleave',e=>{
 if(!dropKind())return;
 dropDepth=Math.max(0,dropDepth-1);
 if(!dropDepth)showVeil(false);
});
window.addEventListener('drop',async e=>{
 let k=dropKind();
 dropDepth=0;showVeil(false);
 if(!k)return;
 let f=e.dataTransfer?.files?.[0];
 if(!f)return;
 e.preventDefault();
 await importMaster(k,f);
});
// 落とし先の無い所へファイルを落としたとき、WebView がそのファイルを開きに行かないようにする
// （窓は D&D を画面へ渡しているので、何もしないと既定の動きでファイルへ移ろうとする）。
window.addEventListener('dragover',e=>{if(!e.defaultPrevented&&[...(e.dataTransfer?.types||[])].includes('Files')){e.preventDefault();e.dataTransfer.dropEffect='none'}});
window.addEventListener('drop',e=>{if(e.dataTransfer?.files?.length)e.preventDefault()});
async function fillRecipePicker(selected){
 let sel=$('#m-recipe');if(!sel)return;
 let items=await loadJoins();
 sel.innerHTML='<option value="">選択してください</option>'+items.map(x=>
  `<option value="${E(x.id)}">${E(x.name)}（${(x.sources||[]).length}ファイル）</option>`).join('');
 sel.value=selected||'';
 let note=$('#m-recipe-note');
 if(note){
  let cur=items.find(x=>x.id===sel.value);
  note.textContent=cur?`${cur.name}: ${(cur.sources||[]).map(s=>jnBase(s.path)).join(' → ')}`
   :(items.length?'どのファイルをどのキーでつなぐかは「ファイル結合」で決めます。上から選んでください。'
    :'結合マスタがまだありません。上の「マスタを開く」から作成してください。');
 }
}
if($('#m-recipe'))$('#m-recipe').onchange=()=>{fillRecipePicker($('#m-recipe').value);dirty()};
if($('#m-recipe-open'))$('#m-recipe-open').onclick=()=>{$('#editor').close();document.querySelector('[data-p="joins"]')?.click()};

/* ==== Navigator の接続情報（1.99.0） ===========================================
   正本はこのPCの置き場（Windows の資格情報マネージャー）。共有の symnavim.conf は、まだ取り込んでいないPCの読み手と取り込み元。
   判断（出どころ・要るか・断ったか）はすべて中身（app.login_state）。画面は答えを描くだけ。パスワードは画面に来ない。
   初めて開いたとき（未登録・断っていない）だけ、登録を聞く。共有の symnavim.conf が読めれば「取り込む」を先に出す
   （打ち直させない）。「あとで」はこの起動のあいだだけ、「Navigator は使わない」はこのPCで覚える */
const postJson=(url,b)=>fetch(url,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(b||{})});
let loginState=null,loginAsked=false;
const LOGIN_ORIGIN={form:'画面から登録',conf:'symnavim.conf から取り込み'};
function loginVerdict(x){
 if(!x||!x.ok)return ['読めません','is-bad'];
 if(x.saved)return ['このPCに登録済み','is-ok'];
 if(x.error)return ['読めません','is-bad'];
 if(x.source==='conf')return ['共有のファイルから読んでいます','is-warn'];
 return x.needed?['未登録','is-bad']:['未登録（いまは不要）','is-idle'];
}
async function loadLogin(first){
 try{loginState=await fetch('/api/login',{cache:'no-store'}).then(r=>r.json())}catch{loginState=null}
 renderLogin();
 let x=loginState;
 if(first&&!loginAsked&&x&&x.ok&&!x.saved&&!x.declined&&!x.error){loginAsked=true;openLoginDialog(true)}
 return x;
}
function renderLogin(){
 let x=loginState,pill=$('#login-state');if(!pill)return;
 let [label,tone]=loginVerdict(x),c=x&&x.conf;
 pill.textContent=label;pill.className='pill rel-pill '+tone;
 let facts=x&&x.saved?[['サーバー',x.server],['利用者ID',x.user],['パスワード',x.has_password?'●●●●●●（登録済み）':'（なし）'],
   ['保存先',x.where],['登録',`${String(x.saved_at||'').replace('T',' ')}${LOGIN_ORIGIN[x.origin]?'（'+LOGIN_ORIGIN[x.origin]+'）':''}`]]
  :c&&c.ok?[['サーバー',c.server],['利用者ID',c.user],['読んでいるファイル',c.path]]:[];
 $('#login-facts').innerHTML=facts.map(([k,v])=>`<div><small>${E(k)}</small><b title="${E(v)}">${E(v)}</b></div>`).join('');
 $('#login-facts').hidden=!facts.length;
 $('#login-note').textContent=!x||!x.ok?'状態を読めませんでした。'
  :x.saved?(c?'共有に symnavim.conf が残っています（平文のパスワード入り）。このPCでは読みません。ほかのPCの取り込みが済んだら、共有から消してください。'
    :'Windows が、このPCのあなただけが読める形に暗号化して持ちます。抽出・RNEの調査・自動実行は、ここから読んでログインします。')
  :x.error?x.error
  :c&&c.ok?'このPCにはまだ登録していません。いまは共有の symnavim.conf から読んでいます。取り込むとこのPCに移り、ファイルは要らなくなります。'
  :c?`symnavim.conf を読めません: ${c.error}`
  :x.needed?'RNE の対象を実行するには、Navigator の接続情報が要ります。「登録する」から入れてください。'
  :'テキスト・結合だけなら要りません。RNE を使うときに登録してください。';
 $('#login-edit').textContent=x&&x.saved?'変更する':'登録する';
 $('#login-import').hidden=!(c&&c.ok&&!(x&&x.saved));
 $('#login-delete').hidden=!(x&&x.saved);
 paintSettingsStatus();
}
function openLoginDialog(first){
 let d=$('#login-dialog'),x=loginState||{},c=x.conf;if(!d)return;
 $('#login-title').textContent=x.saved?'接続情報を変更':'接続情報を登録';
 $('#login-lead').innerHTML=(first?'RNE で Navigator からデータを取り出すには、接続先と利用者ID・パスワードが要ります。<br>':'')
  +'入れた内容は <b>このPCのあなただけ</b>が読める形で保存し、ログインのたびにそこから使います。共有のフォルダーには置きません。';
 let box=$('#login-conf'),offer=!!(c&&c.ok&&!x.saved);
 box.hidden=!offer;
 box.innerHTML=offer?`<span>共有の symnavim.conf が見つかりました。この内容をそのまま取り込めます（打ち直す必要はありません）。</span>`
  +`<code>${E(c.path)}</code><span>サーバー <b>${E(c.server)}</b> ／ 利用者ID <b>${E(c.user)}</b></span>`
  +`<button type="button" id="login-conf-import">この内容で取り込む</button>`:'';
 if(offer)$('#login-conf-import').onclick=()=>loginImport('');
 $('#login-server').value=x.saved?x.server:(offer?c.server:'');
 $('#login-user').value=x.saved?x.user:(offer?c.user:'');
 $('#login-password').value='';
 $('#login-password').placeholder=x.saved?'変えないときは空のまま':'';
 $('#login-where').textContent=x.where||'このPCの保存場所';
 $('#login-decline').hidden=!first;
 $('#login-later').textContent=first?'あとで':'やめる';
 loginError('');
 if(!d.open)d.showModal();
 setTimeout(()=>(offer?$('#login-conf-import'):(x.saved?$('#login-password'):$('#login-server')))?.focus(),30);
}
function loginError(msg){let e=$('#login-error');if(e){e.textContent=msg||'';e.hidden=!msg}}
async function loginAfterSave(r,word){
 let d=await r.json().catch(()=>({}));
 if(!r.ok||!d.ok){loginError(d.error||'保存できませんでした');toast(d.error||'保存できませんでした');return false}
 loginState=d;renderLogin();$('#login-dialog')?.close();toast(word);refreshMachinePaths(0);return true;
}
async function loginImport(path){
 await loginAfterSave(await postJson('/api/login/import',{path}),'symnavim.conf の内容をこのPCに取り込みました');
}
if($('#login-form'))$('#login-form').onsubmit=async e=>{
 e.preventDefault();
 await loginAfterSave(await postJson('/api/login',{server:$('#login-server').value,user:$('#login-user').value,password:$('#login-password').value}),'接続情報をこのPCに保存しました');
};
if($('#login-later'))$('#login-later').onclick=()=>$('#login-dialog').close();
if($('#login-x'))$('#login-x').onclick=()=>$('#login-dialog').close();
if($('#login-decline'))$('#login-decline').onclick=async()=>{
 let d=await postJson('/api/login/decline',{yes:true}).then(r=>r.json()).catch(()=>null);
 if(d){loginState=d;renderLogin()}
 $('#login-dialog').close();toast('このPCでは聞かないようにしました。使うときは 共通設定 →「接続」から登録できます');
};
if($('#login-edit'))$('#login-edit').onclick=()=>openLoginDialog(false);
if($('#login-import'))$('#login-import').onclick=()=>loginImport('');
if($('#login-import-file'))$('#login-import-file').onclick=async()=>{let p=await browse('file',cfg?.symnavim_conf||'',paths.symnavim_conf[2]);if(p)loginImport(p)};
if($('#login-delete'))$('#login-delete').onclick=async()=>{
 if(!confirm('このPCに保存した Navigator の接続情報を消します。RNE の実行には、もう一度登録が要ります。よろしいですか？'))return;
 let d=await postJson('/api/login/delete').then(r=>r.json()).catch(()=>null);
 if(d&&d.ok){loginState=d;renderLogin();refreshMachinePaths(0);toast('このPCから接続情報を消しました')}else toast((d&&d.error)||'消せませんでした');
};

/* ==== 配布と更新（1.98.0） ===================================================
   判断はすべて中身（desktop/core の releaseset.rs・shortcut.rs）。画面は答えを描くだけ。
   見せ方は LotScope の方式（2.226.0。案と採点は tests/ui-proposals/2026-12-version-ui.*）
   - 使う人: 版の札の横の「更新あり」だけ。短い答え（/api/release/brief と update）を5分おきに読み、押すと開き直して入れ替わる。
     新しい版は裏で手元へ写してあるので、待つのは開き直しだけ。配る人が「推奨」にした版だけ、細い帯でも知らせる
   - 配る人: 設定の「配布と更新」。置き場 → ①版を置く ②配る版を選ぶ ③各PCがそろう → 版の表 → 新しいPCへ。ほかは畳む */
let relState=null,relBusy=false,relPoll=null,relBrief=null,relUpdate=null,relTitles={},relBannerDismissed='',relOldOpen=false,relFleetOpen=false,relRecOpen=false;
const REL_PLACE={installed:'このPCの写し',app:'共有から直に動かす',dev:'作る途中（開発の木）'};
const REL_SOURCE={local:'このPCの local.json',shared:'共有の設定',install:'このPCを入れた元',app:'アプリのフォルダー（既定）'};
const REL_FLEET_PLACE={installed:'写し',app:'共有から直に',dev:'開発'};
const REL_STAGE={check:'ZIP の中身を確かめています',copy:'置き場へ写しています',finish:'目録（manifest.json）を書いています'};
const relPost=postJson;
const relKey=v=>String(v||'').split(/[.\-]/).map(x=>/^\d+$/.test(x)?Number(x):0);
function relCmp(a,b){let x=relKey(a),y=relKey(b);for(let i=0;i<Math.max(x.length,y.length);i++){let d=(x[i]||0)-(y[i]||0);if(d)return d}return 0}
function relBytes(n){n=Number(n||0);return n>=1048576?(n/1048576).toFixed(1)+' MB':n>=1024?Math.round(n/1024)+' KB':n+' B'}
function relAge(sec){sec=Number(sec||0);return sec<90?'たった今':sec<5400?Math.round(sec/60)+'分前':sec<129600?Math.round(sec/3600)+'時間前':Math.round(sec/86400)+'日前'}
/* 状態の見出し（言葉と色）。色は 緑＝そろっている・琥珀＝次の起動で変わる・赤＝届かない・灰＝まだ決めていない */
function relVerdict(st){
 if(!st||!st.ok)return ['読めません','is-bad'];
 if(!st.reachable)return ['置き場に届きません','is-bad'];
 if(!st.release)return ['配る版は未決定','is-idle'];
 if(st.pending)return ['このPCは開き直すとそろいます','is-warn'];
 return ['このPCはそろっています','is-ok'];
}
async function loadRelease(){
 loadUsersRoot();
 if(relBusy)return;relBusy=true;
 let read=u=>fetch(u,{cache:'no-store'}).then(r=>r.json()).catch(()=>null);
 let [st,t]=await Promise.all([read('/api/release/status'),read('/api/release/titles')]);
 relState=st;relTitles=t?.titles||{};
 relBusy=false;renderRelease();
 if(relState&&relState.progress&&relState.progress.state==='running')relWatchProgress();
}
/* 各PCの並びを1度だけ数える（③の数・表の「使っているPC」・PC の一覧が同じ数を言う） */
function relCount(st,want){
 let f=st.fleet||[],live=f.filter(x=>!x.stale);
 return {live,ok:live.filter(x=>x.version===want),rest:live.filter(x=>x.version!==want),stale:f.filter(x=>x.stale)};
}
const relNames=(list,max=3)=>list.slice(0,max).map(x=>E(x.pc)).join('・')+(list.length>max?` ほか ${list.length-max} 台`:'');
const relTag=(tone,word)=>`<i class="rel-tag is-${tone}">${word}</i>`;
/* まだ配っていない新しい版。前の版へ戻してある（previous のほうが新しい）ときは、戻した先より新しい物だけを言う */
function relNext(st,want){
 let top=(st.versions||[])[0]?.version||'',prev=st.release?.previous||'';
 return top&&want&&relCmp(top,want)>0&&!(prev&&relCmp(prev,top)>=0)?top:'';
}
function renderRelease(){
 let st=relState,[label,tone]=relVerdict(st),pill=$('#rel-state');
 if(!pill)return;
 pill.textContent=label;pill.className='pill rel-pill '+tone;
 if(!st||!st.ok){$('#rel-place').innerHTML='<span class="rel-bad">状態を読めませんでした。少しおいて、この画面を開き直してください。</span>';return}
 let want=st.release?.version||'',now=new Date(),hm=`${now.getHours()}:${String(now.getMinutes()).padStart(2,'0')}`;
 $('#rel-place').innerHTML=`<b>配布の置き場</b><code title="${E(REL_SOURCE[st.dirSource]||st.dirSource)}で決まりました">${E(st.dir)}</code>`
  +(st.reachable?`${relTag('ok','届いています')}<small>${hm} に確かめました</small>`:`${relTag('bad','届きません')}<small>${E(st.why)}。いまの版のまま使えます</small>`)
  +(st.dirNote?`<small class="is-warn">${E(st.dirNote)}</small>`:'')
  +(st.dirAsked?`<div class="rel-asked"><b>設定に、別の置き場が入っています</b><code>${E(st.dirAsked)}</code><small>心当たりのある場所のときだけ移してください。移すと、その場所にある版のアプリをこのPCに入れて動かします。</small><span class="sp"></span><button type="button" class="secondary" id="rel-asked-no">いまの置き場のまま使う</button><button type="button" class="secondary" id="rel-asked-yes">この置き場に移す</button></div>`:'')
  +'<span class="sp"></span><button type="button" class="secondary" id="rel-check">確かめ直す</button><button type="button" class="secondary" id="rel-dir-open">置き場を変える…</button>';
 $('#rel-check').onclick=relCheck;
 if(st.dirAsked){$('#rel-asked-yes').onclick=()=>relSaveDir(st.dirAsked);$('#rel-asked-no').onclick=()=>relSaveDir(st.dirSource==='shared'?st.dir:'')}
 $('#rel-dir-open').onclick=()=>{let d=$('#rel-dir');d.hidden=!d.hidden;if(!d.hidden){$('#rel-dir-input').focus();relDirPreview()}};
 let ns=$('#rel-nested'),nested=st.nested||[];
 ns.hidden=!nested.length;
 ns.innerHTML=nested.length?`<b>版のフォルダーの中に紛れた版があります（1.99.0 までの置き方）</b><br>`+nested.map(n=>`${E(n.version)}: <code>${E(n.path)}</code>`).join('<br>')
   +`<br>この版は一覧に出ず、配れません。同じ ZIP をもう一度「ZIP から版を置く」から置けば ${E(st.versionsDir)} に並びます（紛れたフォルダーは、置き直したあと消してかまいません）。`:'';
 renderReleaseFlow(st,want);renderReleaseRecommend(st,want);renderReleaseFleet(st,want);renderReleaseVersions(st,want);renderReleaseEntry(st);
 let facts=[['動いている版',st.local],['配る版',want||'（未決定）'],['置き方',REL_PLACE[st.place]||st.place],
  ['データの基準',st.dataRoot,`設定のマスターの基準\n${st.dataRoot}`],
  ['相対パスの基準',st.relRoot||st.dataRoot,`相対パス（.\\…）はここを先に見ます（配布の置き場＝入口の DataRelay.exe があるフォルダー。版が変わっても動きません）\n${st.relRoot||st.dataRoot}`]];
 $('#rel-here').innerHTML=facts.map(([k,v,t])=>`<div><small>${E(k)}</small><b title="${E(t||v)}">${E(v)}</b></div>`).join('');
 let di=$('#rel-dir-input');if(di&&document.activeElement!==di)di.value=st.shared||'';
}
/* ①版を置く → ②配る版を選ぶ → ③各PCがそろう。強いボタンは、いま次にすることの1つだけ */
function renderReleaseFlow(st,want){
 let vs=st.versions||[],next=relNext(st,want),n=relCount(st,want),r=st.release||{},here=st.pending&&st.place!=='dev';
 let first=!vs.length?'put':next||!want?'pick':here?'here':'';
 let cls=k=>first===k?'':'secondary',off=st.reachable?'':' disabled title="置き場に届かないので置けません"';
 let step=(no,name,tone,big,small,act)=>`<li class="rel-step ${tone}"><b>${no} ${name}</b><strong>${big}</strong><small>${small}</small><div class="rel-step-act">${act}</div></li>`;
 let ago=n.stale.length?`<br>ほか ${n.stale.length} 台は 7 日以上つながっていません`:'';
 let pc=here?`このPCは ${E(st.local)} です。`:'';
 $('#rel-flow').innerHTML=step('①','版を置く',first==='put'?'is-next':'',vs.length?`${vs.length} 版`:'まだありません',vs.length?'GitHub の Releases の ZIP を選びます<br>置いただけでは配りません':'Releases の DataRelay_v（版）.zip を選びます<br>置いただけでは配りません',
   `<button type="button" id="rel-publish" class="${cls('put')}"${st.publishing?' disabled':off}>ZIP から版を置く…</button>`)
  +step('②','配る版を選ぶ',first==='pick'?'is-next':want?'is-done':'',want?E(want):'未決定',
   want?`${E(r.setAt||'')}・${E(r.setBy||'')}${r.previous?`・前は ${E(r.previous)}`:''}${next?`<br>新しい ${E(next)} を置いてあります。まだ配っていません`:''}`:vs.length?'下の表から選びます':'版を置くと選べます',
   (next||(!want&&vs[0])?`<button type="button" class="rel-set" data-v="${E(next||vs[0].version)}">${E(next||vs[0].version)} を配る</button>`:'')
   +(want?`<button type="button" class="textbtn" id="rel-rec-open">${E(want)} ${r.recommend?'の推奨を直す…':'を推奨にする…'}</button>`:''))
  +step('③','各PCがそろう',first==='here'?'is-next':want&&n.live.length&&!n.rest.length?'is-done':'',want?`${n.ok.length} / ${n.live.length} 台`:'—',
   !want?'配り始めると、各PCがここに並びます':(n.rest.length?`${relNames(n.rest)} は、開き直すとそろいます`:n.live.length?'使っているPCはすべてそろいました':'まだどのPCも開いていません')+ago,
   (want&&n.live.length?`<span class="rel-meter" role="img" aria-label="${n.live.length} 台のうち ${n.ok.length} 台がそろいました"><i style="width:${Math.round(n.ok.length/n.live.length*100)}%"></i></span>`:'')
   +(here?`<button type="button" class="${cls('here')}" id="rel-restart"${st.restartBlock?' disabled':''} title="${E(st.restartBlock?st.restartBlock+'。終わってから押してください':pc+'後始末をしてから開き直します。自動実行の予定はそのまま続きます')}">このPCを更新して開き直す</button>`:'')
   +((st.fleet||[]).length?`<button type="button" class="textbtn" id="rel-fleet-open" aria-expanded="${relFleetOpen}">PCの一覧${relFleetOpen?'を閉じる':''}</button>`:''));
 $('#rel-publish').onclick=relPublish;
 $$('#rel-flow .rel-set').forEach(b=>b.onclick=()=>relSetRelease(b.dataset.v));
 let on=(id,f)=>{let b=$(id);if(b)b.onclick=f};
 on('#rel-restart',relRestart);
 on('#rel-rec-open',()=>{relRecOpen=!relRecOpen;renderReleaseRecommend(relState,want);if(relRecOpen)$('#rel-rec-note').focus()});
 on('#rel-fleet-open',()=>{relFleetOpen=!relFleetOpen;renderRelease()});
}
/* 推奨: 配っている版を早めに入れてほしいとき、理由を1行添えて各PCの上に細い帯で出す。配る版を選び直すと外れる */
function renderReleaseRecommend(st,want){
 let box=$('#rel-rec'),now=st.release?.recommend||'';box.hidden=!(relRecOpen&&want);if(box.hidden)return;
 box.innerHTML=`<label for="rel-rec-note"><b>${E(want)} ${now?'の推奨の理由':'を推奨にする'}</b><span>早めに入れてほしい理由。各PCの画面の上に、細い帯で出ます</span></label>`
  +`<input id="rel-rec-note" maxlength="60" value="${E(now)}" placeholder="例: ACCESS の出力の不具合を直しました">`
  +`<button type="button" id="rel-rec-go">${now?'理由を保存':'推奨にする'}</button>${now?'<button type="button" class="secondary" id="rel-rec-off">推奨を外す</button>':''}<button type="button" class="textbtn" id="rel-rec-close">閉じる</button>`;
 let save=async on=>{let r=await relPost('/api/release/recommend',{on,note:$('#rel-rec-note').value}),d=await r.json().catch(()=>({}));
  if(!r.ok){toast(d.error||'変えられませんでした');return}
  relRecOpen=false;toast(on?`版 ${want} を推奨にしました`:'推奨を外しました');await loadRelease();loadReleaseBrief()};
 $('#rel-rec-go').onclick=()=>save(true);if($('#rel-rec-off'))$('#rel-rec-off').onclick=()=>save(false);
 $('#rel-rec-close').onclick=()=>{relRecOpen=false;box.hidden=true};
 $('#rel-rec-note').onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing)save(true)};
}
/* 版の表。いま使う版（配っている版・その前・このPCの版と、それより新しい物）を出し、古い版は畳む */
function renderReleaseVersions(st,want){
 let box=$('#rel-versions'),vs=st.versions||[];
 box.hidden=st.reachable&&!vs.length;   // まだ置いていないときは ① の案内だけにする
 if(!st.reachable){box.innerHTML='<p class="rel-empty">置き場に届かないため、置いてある版を読めません。</p>';return}
 if(!vs.length){box.innerHTML='';return}
 let prev=st.release?.previous||'',next=relNext(st,want),used=new Set([want,prev,st.local]);
 let last=vs.reduce((a,v,i)=>used.has(v.version)?i:a,-1),keep=Math.max(last+1,3);if(vs.length-keep<2)keep=vs.length;
 let row=v=>{
  let ver=v.version,on=(st.fleet||[]).filter(f=>f.version===ver),live=on.filter(f=>!f.stale),gone=on.filter(f=>f.stale),cur=ver===want,back=want&&relCmp(ver,want)<0;
  let tags=(cur?relTag('ok','配っている'):'')+(cur&&st.release.recommend?`<i class="rel-tag is-rec" title="${E(st.release.recommend)}">推奨</i>`:'')+(ver===prev&&!cur?relTag('idle','前に配った'):'')+(ver===st.local?relTag('here','このPC'):'')+(ver===next?relTag('new','まだ配っていない'):'');
  let pcs=(live.length?`<span title="${E(live.map(f=>f.pc).join('\n'))}">${relNames(live)}</span>`:'')+(gone.length?` <span class="rel-muted" title="7 日以上つながっていないPC">${gone.slice(0,2).map(f=>`${E(f.pc)}（${relAge(f.age)}）`).join('・')}${gone.length>2?` ほか ${gone.length-2} 台`:''}</span>`:'');
  let title=relTitles[ver]||'';
  return `<tr class="${cur?'is-current':''}"><td class="rel-ver">${E(ver)}</td><td>${tags}</td><td class="rel-what" title="${E(title)}">${E(title)||'<span class="rel-muted">—</span>'}</td>`
   +`<td title="${E(v.source)}・${v.files} ファイル・${relBytes(v.bytes)}">${E(v.placedAt)}<small>${E(v.placedBy)}</small></td><td>${pcs||'<span class="rel-muted">—</span>'}</td>`
   +(cur?'<td class="rel-act" colspan="2"><span class="rel-muted">配っている版は消せません</span></td>'
    :`<td class="rel-act"><button type="button" class="secondary rel-set" data-v="${E(ver)}">${back?'この版へ戻す':'この版を配る'}</button></td><td class="rel-act"><button type="button" class="rel-del${live.length?' is-used':''}" data-v="${E(ver)}" title="${live.length?E(live.map(f=>f.pc).join('・'))+' が使っています。':''}置き場からこの版を消します">消す</button></td>`)+'</tr>'};
 let old=vs.slice(keep),oldUsed=(st.fleet||[]).filter(f=>!f.stale&&old.some(v=>v.version===f.version));
 box.innerHTML=`<table class="rel-table"><thead><tr><th>版</th><th>状態</th><th>変わること</th><th>置いた日時・人</th><th>使っているPC</th><th colspan="2"></th></tr></thead><tbody>`+vs.slice(0,keep).map(row).join('')
  +(old.length?`<tr class="rel-old"><td colspan="7"><button type="button" class="textbtn" id="rel-old" aria-expanded="${relOldOpen}"><i class="rel-chev" aria-hidden="true"></i>古い版 ${old.length} 件</button><span class="rel-muted">${oldUsed.length?`${relNames(oldUsed)} が使用中`:'戻す・消す'}</span></td></tr>`+(relOldOpen?old.map(row).join(''):''):'')+'</tbody></table>';
 box.querySelectorAll('.rel-set').forEach(b=>b.onclick=()=>relSetRelease(b.dataset.v));
 box.querySelectorAll('.rel-del').forEach(b=>b.onclick=()=>relRemoveVersion(b.dataset.v));
 if($('#rel-old'))$('#rel-old').onclick=()=>{relOldOpen=!relOldOpen;renderReleaseVersions(relState,want);$('#rel-old')?.focus()};
}
function renderReleaseEntry(st){
 let box=$('#rel-entry'),e=st.reachable&&st.entry;
 box.className='rel-place';box.hidden=!e;if(!e)return;
 box.innerHTML='<b>新しいPCへ</b>'+(e.exists?`<code>${E(e.path)}</code><button type="button" class="secondary" id="rel-copy-entry">アドレスをコピー</button><small>このアドレスを渡して、ダブルクリックしてもらいます。そのPCへ配る版を写して開きます</small>`
  :'<small>配る版を決めると、置き場に入口（DataRelay.exe）ができ、渡すアドレスをここに出します。</small>');
 let cp=$('#rel-copy-entry');if(cp)cp.onclick=()=>copyTextValue(e.path,'入口のアドレス');
}
function renderReleaseFleet(st,want){
 let box=$('#rel-fleet'),f=(st.fleet||[]).slice().sort((a,b)=>(a.stale-b.stale)||(b.outdated-a.outdated)||(a.age-b.age));
 box.hidden=!relFleetOpen||!f.length;if(box.hidden)return;
 box.innerHTML='<table class="rel-table"><thead><tr><th>PC</th><th>利用者</th><th>版</th><th>状態</th><th>置き方</th><th>最後につながった日時</th></tr></thead><tbody>'
  +f.map(x=>`<tr class="${x.stale?'is-stale':''}"><td class="rel-ver">${E(x.pc)}</td><td>${E(x.user)}</td><td>${E(x.version)}</td><td>${x.stale?relTag('idle','しばらくつながっていません'):x.outdated?relTag('warn','開き直すとそろいます'):relTag('ok','そろっています')}</td><td>${E(REL_FLEET_PLACE[x.place]||x.place)}</td><td title="${E(x.at)}">${relAge(x.age)}</td></tr>`).join('')+'</tbody></table>';
}
/* 置いた版を消す。配る版は消せない（各PCが起動のたびにそろえる先）。その版でまだ動いているPCがあれば名前を出して確かめる
   （消しても、そのPCは手元の写しで動き続け、次の起動で配る版へそろう） */
async function relRemoveVersion(v){
 let on=(relState?.fleet||[]).filter(f=>f.version===v&&!f.stale).map(f=>f.pc);
 if(!confirm(`版 ${v} を置き場から消しますか？\n消した版へは戻せなくなります（同じ ZIP を置き直せば戻せます）。${v===relState?.release?.previous?'\n\nこの版は、不具合が出たときに戻す先（前に配った版）です。':''}`
  +(on.length?`\n\nこの版で動いているPC: ${on.join('・')}\nそのPCは手元の写しで動き続け、次の起動で配る版へそろいます。`:'')))return;
 let r=await relPost('/api/release/remove-version',{version:v}),d=await r.json().catch(()=>({}));
 if(!r.ok){toast(d.error||'消せませんでした');return}
 toast(`版 ${v} を消しました`);await loadRelease();
}
async function relSetRelease(v){
 let want=relState?.release?.version||'',back=want&&relCmp(v,want)<0;
 if(!confirm(`版 ${v} を配る版にしますか？\n全PCが次の起動でこの版にそろいます。${back?`\n（いま配っている版 ${want} より前の版へ戻します）`:''}`))return;
 let r=await relPost('/api/release/set',{version:v}),d=await r.json().catch(()=>({}));
 if(!r.ok){toast(d.error||'配る版を決められませんでした');return}
 toast(`版 ${v} を配る版にしました`);
 if((d.notes||[]).length)alert(d.notes.join('\n\n'));
 await loadRelease();loadReleaseBrief();
}
/* 版を置く（1.99.1）: ZIP を選ぶ → 中身を確かめて「置く先」と警告を見せる → 押してから置く。
   置く先はいつも <置き場>\versions\<版>。入れ子（ZIP の中の DataRelay が複数・置き場ごとの ZIP）や置き場の物は、
   中身（navi_release.inspect_zip）が見つけて外し、ここでは理由を読ませるだけ */
let relInspected=null;
async function relPublish(){
 let r=await relPost('/api/pick-file',{types:[['DataRelay の ZIP','*.zip'],['すべてのファイル','*.*']]}),d=await r.json().catch(()=>({}));
 if(!d.path)return;
 $('#rel-publish-note').textContent='ZIP の中身を確かめています…';
 let x=await relPost('/api/release/inspect',{path:d.path}).then(r=>r.json()).catch(()=>({ok:false,error:'確かめられませんでした'}));
 $('#rel-publish-note').textContent='';
 relInspected=x.version?{path:d.path,...x}:null;
 let box=$('#rel-inspect');
 if(!x.version){box.hidden=true;$('#rel-publish-note').textContent=x.error||'この ZIP は置けません';return}
 box.hidden=false;box.className='rel-inspect'+(x.ok?'':' is-bad');
 $('#rel-inspect-title').textContent=x.ok?`版 ${x.version} をこの内容で置きます`:`版 ${x.version} は置けません`;
 $('#rel-inspect-meta').textContent=`${x.files}ファイル・${relBytes(x.bytes)}`+(x.warnings?.length?`・注意 ${x.warnings.length}件`:'');
 $('#rel-inspect-dest').textContent=x.dest;
 let w=[...(x.warnings||[]),...(x.ok?[]:[x.error])];
 $('#rel-inspect-warn').hidden=!w.length;
 $('#rel-inspect-warn').innerHTML=w.map(t=>`<li>${E(t)}</li>`).join('');
 $('#rel-inspect-go').hidden=!x.ok;
 $('#rel-inspect-go').textContent=x.warnings?.length?'注意を読んだうえで置く':'この内容で置く';
}
async function relPublishGo(){
 let x=relInspected;if(!x)return;
 $('#rel-inspect').hidden=true;relInspected=null;
 let r2=await relPost('/api/release/publish',{path:x.path}),d2=await r2.json().catch(()=>({}));
 if(!r2.ok){$('#rel-publish-note').textContent=d2.error||'置けませんでした';return}
 $('#rel-publish-note').textContent='';relWatchProgress();
}
if($('#rel-inspect-go'))$('#rel-inspect-go').onclick=relPublishGo;
if($('#rel-inspect-cancel'))$('#rel-inspect-cancel').onclick=()=>{$('#rel-inspect').hidden=true;relInspected=null};
/* 置き場の入力: 押す前に「実際の置き場」と「版が並ぶ場所」を見せる（直す決まりは中身の release_root だけが持つ） */
let relDirTimer=null;
async function relDirPreview(){
 let box=$('#rel-dir-preview'),v=$('#rel-dir-input').value.trim();if(!box)return;
 let d=await relPost('/api/release/dir',{value:v,dry:true}).then(r=>r.json()).catch(()=>null);
 if(!d||!d.ok){box.hidden=true;return}
 box.hidden=false;
 box.innerHTML=`<span>${v?'置き場':'既定の置き場'}: <code>${E(d.dir)}</code></span><span>版が並ぶ場所: <code>${E(d.versionsDir)}\\&lt;版&gt;</code></span>`
  +(d.note?`<span class="is-warn">${E(d.note)}</span>`:'')+(d.reachable?'':`<span class="is-bad">いまは届きません: ${E(d.why||'')}</span>`);
}
if($('#rel-dir-input'))$('#rel-dir-input').addEventListener('input',()=>{clearTimeout(relDirTimer);relDirTimer=setTimeout(relDirPreview,450)});
function relWatchProgress(){
 clearInterval(relPoll);let box=$('#rel-progress'),res=$('#rel-publish-result');
 if(box)box.hidden=false;if(res)res.hidden=true;$('#rel-publish').disabled=true;
 relPoll=setInterval(async()=>{
  let p;try{p=await fetch('/api/release/progress',{cache:'no-store'}).then(r=>r.json())}catch{return}
  let pct=p.stage==='copy'&&p.total?Math.round((p.done||0)/p.total*100):p.stage==='finish'?100:3;
  $('#rel-progress-stage').textContent=(REL_STAGE[p.stage]||'確かめています')+(p.version?`（版 ${p.version}）`:'');
  $('#rel-progress-count').textContent=p.stage==='copy'?`${p.done||0}/${p.total||0}ファイル・${relBytes(p.bytes)} / ${relBytes(p.totalBytes)}`:'';
  $('#rel-progress-bar').style.width=pct+'%';
  if(p.state==='running')return;
  clearInterval(relPoll);if(box)box.hidden=true;
  if(res){res.hidden=false;let ok=p.state==='done',x=p.result||{};
   res.className='rel-result '+(ok?'is-ok':'is-bad');
   res.innerHTML=ok?`<b>版 ${E(x.version)} を置きました</b><span>${x.files}ファイル・${relBytes(x.bytes)}（${p.elapsed}秒）。配るには、上の ② の「${E(x.version)} を配る」を押してください。</span>`
    :`<b>置けませんでした</b><span>${E(p.error||'理由が分かりません')}</span>`}
  loadRelease();
 },500);
}
async function relSaveDir(value){
 let r=await relPost('/api/release/dir',{value}),d=await r.json().catch(()=>({}));
 if(!r.ok){$('#rel-dir-note').textContent=d.error||'変えられませんでした';return}
 // 共有の設定（マスター）が変わったので、画面の写しの版も合わせる（あとの自動保存が「ほかの画面で変わった」と断られない）
 if(cfg){cfg.update_dir=d.value}
 $('#rel-dir-note').textContent=(d.changed?(d.value?`置き場を ${d.value} にしました。このPCは次の起動から見ます。同じ設定を使うほかのPCでは、「配布と更新」で確かめてから移ります。`:'既定の置き場に戻しました。'):'変わっていません。')+(d.note?` ${d.note}`:'');
 if(d.value&&$('#rel-dir-input'))$('#rel-dir-input').value=d.value;
 loadRelease();relDirPreview();
}
/* 起動アイコン（1.99.2）: 場所ごとの有無は中身（navi_shortcut.state）が数える。作る・向け直すも中身。
   上の帯の「作る」とこの欄のボタンは同じ受け口を呼ぶ（where だけ違う） */
let scState=null;
async function loadShortcuts(){
 try{scState=await fetch('/api/shortcut',{cache:'no-store'}).then(r=>r.json())}catch{scState=null}
 let x=scState,box=$('#sc-places');if(!box)return;
 if(!x||!x.available){
  box.innerHTML='';
  $('#sc-note').textContent=x?.why||'起動アイコンの状態を読めませんでした。';return;
 }
 const base=t=>String(t||'').split(/[\\/]/).pop();
 box.innerHTML=x.places.map(p=>{let on=p.links.length,old=(p.old||[]).length,tone=on?' is-on':old?' is-old':'';
  // 字組みは「このPC」欄の事実の札と同じ: 上に小さく場所、大きく状態、下にファイル名（5案＋複合案から選んだ F・1.99.2）
  let word=on?'あります':old?'古い場所を指しています':'ありません';
  let file=on?E(base(p.links[0]))+(p.links.length>1?` ほか${p.links.length-1}個`:''):old?E(base(p.old[0].path)):'';
  let tip=on?p.links.join('\n'):old?p.old.map(o=>`${o.path}\n  → いまの行き先 ${o.target}`).join('\n'):p.folder;
  return `<div class="sc-place${tone}" title="${E(tip)}"><i aria-hidden="true">${on?'✓':old?'!':'○'}</i><div><small class="sc-where">${E(p.label)}</small>`
   +`<b>${word}</b>${file?`<small>${file}</small>`:''}</div>`
   +(on?'':`<button type="button" class="sc-make secondary" data-where="${E(p.where)}">${old?'ここへ向け直す':E(p.label)+'に作る'}</button>`)+`</div>`}).join('');
 box.querySelectorAll('.sc-make').forEach(b=>b.onclick=()=>relMakeShortcut([b.dataset.where]));   // その場所だけ作る・向け直す
 $('#sc-note').textContent=`開く exe: ${x.exe}`+(x.declined?'（上の帯での「今はしない」は、ここで作れば取り消されます）':'');
}
async function relMakeShortcut(where){
 let r=await relPost('/api/shortcut/make',Array.isArray(where)?{where,retarget:where}:{}),d=await r.json().catch(()=>({}));
 if(!r.ok&&!(d.made||[]).length&&!(d.retargeted||[]).length){toast(d.error||(d.errors||[]).join(' / ')||'起動アイコンを作れませんでした');return}
 let said=[(d.made||[]).length?`起動アイコンを作りました（${d.made.map(p=>p.split(/[\\/]/).slice(-2).join('\\')).join('・')}）`:'',
  (d.retargeted||[]).length?`${d.retargeted.length}個をここへ向け直しました`:''].filter(Boolean).join('／');
 toast(said||'起動アイコンはもうあります');
 loadShortcuts();loadReleaseBrief();if($('.settings-pane[data-cat="release"]')?.classList.contains('on'))loadRelease();
}
/* ユーザーごとのデータ（2.3.0・案 H。tests/ui-proposals/2026-10-user-data）。左に「あなたのデータ」（ログオン名・道・状態）、
   右に「ユーザーの置き場（全員共通）」。全員に効く変更は畳んで置く（押し間違えにくく）。決まりは navi_paths.users_root／user_dir */
async function loadUsersRoot(){
 let box=$('#ud-body');if(!box)return;let x;
 try{x=await fetch('/api/users-root',{cache:'no-store'}).then(r=>r.json())}catch{x=null}
 if(!x||!x.ok){box.innerHTML=`<p class="hint">${E((x&&x.error)||'ユーザーごとのデータの状態を読めませんでした')}</p>`;return}
 let st=x.inUse?'<span class="ud-state">このデータで動いています</span>'
  :`<span class="ud-state is-warn">${x.source==='install'?'共有の設定を使っています（下の「既定の設定」で移せます）':'置き場が届かないため、このPCの写しの data を使っています'}</span>`;
 box.innerHTML=`<div class="ud-two">
  <div class="ud-card"><h4>あなたのデータ</h4><div class="ud-name">${E(x.name||'（ログオン名が分かりません）')}</div><code>${E(x.inUse?x.mine:x.dataRoot)}</code>${st}${x.otherOwner?'<small class="is-warn">このフォルダーは、あなたのアカウントが作った物ではありません。管理者が用意した物なら問題ありません。心当たりが無ければ、対象の出力先と配布の置き場を確かめてください。</small>':''}</div>
  <div class="ud-card"><h4>ユーザーの置き場（全員共通）</h4><code>${E(x.root)}</code><small>${x.users.length}人分のデータ・PCが変わっても、共有からインストールすればそのまま使えます</small></div></div>
  <details class="ud-change"><summary>ユーザーの置き場を変える</summary><div class="ud-form">
   <div class="browse"><input id="ud-root-input" value="${E(x.configured)}" placeholder="空なら既定（${E(x.defaultRoot)}）"><div class="path-actions"><button id="ud-root-pick" type="button" class="browse-btn">参照</button></div></div>
   <div class="rel-actions"><button id="ud-root-save" type="button">この置き場にする</button><button id="ud-root-reset" type="button" class="secondary">既定に戻す</button><span id="ud-root-note" class="rel-note"></span></div>
   <p class="rel-note">いまある全員のフォルダーを新しい置き場へ写します（元の置き場は残します）。このPCは開き直すと、ほかの PC は次の起動から新しい置き場を使います。</p></div></details>`;
 $('#ud-root-pick').onclick=async()=>{let p=await browse('folder',$('#ud-root-input').value||x.root);if(p)$('#ud-root-input').value=p};
 let save=async v=>{let note=$('#ud-root-note');note.textContent='写しています…';
  let r=await fetch('/api/users-root',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({value:v})}),d=await r.json().catch(()=>({}));
  if(!r.ok||!d.ok){note.textContent='';toast(d.error||'変えられませんでした');return}
  if(!d.changed){note.textContent='いまと同じ置き場です';return}
  note.innerHTML=`${d.copied.length}人分を写しました。${d.restart?'<button type="button" id="ud-root-restart">開き直して新しい置き場を使う</button>':''}`;
  $('#ud-root-restart')?.addEventListener('click',relRestart);toast('ユーザーの置き場を変えました')};
 $('#ud-root-save').onclick=()=>save($('#ud-root-input').value.trim());
 $('#ud-root-reset').onclick=()=>save('');
}
async function relRestart(){
 let r=await fetch('/api/restart-app',{method:'POST'}),d=await r.json().catch(()=>({}));
 if(!r.ok){toast(d.error||'いまは開き直せません');return}
 appExiting=true;toast('開き直しています…（新しい窓が開くまで数秒かかります）');
}
/* 既定の設定（2.0.0）。置き場の defaults\ に置く「新しいPCが最初に持つ設定」。設定は各PCの手元（写しの data\）にあり、
   新しいPCは初回の起動でこれを手元へ入れる。すでに設定のあるPCには、既定が新しくなった次の起動で合わせ方を3択で聞く。
   画面は2つ: 配布と更新の「新しいPCへ渡す既定の設定」の欄（作る・外す・消す）と、起動時の3択（案 F: カード＋下に何が起きるか）。 */
const DEF_ORDER=['jobs','schedules','layouts','recipes','queries','rne'];
const DEF_PART={jobs:'対象の登録',schedules:'自動実行の予定',layouts:'読取マスタ',recipes:'結合マスタ',queries:'クエリ（Power Query）',rne:'RNE',settings:'共通設定'};
const DEF_MODES=[['add','差分追加','足りない物だけ足す'],['overwrite','上書き','既定にある物は既定の中身へ'],['keep','今のまま','何も変えない']];
let defState=null,defOffer=null,defMode='add',defOfferAsked=false;
const defWhen=s=>String(s||'').replace('T',' ').slice(0,16);
/* 名前の並びを短く見せる（多いときは「ほか n件」）。全部は title で読める */
function defNames(list,max=8,suffix=''){
 let a=(list||[]).map(String);if(!a.length)return '';
 let shown=a.slice(0,max).map(E).join('・');
 return `<span title="${E(a.join('\n'))}">${shown}${a.length>max?`<em class="def-more">ほか ${a.length-max}件</em>`:''}${E(suffix)}</span>`;
}
async function loadDefaults(){
 try{defState=await fetch('/api/defaults',{cache:'no-store'}).then(r=>r.json())}catch{defState=null}
 renderDefaults();
}
function renderDefaults(){
 let box=$('#def-body');if(!box)return;
 let x=defState;
 if(!x||!x.ok){box.innerHTML='<p class="rel-empty">既定の設定を読めませんでした。少しおいて「確かめ直す」を押してください。</p>';return}
 if(!x.reachable){box.innerHTML=`<p class="rel-empty">置き場に届かないため、既定の設定を読めません: ${E(x.why)}</p>`;return}
 let d=x.defaults||{},block=x.writeBlock||'',lock=block?' disabled':'',lockTitle=block?` title="${E(block)}"`:'';
 let how='<div class="setting-intro"><b>新しいPCは、初回の起動でこの設定を手元へ入れて始めます</b><span>すでに設定のあるPCには、既定を置き直した次の起動で、合わせ方（差分追加・上書き・今のまま）を聞きます。'
  +'接続の認証情報と置き場は入りません（PCごと・人ごとに違うため）。</span></div>';
 let warn=block?`<p class="rel-warn">${E(block)}</p>`:'';
 if(!d.exists){
  box.innerHTML=how+warn+`<div class="def-empty"><p><b>まだ既定の設定がありません。</b>新しいPCは、対象も予定も無い空の状態で始まります。</p>`
   +`<button type="button" class="secondary" id="def-make"${lock}${lockTitle}>このPCの設定から作る…</button></div><p class="rel-note">置く先: <code>${E(x.dir)}</code></p>`;
 }else{
  let c=d.counts||{};
  let facts=[['置いた日時',defWhen(d.savedAt)],['置いた人・PC',`${d.savedBy||'—'}・${d.pc||'—'}`],['対象',`${c.jobs||0}件`],['予定',`${c.schedules||0}件`],['RNE',`${c.rne||0}個`]];
  let chip=(p,n)=>`<em>${E(n)}<button type="button" class="def-out" data-part="${p}" data-name="${E(n)}"${lock} title="${E(block||'既定から外す')}" aria-label="${E(n)} を既定から外す">外す</button></em>`;
  let rows=DEF_ORDER.filter(p=>(d.parts[p]||[]).length).map(p=>`<div class="def-row"><b>${DEF_PART[p]} <span class="n">${d.parts[p].length}</span></b><span>${d.parts[p].map(n=>chip(p,n)).join('')}</span></div>`).join('');
  let none=DEF_ORDER.filter(p=>!(d.parts[p]||[]).length).map(p=>DEF_PART[p]);
  let st=d.settings?`<span class="z">入っています（${(d.settingsKeys||[]).length}項目: 出力先・RNE のフォルダー・控え など）</span><button type="button" class="def-out def-out-set" data-part="settings" data-name="共通設定"${lock}${lockTitle}>外す</button>`
   :'<span class="z">入っていない（各PCの共通設定はアプリの標準のまま始まります）</span>';
  box.innerHTML=how+warn+`<div class="rel-facts def-facts">${facts.map(([k,v])=>`<div><small>${E(k)}</small><b title="${E(v)}">${E(v)}</b></div>`).join('')}</div>`
   +(d.note?`<p class="def-memo">メモ: ${E(d.note)}</p>`:'')
   +`<div class="def-parts">${rows}${none.length?`<div class="def-row"><b>入っていない</b><span class="z">${none.join('・')}</span></div>`:''}<div class="def-row"><b>共通設定</b><span class="def-set">${st}</span></div></div>`
   +`<div class="rel-actions"><button type="button" class="secondary" id="def-make"${lock}${lockTitle}>このPCの設定から作り直す…</button><button type="button" id="def-delete" class="textbtn def-danger"${lock}${lockTitle}>既定を消す</button>`
   +`<span class="rel-note">置き場: <code>${E(x.dir)}</code></span></div>`;
 }
 let mk=$('#def-make');if(mk)mk.onclick=openDefaultsPicker;
 let dl=$('#def-delete');if(dl)dl.onclick=defDelete;
 box.querySelectorAll('.def-out').forEach(b=>b.onclick=()=>defRemove(b.dataset.part,b.dataset.name));
}
async function defRemove(part,name){
 let more=part==='jobs'?'\nこの対象の自動実行の予定と、ほかの対象が使っていない RNE も一緒に外します。':part==='settings'?'\n新しいPCの共通設定は、アプリの標準のまま始まります。':'';
 if(!confirm(`「${name}」を既定の設定から外しますか？${more}\n（このPCの設定は変わりません。外したものは、新しいPCへ渡らなくなります）`))return;
 let r=await relPost('/api/defaults/remove-items',{part,names:[name]}),d=await r.json().catch(()=>({}));
 if(!r.ok){toast(d.error||'外せませんでした');return}
 toast(`「${name}」を既定から外しました`);loadDefaults();
}
async function defDelete(){
 if(!confirm('既定の設定を消しますか？\n新しいPCは、対象も予定も無い空の状態で始まります。すでに設定のあるPCは、そのまま変わりません。'))return;
 let r=await relPost('/api/defaults/delete'),d=await r.json().catch(()=>({}));
 if(!r.ok){toast(d.error||'消せませんでした');return}
 toast('既定の設定を消しました');loadDefaults();
}
/* 作る・作り直す: このPCの登録から選んで置く。最初は、既定があればその中身・無ければ全部に印を付けておく（選び直す手間を減らす） */
async function openDefaultsPicker(){
 await loadDefaults();let x=defState;if(!x||!x.ok)return;
 let d=x.defaults||{},had=!!d.exists,parts=['jobs','layouts','recipes','queries'];
 let checked=(p,n)=>!had||(d.parts[p]||[]).includes(n);
 let list=p=>{let names=x.local[p]||[];
  if(!names.length)return `<p class="z">このPCに${DEF_PART[p]}はありません</p>`;
  return `<div class="def-pick-list">${names.map(n=>`<label><input type="checkbox" data-part="${p}" value="${E(n)}"${checked(p,n)?' checked':''}><span>${E(n)}</span></label>`).join('')}</div>`};
 $('#def-pick-body').innerHTML=`<div class="modalhead"><div><small>既定の設定</small><h2>${had?'このPCの設定から作り直す':'このPCの設定から作る'}</h2></div><button type="button" class="iconbtn" id="def-pick-x" aria-label="閉じる">×</button></div>`
  +`<div class="modalbody"><p class="dv-lead">印を付けたものを、置き場の既定の設定にします。${had?'<b>いまの既定はまるごと入れ替わります。</b>':''}対象が使う RNE は一緒に入れます（新しいPCでは手元の <code>.\\rne</code> から読みます）。</p>`
  +parts.map(p=>`<div class="def-pick-sec"><div class="def-pick-head"><b>${DEF_PART[p]}</b><span class="def-pick-count" data-count="${p}"></span>${(x.local[p]||[]).length?`<button type="button" class="textbtn" data-all="${p}">すべて</button><button type="button" class="textbtn" data-none="${p}">印を外す</button>`:''}</div>${list(p)}</div>`).join('')
  +`<div class="def-pick-sec def-pick-opts"><label><input type="checkbox" id="def-pick-sch"${!had||(d.counts||{}).schedules?' checked':''}><span><b>自動実行の予定も入れる</b><small>選んだ対象の予定だけが入ります。新しいPCは入れた時点から、その予定で自動実行します</small></span></label>`
  +`<label><input type="checkbox" id="def-pick-set"${!had||d.settings?' checked':''}><span><b>共通設定も入れる</b><small>出力先・RNE のフォルダー・抽出方式・控えなど。接続の認証情報と置き場は入りません</small></span></label>`
  +`<label class="def-pick-note"><span>メモ（任意。各PCで3択を聞くとき、何を変えたかとして見せます）</span><input id="def-pick-note" maxlength="120" value="${E(had?d.note||'':'')}" placeholder="例: 10月の棚卸し用の対象を足した"></label></div></div>`
  +`<div class="modalfoot"><span id="def-pick-sum" class="def-pick-sum"></span><button type="button" class="secondary" id="def-pick-cancel">やめる</button><button type="button" id="def-pick-go">この内容で既定を置く</button></div>`;
 let dlg=$('#def-pick-dialog'),body=$('#def-pick-body');
 let count=()=>{let n={};parts.forEach(p=>{n[p]=body.querySelectorAll(`input[data-part="${p}"]:checked`).length;let el=body.querySelector(`[data-count="${p}"]`);if(el)el.textContent=`${n[p]} / ${(x.local[p]||[]).length}`});
  $('#def-pick-sum').textContent=`対象 ${n.jobs}件・読取マスタ ${n.layouts}件・結合マスタ ${n.recipes}件・クエリ ${n.queries}件`;return n};
 body.querySelectorAll('input[data-part]').forEach(i=>i.onchange=count);
 body.querySelectorAll('[data-all],[data-none]').forEach(b=>b.onclick=()=>{let p=b.dataset.all||b.dataset.none;body.querySelectorAll(`input[data-part="${p}"]`).forEach(i=>i.checked=!!b.dataset.all);count()});
 count();
 let close=()=>dlg.close();$('#def-pick-x').onclick=close;$('#def-pick-cancel').onclick=close;
 $('#def-pick-go').onclick=async()=>{
  let pick=p=>[...body.querySelectorAll(`input[data-part="${p}"]:checked`)].map(i=>i.value),n=count();
  if(!n.jobs&&!n.layouts&&!n.recipes&&!n.queries&&!confirm('何も選んでいません。対象の無い既定（共通設定だけ）を置きますか？'))return;
  let go=$('#def-pick-go');go.disabled=true;go.textContent='置いています…';
  let r=await relPost('/api/defaults/save',{jobs:pick('jobs'),layouts:pick('layouts'),recipes:pick('recipes'),queries:pick('queries'),schedules:$('#def-pick-sch').checked,settings:$('#def-pick-set').checked,note:$('#def-pick-note').value.trim()}),
   res=await r.json().catch(()=>({}));
  go.disabled=false;go.textContent='この内容で既定を置く';
  if(!r.ok){toast(res.error||'既定を置けませんでした');return}
  close();toast(had?'既定の設定を作り直しました':'既定の設定を置きました');
  if((res.notes||[]).length)alert(res.notes.join('\n'));
  loadDefaults();
 };
 if(!dlg.open)dlg.showModal();
}
/* ---- 起動時の3択（案 F）。ログインの窓が開いていれば、閉じてから出す（2つの窓を重ねない） ---- */
async function checkDefaultsOffer(){
 if(defOfferAsked||appExiting)return;
 let lg=$('#login-dialog');if(lg&&lg.open){lg.addEventListener('close',()=>setTimeout(checkDefaultsOffer,300),{once:true});return}
 let o;try{o=await fetch('/api/defaults/offer',{cache:'no-store'}).then(r=>r.json())}catch{return}
 if(o.auto){defWaitFirst(0);return}   // 新しく写したPC: 聞かずに既定を入れている最中。入ったら画面を読み直す
 if(o.busy){setTimeout(checkDefaultsOffer,1500);return}   // 既定を当てている最中。済んでから聞き直す（途中の状態で3択を出さない）
 if(!o.show)return;
 defOfferAsked=true;defOffer=o;defMode='add';paintDefaultsOffer();
 let dlg=$('#def-dialog');if(dlg&&!dlg.open)dlg.showModal();
}
async function defWaitFirst(n){
 if(n>30)return;
 let o;try{o=await fetch('/api/defaults/offer',{cache:'no-store'}).then(r=>r.json())}catch{o={auto:true}}
 if(o.auto){setTimeout(()=>defWaitFirst(n+1),2000);return}
 await init();toast('既定の設定から始めました');
}
/* 選んだ当て方で「何が起きるか」を、項目の名前で見せる（件数だけでは、自分の対象が消えないか分からない） */
function defEffect(o,mode){
 let dif=o.diff||{},take=(k,parts=['jobs','layouts','recipes','queries','rne'])=>parts.flatMap(p=>((dif[p]||{})[k]||[]).map(n=>parts.length>1&&p!=='jobs'?`${n}（${DEF_PART[p]}）`:n));
 let migrate=o.kind==='migrate',localJobs=(dif.jobs||{}).local||[];
 // suffix は名前の続き（「の予定」）、note は2行目の補足
 let row=(label,tone,list,suffix='',note='')=>list.length?`<div class="def-eff ${tone}"><i>${label}</i>${defNames(list,8,suffix)}${note?`<small>${E(note)}</small>`:''}</div>`:'';
 if(mode==='keep')return migrate?row('写す','add',[`いまの共有の設定（対象 ${o.localCounts?.jobs||0}件・予定 ${o.localCounts?.schedules||0}件）をこのPCの手元へ写して、そのまま使います`])
  :row('変えない','keep',['すべて（この既定はもう聞きません）']);
 if(migrate&&mode==='overwrite'){
  let all=['jobs','layouts','recipes','queries','rne'].flatMap(p=>(o.defaults?.parts?.[p]||[]).map(n=>p==='jobs'?n:`${n}（${DEF_PART[p]}）`));
  return row('入れる','add',all.length?all:['（既定は空です）'])+row('写さない','keep',localJobs,'','共有には残ります')
   +(o.defaults?.settings?row('共通設定','chg',['既定の値で始めます']):'');
 }
 let addJobs=(dif.jobs||{}).add||[],schAdd=(dif.schedules||{}).add||[],schChg=(dif.schedules||{}).change||[];
 if(mode==='add')return (migrate?row('写す','add',['いまの共有の設定をこのPCの手元へ写します']):'')
  +row('足す','add',take('add'))+row('予定を足す','add',schAdd.filter(n=>addJobs.includes(n)),' の予定')
  +row('触らない','keep',take('change'),'','中身が違っても手元のまま')+row('残す','keep',localJobs)
  ||row('変わらない','keep',['足りない物はありません']);
 return row('足す','add',take('add'))+row('置き換える','chg',take('change'))+row('予定を合わせる','chg',[...schAdd,...schChg],' の予定')
  +((dif.settings||{}).change||[]).map(()=>row('共通設定','chg',['既定の値にします'])).join('')+row('残す','keep',localJobs,'','既定に無い物は消しません')
  ||row('変わらない','keep',['手元はすでに既定と同じです']);
}
function paintDefaultsOffer(){
 let o=defOffer,d=o.defaults||{},migrate=o.kind==='migrate',label=(DEF_MODES.find(m=>m[0]===defMode)||[])[1];
 let title=migrate?'この版から、設定はこのPCの手元に置きます':'置き場の既定の設定が新しくなりました';
 let lead=migrate?'これまでは共有の設定を全PCで使っていました。この版からは各PCが手元に持ちます。置き場の既定の設定との合わせ方を選んでください。'
  :`${E(defWhen(d.savedAt))} に ${E(d.savedBy||'')}（${E(d.pc||'')}）が置きました。${d.note?'「'+E(d.note)+'」':''}`;
 let block=o.restartBlock||'';
 $('#def-dialog-body').innerHTML=`<div class="modalhead"><div><small>既定の設定</small><h2>${title}</h2></div></div>`
  +`<div class="modalbody"><p class="dv-lead">${lead}</p><div class="def-cards" role="radiogroup" aria-label="合わせ方">`
  +DEF_MODES.map(([m,l,s])=>`<button type="button" class="def-card${m===defMode?' on':''}" role="radio" aria-checked="${m===defMode}" data-mode="${m}"><b>${l}</b><small>${s}</small></button>`).join('')+'</div>'
  +`<div class="def-what"><h4>${label}を選ぶと</h4>${defEffect(o,defMode)}</div>`
  +`<p class="dv-safe">どれを選んでも、変える前に手元の設定の控えを取ります${migrate?'。選ぶと一度開き直します':''}。</p>`
  +(block?`<p class="rel-warn">${E(block)}。終わってから選んでください（あとで決めても、次の起動でまた聞きます）。</p>`:'')+'</div>'
  +`<div class="modalfoot"><button type="button" class="secondary" id="def-later">あとで決める</button><button type="button" id="def-go"${block?' disabled':''}>${label}で進める</button></div>`;
 $$('#def-dialog-body .def-card').forEach(b=>b.onclick=()=>{defMode=b.dataset.mode;paintDefaultsOffer();$(`#def-dialog-body .def-card[data-mode="${defMode}"]`)?.focus()});
 $('#def-later').onclick=()=>{$('#def-dialog').close();toast('次の起動で、もう一度聞きます')};
 $('#def-go').onclick=defApply;
}
async function defApply(){
 let go=$('#def-go'),mode=defMode,label=(DEF_MODES.find(m=>m[0]===mode)||[])[1];
 go.disabled=true;go.textContent='進めています…';
 let r=await relPost('/api/defaults/apply',{mode}),d=await r.json().catch(()=>({}));
 if(!r.ok||d.ok===false){go.disabled=false;go.textContent=`${label}で進める`;toast(d.error||'進められませんでした');return}
 $('#def-dialog').close();
 if(d.restart){toast('設定を手元へ移しました。開き直します…');relRestart();return}
 let n=Object.values(d.done||{}).reduce((a,v)=>a+v.length,0);
 toast(mode==='keep'?'今のままにしました（この既定はもう聞きません）':`${label}しました（${n}件）`);
 await init();if($('.settings-pane[data-cat="release"]')?.classList.contains('on'))loadDefaults();
}
if($('#def-dialog'))$('#def-dialog').addEventListener('cancel',e=>{e.preventDefault();$('#def-later')?.click()});
/* 版の札の横の「更新あり」と、上の細い帯（推奨の版 → 起動アイコンの申し出 の順に1つだけ）。「あとで」はその版・その申し出のあいだ出さない */
async function loadReleaseBrief(){
 if(appExiting)return;
 try{[relBrief,relUpdate]=await Promise.all(['/api/release/brief','/api/release/update'].map(u=>fetch(u,{cache:'no-store'}).then(r=>r.json())))}catch{return}
 paintReleaseBanner();paintUpdateBadge();paintUpdate();
 if(relUpdate?.stage==='running')setTimeout(loadReleaseBrief,5000);   // 裏の取り込みが終わったことを、5分待たずに映す
}
/* 新しい版が配られているか（作る途中の木では言わない） */
const relPending=()=>!!(relBrief&&relBrief.pending&&relBrief.place!=='dev');
/* 更新の1行の説明。札の小窓と更新履歴の上の欄が同じ言葉を使う */
function relUpdateWord(){
 let x=relBrief,u=relUpdate||{};
 if(x.restartBlock)return `${x.restartBlock}。終わったら開き直せます。`;
 if(x.place!=='installed')return 'このPCへアプリを写して開きます。次からはその写しで動きます。';
 return ({done:'取り込み済みです。開き直しは数秒で終わります。',running:'裏で取り込んでいます。このまま使えます。',
  failed:'裏での取り込みは途中で止まりました。開き直したときに、もう一度取り込みます。'}[u.stage]||'開き直したときに取り込みます。')+'\n自動実行の予定は続きます。';
}
/* 推奨の理由の1行。「早めに」と必ず言う（理由だけでは急ぎと伝わらない） */
const relWhy=t=>/早めに|早めの/.test(t)?t:`${t.replace(/。$/,'')}。早めに更新してください`;
function paintUpdate(){
 let x=relBrief,u=relUpdate||{},on=relPending(),wrap=$('#upd'),box=$('#version-update');
 if(!wrap)return;
 wrap.hidden=!on;box.hidden=!on;renderVersionLog();if(!on)return;
 let back=u.back,news=u.news||[],pill=$('#upd-pill'),block=x.restartBlock?' disabled':'';
 pill.className='upd-pill'+(u.recommend&&!back?' is-rec':back?' is-back':'');
 pill.textContent=back?`前の版 ${x.want} へ戻ります`:u.recommend?`推奨の更新 ${x.want}`:`更新あり ${x.want}`;
 if(!back)pill.insertAdjacentHTML('beforeend','<i aria-hidden="true">↻</i>');
 let go=back?'戻して開き直す':'更新して開き直す',more=news.length>4?`<li class="upd-more">ほか ${news.length-4} 件</li>`:'';
 $('#upd-pop').innerHTML=`<div class="upd-card"><h3>${E(x.version)} → ${E(x.want)}</h3>`+(u.recommend&&!back?`<p class="upd-why">${E(relWhy(u.recommend))}</p>`:'')
  +(news.length?`<b>変わること</b><ul>${news.slice(0,4).map(n=>`<li>${E(n.title)}</li>`).join('')}${more}</ul>`:back?'<p>配る人が、配る版を前の版へ戻しました。</p>':'')
  +`<small>${E(relUpdateWord())}</small><div class="r"><button type="button" class="secondary" data-act="log">更新履歴</button><button type="button" data-act="go"${block}>${go}</button></div></div>`;
 box.innerHTML=`<div><b>${back?`配る版が ${E(x.want)} へ戻りました。`:`新しい版 ${E(x.want)} が配られています。`}</b>${E(relUpdateWord())}<small>押さなくても、次に開いたときに ${E(x.want)} で開きます</small></div><button type="button" data-act="go"${block}>${go}</button>`;
}
if($('#upd')){
 $('#upd-pill').onclick=relRestart;
 let act=e=>{let a=e.target.closest('[data-act]')?.dataset.act;if(a==='go')relRestart();if(a==='log')$('#version-badge').click()};
 $('#upd-pop').onclick=act;$('#version-update').onclick=act;
}
/* 版の隣の印: 配布の置き場に届かない（更新の仕組みから切り離されている）ときだけ出す（1.99.0）。
   届かなくても、いまの版のまま普通に使える。だから帯（行動を求める）ではなく、控えめな印（状態を知らせる）にする。
   まだ確かめていない（reachable が null）・作る途中の木では出さない。届くようになれば次に読んだとき消える */
function paintUpdateBadge(){
 let b=$('#update-badge'),x=relBrief;if(!b)return;
 let off=!!(x&&x.place!=='dev'&&x.reachable===false);
 b.hidden=!off;if(!off)return;
 b.title=`配布の置き場に届かないため、新しい版の確認を休んでいます。\n`
  +`アプリはいまの版 ${x.version} のまま、ふだんどおり使えます（自動実行も続きます）。\n`
  +`届くようになれば、自動で確認を再開します。\n\n`
  +(x.why?`理由: ${x.why}\n`:'')+(x.dir?`置き場: ${x.dir}\n`:'')+`\n押すと「配布と更新」を開きます`;
}
function openSettingsPane(cat){
 document.querySelector('nav button[data-p="paths"]')?.click();
 document.querySelector(`#settings-nav .settings-navbtn[data-cat="${cat}"]`)?.click();
}
if($('#update-badge'))$('#update-badge').onclick=()=>openSettingsPane('release');
function paintReleaseBanner(){
 let b=$('#release-banner'),x=relBrief,u=relUpdate||{};if(!b)return;
 let kind=relPending()&&u.recommend&&!u.back?'recommend':(!relPending()&&x&&x.shortcut&&x.shortcut.show?'shortcut':'');
 let key=kind+':'+(kind==='recommend'?x.want:'');
 if(kind&&relBannerDismissed===key)kind='';
 b.hidden=!kind;b.dataset.kind=kind;if(!kind)return;
 let p=$('#rb-primary'),s=$('#rb-secondary');
 if(kind==='recommend'){
  $('#rb-icon').textContent='↻';
  $('#rb-title').textContent=`推奨の更新 ${x.want}`;
  $('#rb-detail').textContent=relWhy(u.recommend)+(x.restartBlock?`（${x.restartBlock}。終わったら更新できます）`:'');
  p.textContent='更新して開き直す';p.disabled=!!x.restartBlock;p.onclick=relRestart;
  s.textContent='あとで';s.onclick=()=>{relBannerDismissed=key;paintReleaseBanner()};
 }else{
  let old=(x.shortcut.old||[]).length;
  $('#rb-icon').textContent='⌂';
  $('#rb-title').textContent=old?'起動アイコンを、このPCの DataRelay へ向け直しますか？':'デスクトップに DataRelay の起動アイコンを作りますか？';
  $('#rb-detail').textContent=old?`前からあるアイコン ${old}個を、このPCの写しへ向け直します（名前と場所はそのまま）。`:'このPCへ写した DataRelay を開くアイコンです。次からはそのアイコンで開けます。';
  p.textContent=old?'向け直す':'作る';p.disabled=false;p.onclick=()=>relMakeShortcut();
  s.textContent='今はしない';s.onclick=async()=>{await relPost('/api/shortcut/decline');relBannerDismissed=key;loadReleaseBrief();
   toast('あとで作るときは、共通設定 →「配布と更新」→「このPCの起動アイコン」から作れます')};
 }
}
async function relCheck(){await relPost('/api/release/check');await loadRelease();loadReleaseBrief();loadDefaults();toast('配る版を確かめました')}
if($('#rel-dir-save'))$('#rel-dir-save').onclick=()=>relSaveDir($('#rel-dir-input').value.trim());
if($('#rel-dir-reset'))$('#rel-dir-reset').onclick=()=>{$('#rel-dir-input').value='';relSaveDir('')};
if($('#rel-dir-pick'))$('#rel-dir-pick').onclick=async()=>{let d=await relPost('/api/pick-folder',{initial:$('#rel-dir-input').value||''}).then(r=>r.json()).catch(()=>({}));if(d.path)$('#rel-dir-input').value=d.path};
// 中身は起動の 15 秒後に初めて配る版を読む。その少しあとに帯を読み、あとは5分おき
setTimeout(loadReleaseBrief,20000);setInterval(()=>{if(document.visibilityState==='visible')loadReleaseBrief()},300000);

/* ==== Power Query（クエリ。M の式。2.4.0）=====================================
   読取マスタ・結合マスタと同じく、名前を付けて別に持ち、対象から選ぶ。式は Excel の詳細エディターの中身をそのまま貼れ、
   .odc（接続ファイルのエクスポート）・ブック（.xlsx）からは補助のクエリごと取り込める。
   画面は Power Query エディターと同じ並び（案の比較は tests/ui-proposals/2026-10-mquery。案 I）:
   左にクエリ（ヘルパー クエリとその他）・真ん中に数式バーと表・右にクエリの設定（名前・出すクエリ・適用したステップ・見本のファイル）・
   下に状態の帯。エディターは本家と同じく画面いっぱいの別の窓（モーダル）で開き、閉じるときに保存する
   （利用者の指定: 画面を最大限使い、表示できる情報量を増やす）。 */
let mqCache=[],mqEditing=null,mqSearch='',mqView=null,mqSel={query:'',step:''},mqSeq=0,mqDirty=false,mqFx=null,mqSamples=null,mqSampleKey='',mqAfterClose=null,mqSampleJob='';
const MQ_ICON={query:'▦',function:'fx',parameter:'⚙'};
const MQ_TYPE={text:'ABC',integer:'123',numeric:'1.2',date:'日付',datetime:'日時'};
async function mqLoad(){
 try{let d=await fetch('/api/m-queries',{cache:'no-store'}).then(r=>r.json());mqCache=d.items||[]}
 catch{mqCache=[]}
 return mqCache;
}
async function openMQueries(){await mqLoad();mqRenderList()}
function mqRenderList(){
 renderMasterList($('#mq-list'),{items:mqCache,query:mqSearch,current:mqEditing?.id,
  text:x=>[x.name,x.description,x.code].join(' '),
  meta:x=>`クエリ ${(x.queries||[]).length}本`,warn:x=>x.broken?'式が読めません':'',
  title:x=>[x.name,x.broken?'式が読めません':`クエリ ${(x.queries||[]).length}本 / 出す: ${x.output||x.main||''}`,
   (x.used_by||[]).length?`${x.used_by.length}件の対象が使用中`:'',x.description].filter(Boolean).join('\n'),
  empty:'まだ登録がありません。「新規作成」で式を貼り付けるか、「取り込み」で Excel の .odc・ブックを読み込めます。',
  open:id=>mqOpen(mqCache.find(x=>x.id===id))});
 renderMasterGuide($('#mq-empty'),{title:'クエリを開くか、作ります',items:mqCache,line:x=>x.broken?'式が読めません':`クエリ ${(x.queries||[]).length}本`,
  open:id=>mqOpen(mqCache.find(x=>x.id===id)),
  note:'エディターは画面いっぱいの別の窓で開き、閉じるときに保存します（Excel の「閉じて読み込む」と同じ）。作ったクエリは、対象ファイルの登録から選んで使います。',
  ways:[{label:'式を貼り付けて作る',note:'詳細エディターの中身をそのまま貼ります',run:()=>mqOpen(mqNew())},
        {label:'.odc・ブックから取り込む',note:'補助のクエリも、まとめて入ります',run:()=>$('#mq-file')?.click()},
        {label:'フォルダーから作る',note:'「フォルダーから結合」と同じ式を書きます',run:()=>{mqOpen(mqNew());$('#mq-adv-dialog')?.close();mqBuildOpen()}}]});
}
/* エディターを開く。閉じるときに保存する（after(保存したクエリ) は閉じたあとに呼ぶ。対象の編集から開いたとき選び直すため） */
function mqOpen(item,after,sampleJob=''){
 if(!item)return;
 mqSampleJob=sampleJob;   // 後処理に使うクエリ（取り出した表を参照する式）は、この対象の見本で下読みする（2.6.0）
 mqEditing={id:item.id||'',name:item.name||'',description:item.description||'',code:item.code||'',output:item.output||''};
 mqDirty=!item.id;mqView=null;mqSel={query:'',step:''};mqSamples=null;mqSampleKey='';mqAfterClose=after||null;
 mqRenderList();mqShell();mqSetDirty(mqDirty);mqMsg('');
 let fb=$('#mqe-build');if(fb)fb.hidden=!!sampleJob;   // 後処理のクエリ（取り出した表を受け取る）では、フォルダーから作るは使わない
 let dl=$('#mq-editor');if(!dl.open)dl.showModal();
 $('.mqe')?.focus({preventScroll:true});  // 最初のボタンに枠が付かないよう、窓そのものに置く
 if(mqEditing.code.trim())mqPreview();else{mqRender();mqAdvOpen()}
}
function mqMsg(text,actions){let m=$('#mqe-msg');if(!m)return;m.hidden=!text;m.innerHTML=text?`<span>${E(text)}</span>${actions||''}`:''}
/* 閉じる: 変更があれば保存してから閉じる。保存できなければ窓は閉じずに理由を出す */
async function mqClose(save=true){
 if(!mqEditing){$('#mq-editor').close();return}
 if(!mqEditing.id&&!mqEditing.code.trim())save=false;  // 何も書かずに閉じた新規は、保存するものが無い
 if(save){
  let fx=$('#mqx-fx');if(mqFx&&fx&&fx.value!==mqFx.text)mqFxApply(true);
  if(mqDirty||!mqEditing.id){
   let ok=await mqSave(true);
   if(!ok)return;
  }
 }
 let saved=mqEditing.id?{...mqEditing}:null,after=mqAfterClose;
 mqEditing=null;mqDirty=false;mqAfterClose=null;
 $('#mq-editor').close();
 await mqLoad();mqRenderList();
 if(after)after(saved);
}
function mqShell(){
 $('#mq-edit').innerHTML=`<div class="mqx">
 <aside class="mqx-tree"><div class="mqx-cap">クエリ <small id="mqx-count"></small></div><div id="mqx-tree" class="mqx-scroll"></div></aside>
 <section class="mqx-main">
  <div id="mqx-ribbon" class="mqx-ribbon" role="toolbar" aria-label="変換"></div>
  <div class="mqx-fx"><span class="mqx-fxl" aria-hidden="true">fx</span><textarea id="mqx-fx" rows="1" spellcheck="false" aria-label="選んだステップの式（Enter で当てる）"></textarea><button id="mqx-fx-ok" type="button" class="mqx-ib" title="この式を当てて確かめる（Enter）" disabled>✓</button><button id="mqx-fx-no" type="button" class="mqx-ib" title="元に戻す（Esc）" disabled>✕</button></div>
  <div id="mqx-notes" class="mqx-notes" hidden></div>
  <div id="mqx-body" class="mqx-body"></div>
  <div id="mqx-status" class="mqx-status"></div>
 </section>
 <aside class="mqx-side">
  <div class="mqx-cap">クエリの設定</div>
  <label class="mqx-f">名前<input id="mqx-name" maxlength="120"></label>
  <label class="mqx-f">用途メモ<input id="mqx-desc" maxlength="400" placeholder="例: 各ラインの日報を1つの表に"></label>
  <label class="mqx-f">出すクエリ<select id="mqx-out"></select></label>
  <div class="mqx-cap">適用したステップ <small id="mqx-steps-of"></small></div>
  <div id="mqx-steps" class="mqx-steps mqx-scroll"></div>
  <div id="mqx-sample" class="mqx-sample" hidden><label class="mqx-f">見本のファイル<select id="mqx-sample-sel"></select></label><small>ファイルごとの処理（ヘルパー クエリ）を、このファイルで確かめます。既定は一番上のファイルです。</small></div>
  <button id="mqx-del" type="button" class="mqx-del">このクエリを消す</button>
 </aside></div>`;
 $('#mqx-name').value=mqEditing.name;$('#mqx-desc').value=mqEditing.description;
 $('#mqx-name').oninput=e=>{mqEditing.name=e.target.value;mqSetDirty();$('#mqe-title').textContent=mqEditing.name};
 $('#mqx-desc').oninput=e=>{mqEditing.description=e.target.value;mqSetDirty()};
 $('#mqx-out').onchange=e=>{mqEditing.output=e.target.value;mqSetDirty();mqRenderTree()};
 let fx=$('#mqx-fx');
 fx.oninput=()=>{mqFxGrow();let on=mqFx&&fx.value!==mqFx.text;$('#mqx-fx-ok').disabled=!on;$('#mqx-fx-no').disabled=!on};
 fx.onkeydown=e=>{if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();mqFxApply()}else if(e.key==='Escape'&&mqFx&&fx.value!==mqFx.text){e.preventDefault();mqFxReset()}};  // 直しかけが無ければ、Esc は窓を閉じる（保存）
 $('#mqx-fx-ok').onclick=mqFxApply;$('#mqx-fx-no').onclick=mqFxReset;
 $('#mqx-del').onclick=mqDelete;
 $('#mqe-title').textContent=mqEditing.name;
 $('#mqx-sample-sel').onchange=mqSampleApply;
}
function mqSetDirty(on=true){mqDirty=on;let st=$('#mqe-state');if(st){st.textContent=on?'変更あり（閉じるときに保存します）':'保存済み';st.classList.toggle('hot',on)}}
async function mqPreview(opt={}){
 if(!mqEditing)return;
 let seq=++mqSeq,body=$('#mqx-body');
 if(body&&!mqView)body.innerHTML='<div class="mqx-wait">式を読んで、結果を作っています…</div>';
 $('#mqx-status')?.classList.add('is-busy');
 let d;
 try{d=await fetch('/api/m-query/preview',{method:'POST',headers:{'Content-Type':'application/json'},
   body:JSON.stringify({code:mqEditing.code,name:mqEditing.name||'クエリ1',query:mqSel.query||null,step:mqSel.step||null,full:!!opt.full,query_id:mqEditing.id||'',sample_job:mqSampleJob||''})}).then(r=>r.json())}
 catch(e){d={ok:false,queries:mqView?.queries||[],error:{message:'下読みに失敗しました: '+e.message}}}
 if(seq!==mqSeq)return;
 $('#mqx-status')?.classList.remove('is-busy');
 mqView=d;
 if(d.query)mqSel.query=d.query;
 mqRender();
 mqLoadSamples();
}
const mqErrQuery=d=>d&&!d.ok&&d.error?(d.error.origin_query||d.error.query||d.query):'';
const mqErrStep=d=>d&&!d.ok&&d.error?(d.error.origin_step||d.error.step||''):'';
function mqRender(){
 if(!mqEditing||!$('#mqx-tree'))return;
 mqRenderTree();mqRenderOut();mqRenderSteps();mqRenderFx();mqRenderBody();mqRenderStatus();mqRenderSample();mqRenderRibbon();
}
function mqRenderTree(){
 let d=mqView||{queries:[]},qs=d.queries||[],eq=mqErrQuery(d),sel=eq||mqSel.query||d.query,out=mqEditing.output||d.main;
 $('#mqx-count').textContent=qs.length?`[${qs.length}]`:'';
 let item=q=>`<button type="button" class="mqx-q${q.name===sel?' on':''}${q.name===eq?' bad':''}" data-q="${E(q.name)}" title="${E(q.name)}"><i class="mqx-ic k-${E(q.kind)}">${MQ_ICON[q.kind]||'▦'}</i><b>${E(q.name)}</b>${q.name===eq?'<em class="mqx-warn">⚠</em>':q.name===out?'<em class="mqx-outmark">出す</em>':''}</button>`;
 let h=qs.filter(q=>q.helper),o=qs.filter(q=>!q.helper);
 $('#mqx-tree').innerHTML=qs.length?((h.length?`<div class="mqx-group">ヘルパー クエリ [${h.length}]</div>${h.map(item).join('')}`:'')+`<div class="mqx-group">その他のクエリ [${o.length}]</div>${o.map(item).join('')}`)
  :'<p class="mqx-empty">式を貼り付けると、ここにクエリが並びます。</p>';
 $$('#mqx-tree .mqx-q').forEach(b=>b.onclick=()=>{if(mqFxPending())return;mqSel={query:b.dataset.q,step:''};mqPreview()});
}
function mqRenderOut(){
 let d=mqView||{queries:[]},sel=$('#mqx-out');if(!sel)return;
 let qs=(d.queries||[]).filter(q=>q.kind!=='function'&&q.kind!=='parameter');
 sel.innerHTML=`<option value="">${qs.length>1?`自動（${E(d.main||'—')}）`:'自動'}</option>`+qs.map(q=>`<option value="${E(q.name)}">${E(q.name)}${q.helper?'（ヘルパー）':''}</option>`).join('');
 sel.value=qs.some(q=>q.name===mqEditing.output)?mqEditing.output:'';
}
function mqCurQuery(){let d=mqView||{},name=(!d.ok&&mqErrQuery(d))||d.query||mqSel.query;return (d.queries||[]).find(q=>q.name===name)||null}
function mqRenderSteps(){
 let d=mqView||{},q=mqCurQuery(),box=$('#mqx-steps');
 $('#mqx-steps-of').textContent=q?`（${q.name}）`:'';
 if(!q){box.innerHTML='';return}
 let bad=mqErrQuery(d)===q.name?q.steps.indexOf(mqErrStep(d)):-1,cur=d.ok?q.steps.indexOf(d.step):bad;
 box.innerHTML=q.steps.map((s,i)=>`<button type="button" class="mqx-st${i===cur&&d.ok?' on':''}${i===bad?' bad':''}${bad>=0&&i>bad?' after':''}" data-s="${E(s)}" title="${E(s)}"><span>${i+1}</span><b>${E(s)}</b><em>${i===bad?'⚠':''}</em></button>`).join('');
 $$('#mqx-steps .mqx-st').forEach(b=>b.onclick=()=>{if(mqFxPending())return;mqSel={query:q.name,step:b.dataset.s};mqColSel=[];mqPreview()});
}
function mqStepSpan(){
 let d=mqView||{},q=mqCurQuery();if(!q)return null;
 let name=d.ok?d.step:(mqErrQuery(d)===q.name?mqErrStep(d):d.step);
 let i=q.steps.indexOf(name);if(i<0)i=q.steps.length-1;
 let sp=q.spans&&q.spans[i];return sp?{start:sp[0],end:sp[1],step:q.steps[i]}:null;
}
function mqRenderFx(){
 let fx=$('#mqx-fx'),sp=mqStepSpan();
 mqFx=sp?{...sp,text:mqEditing.code.slice(sp.start,sp.end)}:null;
 fx.value=mqFx?mqFx.text:'';fx.disabled=!mqFx;
 fx.closest('.mqx-fx').classList.toggle('bad',!!(mqView&&!mqView.ok&&mqFx&&mqErrStep(mqView)===mqFx.step));
 $('#mqx-fx-ok').disabled=true;$('#mqx-fx-no').disabled=true;mqFxGrow();
}
function mqFxGrow(){let fx=$('#mqx-fx');if(!fx)return;fx.style.height='auto';fx.style.height=Math.min(fx.scrollHeight,120)+'px'}
function mqFxPending(){let fx=$('#mqx-fx');if(mqFx&&fx&&fx.value!==mqFx.text){if(confirm('数式バーの変更を当てますか？（キャンセルで元に戻します）')){mqFxApply();return true}mqFxReset()}return false}
function mqFxApply(quiet){
 let fx=$('#mqx-fx');if(!mqFx||fx.value===mqFx.text)return;
 mqEditing.code=mqEditing.code.slice(0,mqFx.start)+fx.value+mqEditing.code.slice(mqFx.end);
 mqSel.step=mqFx.step;mqSetDirty();mqSampleKey='';if(!quiet)mqPreview();
}
function mqFxReset(){let fx=$('#mqx-fx');if(mqFx){fx.value=mqFx.text;mqFxGrow()}$('#mqx-fx-ok').disabled=true;$('#mqx-fx-no').disabled=true}
function mqCell(v,col){
 if(v===null||v===undefined)return `<td class="mqx-null${col&&col.out&&col.out!=='text'?' mqx-num':''}">null</td>`;   // 数の列の null は値と同じく右に（左に寄せると隣の列の値に見える）
 if(typeof v==='object')return v.e?`<td class="mqx-err" title="${E(v.e)}">Error</td>`:`<td class="mqx-nest">${E(v.n)}</td>`;
 if(typeof v==='number'){let pct=/Percentage/.test(col.type||'');return `<td class="mqx-num">${E(pct?(v*100).toFixed(2)+'%':Number.isInteger(v)?v:+v.toPrecision(12))}</td>`}
 if(typeof v==='boolean')return `<td>${v?'TRUE':'FALSE'}</td>`;
 return `<td>${E(v)}</td>`;
}
function mqRenderBody(){
 let d=mqView,box=$('#mqx-body');if(!box)return;
 if(!d){box.innerHTML=mqEditing.code.trim()?'<div class="mqx-wait">式を読んで、結果を作っています…</div>'
   :'<div class="mqx-start"><b>式を貼り付けて始めます</b><p>「詳細エディター」に Excel の詳細エディターの中身を貼り付けます。補助のクエリ（ファイルの変換 など）も一緒に使うときは、共通設定のこの画面の「取り込み」で Excel の .odc（接続ファイルのエクスポート）かブック（.xlsx）を読み込むと、まとめて入ります。フォルダーの Excel をつなぐだけなら「フォルダーから作る」。</p></div>';return}
 if(!d.ok){
  let e=d.error||{},line=mqErrLine(d);
  let lines=mqEditing.code.split('\n'),from=Math.max(1,line-6),to=Math.min(lines.length,line+12);
  let near=line?`<pre class="mqx-near">${lines.slice(from-1,to).map((l,k)=>`<span class="${from+k===line?'bad':''}"><i>${from+k}</i>${E(l)||' '}</span>`).join('')}</pre>`:'';
  box.innerHTML=`<div class="mqx-errbox"><b>${E(e.step?`ステップ「${e.step}」で止まりました`:'式を読めません')}${e.origin_step&&e.origin_step!==e.step?`（もとはステップ「${E(e.origin_step)}」）`:''}</b><p>${E(e.message||'')}</p><small>${E(e.query?`クエリ「${e.origin_query||e.query}」`:'')}${line?` · 式の ${line} 行目`:''}</small><div><button type="button" class="secondary" id="mqx-err-open">詳細エディターで開く${line?`（${line}行目）`:''}</button></div></div>${near}`;
  $('#mqx-err-open').onclick=()=>mqAdvOpen(line);return;
 }
 if(!d.columns||!d.columns.length){
  let q=mqCurQuery();
  box.innerHTML=`<div class="mqx-value">${q&&q.kind==='function'?'<b>関数のクエリです</b><p>ほかのクエリから呼ばれて、ファイル1つぶんを処理します（例: each ファイルの変換([Content])）。中身を確かめるときは、ヘルパー クエリの「サンプル ファイルの変換」か、メインのクエリを選びます。</p>'
   :`<b>${E(d.kind||'値')}</b><p>${E(typeof d.value==='object'&&d.value?(d.value.n||d.value.e||''):String(d.value??'null'))}</p>`}</div>`;return;
 }
 mqColSel=mqColSel.filter(n=>d.columns.some(c=>c.name===n));
 let sel=new Set(mqColSel);
 box.innerHTML=`<table class="mqx-table"><thead><tr><th class="mqx-rn"></th>${d.columns.map((c,k)=>`<th class="${c.out!=='text'?'mqx-numh':''}${sel.has(c.name)?' sel':''}" data-k="${k}" title="${E(c.name)}（${E(c.type)}）。押して選ぶ（Ctrl・Shift で複数）"><i class="mqx-ty t-${E(c.out)}">${E(MQ_TYPE[c.out]||'ABC')}</i>${E(c.name)}</th>`).join('')}</tr></thead><tbody>${(d.rows||[]).map((r,i)=>`<tr><td class="mqx-rn">${i+1}</td>${r.map((v,j)=>mqCell(v,d.columns[j]).replace('<td',sel.has(d.columns[j].name)?'<td data-sel="1"':'<td')).join('')}</tr>`).join('')}</tbody></table>`;
 box.querySelectorAll('th[data-k]').forEach(th=>th.onclick=e=>mqPickCol(Number(th.dataset.k),e));
}
/* 列を選ぶ（Excel と同じ: 押す=その列だけ、Ctrl=足す・外す、Shift=前に選んだ列からここまで）。選んだ列に「変換」の札を当てる */
let mqColSel=[],mqColAnchor=-1;
function mqPickCol(k,e){
 let cols=((mqView||{}).columns||[]).map(c=>c.name),n=cols[k];if(n===undefined)return;
 if(e.shiftKey&&mqColAnchor>=0){let a=Math.min(mqColAnchor,k),b=Math.max(mqColAnchor,k);mqColSel=cols.slice(a,b+1)}
 else if(e.ctrlKey||e.metaKey){mqColSel=mqColSel.includes(n)?mqColSel.filter(x=>x!==n):[...mqColSel,n];mqColAnchor=k}
 else{mqColSel=mqColSel.length===1&&mqColSel[0]===n?[]:[n];mqColAnchor=k}
 mqRenderBody();mqRenderRibbon();
}
function mqErrLine(d){
 let e=d.error||{};if(e.line)return e.line;
 let qn=mqErrQuery(d),q=(d.queries||[]).find(x=>x.name===qn);if(!q)return 0;
 let i=q.steps.indexOf(mqErrStep(d));let sp=q.spans&&q.spans[i>=0?i:0];if(!sp)return 0;
 return mqEditing.code.slice(0,sp[0]).split('\n').length;
}
function mqRenderStatus(){
 let d=mqView,box=$('#mqx-status');if(!box)return;
 if(!d){box.innerHTML='<span>まだ確かめていません</span>';box.className='mqx-status';return}
 let bits=[];
 if(d.ok&&d.columns&&d.columns.length){bits.push(`${d.columns.length} 列, ${d.row_count} 行`);if(d.row_count>(d.rows||[]).length)bits.push(`先頭 ${d.rows.length} 行を表示`);if(d.error_cells)bits.push(`誤りのセル ${d.error_cells}（出すときは空）`)}
 else if(!d.ok)bits.push(`止まりました: クエリ「${mqErrQuery(d)}」${mqErrStep(d)?`のステップ「${mqErrStep(d)}」`:''}`);
 bits.push('各シート・CSV の先頭 1000 行で下読み（実行ではすべて読みます）');
 box.className='mqx-status'+(d.ok?(d.error_cells?' warn':''):' bad');
 box.innerHTML=`<span>${E(bits.join(' · '))}</span><span class="mqx-sp"></span><span>${d.elapsed!=null?d.elapsed+'秒':''}</span>`;
 let n=$('#mqx-notes'),notes=(d.notes||[]).filter(x=>!/先頭 \d+ 行だけを読んで/.test(x));
 // 後処理のクエリ（2.6.0）: 「取り出した表」に何を入れて下読みしているか
 let ins=d.input_sample,info=ins?`「取り出した表」＝対象「${ins.job}」の${ins.source==='sample'?'前回の実行で取り出した表':'いまの出力ファイル'}（${Number(ins.total_rows??ins.rows).toLocaleString()}行${ins.saved_at?` · ${String(ins.saved_at).replace('T',' ').slice(5,16)}`:''}）。実行では、その回の表が入ります`
  :d.uses_input?'「取り出した表」を使う後処理のクエリです。対象の「後処理」から開くと、その対象の前回の実行の表で下読みします':'';
 n.hidden=!notes.length&&!info;n.innerHTML=(info?`<p class="mqx-info">${E(info)}</p>`:'')+notes.map(x=>`<p>${E(x)}</p>`).join('');
}
/* 見本のファイル: サンプル ファイルの最後のステップ（…{番号}[Content]）の番号を書き換える（Power Query で見本を変えるのと同じ） */
async function mqLoadSamples(){
 let key=mqEditing.code;if(key===mqSampleKey){mqRenderSample();return}
 mqSampleKey=key;mqSamples=null;
 if(!(mqView&&(mqView.queries||[]).some(q=>q.helper))){mqRenderSample();return}
 try{mqSamples=await fetch('/api/m-query/samples',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({code:key,name:mqEditing.name})}).then(r=>r.json())}catch{mqSamples=null}
 mqRenderSample();
}
function mqRenderSample(){
 let box=$('#mqx-sample');if(!box)return;
 let q=mqCurQuery(),s=mqSamples;
 let show=!!(s&&s.ok&&q&&q.helper&&q.kind!=='function'&&(s.files||[]).length);
 box.hidden=!show;if(!show)return;
 $('#mqx-sample-sel').innerHTML=s.files.map(f=>`<option value="${f.i}" title="${E(f.folder)}">${f.i+1}. ${E(f.name)}</option>`).join('')+(s.total>s.files.length?`<option disabled>ほか ${s.total-s.files.length} 件</option>`:'');
 $('#mqx-sample-sel').value=String(s.index);
}
function mqSampleApply(){
 let s=mqSamples,v=$('#mqx-sample-sel').value;if(!s||!s.span)return;
 mqEditing.code=mqEditing.code.slice(0,s.span[0])+v+mqEditing.code.slice(s.span[1]);
 mqSetDirty();mqSampleKey='';mqPreview();
}
/* 詳細エディター（式の全体）。止まっていれば、その行を選んで開く */
function mqAdvOpen(line){
 let dl=$('#mq-adv-dialog'),ta=$('#mq-adv-text');if(!dl||!ta)return;
 ta.value=mqEditing?mqEditing.code:'';
 $('#mq-adv-title').textContent=mqEditing?.name||'クエリ';
 dl.showModal();ta.focus();
 line=line||(mqView&&!mqView.ok?mqErrLine(mqView):0);
 if(line){let lines=ta.value.split('\n'),a=lines.slice(0,line-1).join('\n').length+(line>1?1:0),b=a+(lines[line-1]||'').length;ta.setSelectionRange(a,b);ta.scrollTop=Math.max(0,(line-4)*18)}
 mqAdvPos();
}
function mqAdvPos(){let ta=$('#mq-adv-text');if(!ta)return;let pre=ta.value.slice(0,ta.selectionStart).split('\n');$('#mq-adv-pos').textContent=`${pre.length}行 ${pre[pre.length-1].length+1}文字目 · 全 ${ta.value.split('\n').length} 行`}
if($('#mq-adv-text')){let ta=$('#mq-adv-text');['keyup','click','input'].forEach(ev=>ta.addEventListener(ev,mqAdvPos));
 ta.addEventListener('keydown',e=>{if(e.key==='Tab'&&!e.shiftKey){e.preventDefault();let a=ta.selectionStart,b=ta.selectionEnd;ta.value=ta.value.slice(0,a)+'    '+ta.value.slice(b);ta.setSelectionRange(a+4,a+4)}})}
if($('#mq-adv-ok'))$('#mq-adv-ok').onclick=()=>{
 let v=$('#mq-adv-text').value;$('#mq-adv-dialog').close();
 if(!mqEditing||v===mqEditing.code)return;
 mqEditing.code=v.replace(/\r\n?/g,'\n');mqSetDirty();mqSel={query:'',step:''};mqView=null;mqSampleKey='';mqPreview();
};
if($('#mq-adv-cancel'))$('#mq-adv-cancel').onclick=()=>$('#mq-adv-dialog').close();
if($('#mq-adv-close'))$('#mq-adv-close').onclick=()=>$('#mq-adv-dialog').close();
/* フォルダーから作る: フォルダー・シート・ファイル名の絞り込みから、「フォルダーから結合」と同じ道筋の式を書く */
function mqBuildOpen(){
 let dl=$('#mq-build-dialog');if(!dl)return;
 $('#mqb-note').textContent='フォルダーを選ぶと、中の Excel とシートの候補を読みます。';
 dl.showModal();
}
async function mqBuildInspect(){
 let f=$('#mqb-folder').value.trim();if(!f){toast('フォルダーを選んでください');return}
 $('#mqb-note').textContent='フォルダーの中を見ています…';
 let d=await fetch('/api/m-query/folder',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({folder:f})}).then(r=>r.json()).catch(e=>({ok:false,error:e.message}));
 if(!d.ok){$('#mqb-note').textContent=d.error||'読めませんでした';return}
 let sel=$('#mqb-sheet'),cur=sel.value;
 sel.innerHTML='<option value="">各ブックの先頭のシート</option>'+(d.sheets||[]).map(x=>`<option>${E(x)}</option>`).join('');
 if((d.sheets||[]).includes(cur))sel.value=cur;else if(d.sheets&&d.sheets.length)sel.value=d.sheets[0];
 $('#mqb-note').textContent=`Excel ${d.total} 件（${(d.files||[]).slice(0,3).join('・')}${d.total>3?' ほか':''}）。シートは先頭の5ブックから集めました。`;
}
if($('#mqb-pick'))$('#mqb-pick').onclick=async()=>{let p=await browse('folder',$('#mqb-folder').value);if(p){$('#mqb-folder').value=p;mqBuildInspect()}};
if($('#mqb-folder'))$('#mqb-folder').onchange=mqBuildInspect;
if($('#mqb-cancel'))$('#mqb-cancel').onclick=()=>$('#mq-build-dialog').close();
if($('#mqb-close'))$('#mqb-close').onclick=()=>$('#mq-build-dialog').close();
if($('#mqb-ok'))$('#mqb-ok').onclick=async()=>{
 let folder=$('#mqb-folder').value.trim();if(!folder){toast('フォルダーを選んでください');return}
 let d=await fetch('/api/m-query/build',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({folder,sheet:$('#mqb-sheet').value,pattern:$('#mqb-pattern').value.trim(),
  header:$('#mqb-header').checked,file_column:$('#mqb-filecol').checked,subfolders:$('#mqb-sub').checked})}).then(r=>r.json()).catch(e=>({ok:false,error:e.message}));
 if(!d.ok){toast(d.error||'式を作れませんでした');return}
 if(mqEditing.code.trim()&&!confirm('いまの式を、作った式で置き換えますか？'))return;
 $('#mq-build-dialog').close();
 mqEditing.code=d.code;mqSetDirty();mqSel={query:'',step:''};mqView=null;mqSampleKey='';mqPreview();
};
async function mqSave(closing){
 if(!mqEditing)return false;
 if(!mqEditing.name.trim()){mqMsg('名前を入れてください（右の「クエリの設定」）');$('#mqx-name')?.focus();return false}
 let r=await fetch('/api/m-queries',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(mqEditing)}),d=await r.json().catch(()=>({}));
 if(!r.ok||!d.ok){
  mqMsg('保存できませんでした: '+(d.error||r.status),closing?'<button type="button" class="secondary" id="mqe-msg-discard">保存せずに閉じる</button>':'');
  let b=$('#mqe-msg-discard');if(b)b.onclick=()=>mqClose(false);
  return false;
 }
 mqEditing.id=d.query.id;mqSetDirty(false);mqMsg('');
 toast(`「${d.query.name}」を保存しました`+((mqView?.missing||[]).length?'（足りないクエリがあります）':''));
 return true;
}
async function mqDelete(){
 if(!mqEditing)return;
 if(mqEditing.id){
  if(!confirm(`クエリ「${mqEditing.name}」を消しますか？`))return;
  let r=await fetch('/api/m-queries/'+encodeURIComponent(mqEditing.id),{method:'DELETE'}),d=await r.json().catch(()=>({}));
  if(!d.ok){mqMsg(d.error||'消せませんでした');return}
  toast('消しました');
 }
 mqEditing.id='';mqAfterClose=null;mqClose(false);
}
if($('#mq-search'))$('#mq-search').oninput=e=>{mqSearch=e.target.value;mqRenderList()};
const mqNew=()=>({id:'',name:'新しいクエリ',description:'',code:'',output:''});
if($('#mq-add'))$('#mq-add').onclick=()=>mqOpen(mqNew());
if($('#mq-export'))$('#mq-export').onclick=()=>{location.href='/api/m-queries/export'};
if($('#mqe-close'))$('#mqe-close').onclick=()=>mqClose(true);
if($('#mqe-discard'))$('#mqe-discard').onclick=()=>{if(!mqDirty||confirm('変更を保存せずに閉じますか？'))mqClose(false)};
if($('#mqe-adv'))$('#mqe-adv').onclick=()=>mqAdvOpen();
if($('#mqe-build'))$('#mqe-build').onclick=mqBuildOpen;
if($('#mqe-check'))$('#mqe-check').onclick=()=>mqPreview();
/* Esc でも閉じて保存（窓を消すだけにすると、直した式を失う） */
if($('#mq-editor'))$('#mq-editor').addEventListener('cancel',e=>{e.preventDefault();mqClose(true)});
if($('#mq-import'))$('#mq-import').onclick=()=>$('#mq-file')?.click();
if($('#mq-file'))$('#mq-file').onchange=async e=>{
 let f=e.target.files&&e.target.files[0];e.target.value='';if(!f)return;
 let r=await fetch('/api/m-queries/import?filename='+encodeURIComponent(f.name),{method:'POST',body:f}),d=await r.json().catch(()=>({}));
 if(!d.ok){toast(d.error||'取り込めませんでした');return}
 await mqLoad();mqRenderList();
 let name=(d.added||[])[0]||(d.replaced||[])[0];
 toast(`取り込みました（追加 ${(d.added||[]).length}・置き換え ${(d.replaced||[]).length}）`+((d.skipped||[]).length?` / 読めなかったもの ${d.skipped.length}`:''));
 let it=mqCache.find(x=>x.name===name);if(it)mqOpen(it)
};
/* 対象の編集: 入力「Power Query」で、どのクエリの・どれを出すかを選ぶ */
async function fillQueryPicker(selected,out){
 let sel=$('#m-query');if(!sel)return;
 let items=await mqLoad();
 sel.innerHTML='<option value="">選択してください</option>'+items.map(x=>`<option value="${E(x.id)}">${E(x.name)}（クエリ ${(x.queries||[]).length}本）</option>`).join('');
 sel.value=selected||'';
 let cur=items.find(x=>x.id===sel.value),o=$('#m-query-out');
 if(o){let qs=(cur?.queries||[]);o.innerHTML=`<option value="">クエリの既定（${E(cur?(cur.output||cur.main||''):'—')}）</option>`+qs.map(n=>`<option>${E(n)}</option>`).join('');
  o.value=out!==undefined?(qs.includes(out)?out:''):(qs.includes(o.dataset.keep||'')?o.dataset.keep:'')}
 let note=$('#m-query-note'),btn=$('#m-query-open');
 if(btn)btn.textContent=cur?'クエリを開く':'新しく作る';  // 選んでいないときは、開くのではなく作る
 if(note)note.textContent=cur?(cur.description||`${cur.name}: クエリ ${(cur.queries||[]).length}本`)
  :(items.length?'読む場所と整え方は「Power Query」で決めます。上から選ぶか、「新しく作る」で作ってください。':'クエリがまだありません。「新しく作る」で作るか、共通設定の「Power Query」で Excel の .odc・ブックを取り込んでください。');
}
if($('#m-query'))$('#m-query').onchange=()=>{fillQueryPicker($('#m-query').value,'');dirty()};
if($('#m-query-out'))$('#m-query-out').onchange=()=>{$('#m-query-out').dataset.keep=$('#m-query-out').value;dirty()};
/* 対象の編集を開いたまま、その上にエディターを開く。閉じたら（保存したクエリを）選び直す */
if($('#m-query-open'))$('#m-query-open').onclick=async()=>{let id=$('#m-query').value;await mqLoad();
 let it=mqCache.find(x=>x.id===id)||mqNew();
 mqOpen(it,saved=>{if(saved){fillQueryPicker(saved.id,$('#m-query-out')?.value||'');dirty()}})};

/* 後処理（2.6.0）: 取り出した表を、ファイルに出す前に Power Query の式で整える（ピボット・ピボット解除・グループ化など）。
   編集はいつもの Power Query エディターで行う（利用者の指示: 覚える画面を1つに）。後処理は保存したクエリ（取り出した表を「取り出した表」で
   受け取る式）として持ち、ここは入口: 状態・流れ（取り出した表 → クエリのステップ → 出す表）・出す表の下読み・エディターで開く。
   見本は「この PC で前回の実行で取り出した表」（無ければ、後処理を使っていない対象のいまの出力）。 */
let post={enabled:false,mode:'query',steps:[],query_id:'',query_out:''},postView=null,postSeq=0,postTimer=null,postSuggest=null;
const POST_LABEL={unpivot:'ピボット解除',repeat:'繰り返し列の展開',pivot:'ピボット',group:'グループ化',select:'他の列の削除',remove:'列の削除',rename:'名前の変更',sort:'並べ替え',m:'M の式'};
const POST_AGGS=[['sum','合計'],['count','カウント'],['average','平均'],['min','最小'],['max','最大'],['first','最初の値'],['none','集計しない']];
const POST_GROUP_AGGS=[['sum','合計'],['average','平均'],['min','最小'],['max','最大'],['count','行のカウント'],['count_distinct','個別の行のカウント']];
function postActive(p=post){return p.mode==='query'?!!p.query_id:(p.steps||[]).length>0}
function currentPost(){let p={...post,steps:(post.steps||[]).map(x=>structuredClone(x))};p.enabled=postActive(p);return p}
function fillPost(job){
 let p=job.post||{};
 post={enabled:!!p.enabled,mode:p.mode==='steps'&&(p.steps||[]).length?'steps':'query',steps:Array.isArray(p.steps)?structuredClone(p.steps):[],query_id:p.query_id||'',query_out:p.query_out||''};
 postView=null;postSuggest=null;postBadge();postRender();postPreview(true);
}
function postBadge(){let b=$('#etab-post-on');if(b)b.hidden=!postActive()}   // ほかのタブ（抽出期間）と同じく ON だけ
function postChanged(){postBadge();postRender();postPreview(true)}
const postNum=t=>t==='integer'||t==='numeric';
function postSize(x){return x?`${Number(x.rows).toLocaleString()}行 × ${(x.columns||[]).length}列`:'—'}
/* 見本から形を見抜く: 数の列が3本以上横に並んでいれば、それ以外を残して縦にする（ピボット解除）を勧める。
   勧めるのは、当てると確かに形が変わるときだけ（足しても表が変わらない手順は勧めない） */
function postFindSuggest(){
 let inp=(postView||{}).input;if(!inp||postActive())return null;
 let cols=inp.columns||[],types=inp.types||[],nums=cols.filter((c,k)=>postNum(types[k]));
 if(nums.length<3||nums.length===cols.length)return null;
 let month=nums.every(c=>/(月|月度)$|^\d{4}[-/]\d{1,2}$|^\d{1,2}$|^Q\d$|^(第)?\d+(四半期|週)$/.test(String(c)));
 return {keep:cols.filter(c=>!nums.includes(c)),nums,attr:month?'月':'属性',why:month?'月が横に並んでいるようです':'数の列が横に並んでいるようです'};
}
function postBody(){return postActive()?currentPost():{enabled:true,mode:'steps',steps:[]}}   // 後処理が無いときは、取り出した表そのものを見せる
async function postPreview(now){
 clearTimeout(postTimer);
 postTimer=setTimeout(async()=>{
  if(!editing)return;
  let seq=++postSeq,d;
  try{d=await fetch('/api/post/preview',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({job_id:editing.id,post:{...postBody(),enabled:true}})}).then(r=>r.json())}
  catch(e){d={ok:false,error:{message:'下読みに失敗しました: '+e.message}}}
  if(seq!==postSeq)return;
  postView=d;postSuggest=await postFindRepeat(d)||postFindSuggest();
  if(seq!==postSeq)return;
  if(postSuggest){try{let t=await fetch('/api/post/preview',{method:'POST',headers:{'Content-Type':'application/json'},
    body:JSON.stringify({job_id:editing.id,post:{enabled:true,mode:'steps',steps:[postSuggestStep()]}})}).then(r=>r.json());
   if(seq===postSeq&&t.ok)postSuggest.after={rows:t.row_count,columns:(t.columns||[]).map(c=>c.name),dropped:postSuggest.repeat?0:Math.max(0,Number(d.input?.rows||0)*postSuggest.nums.length-t.row_count)}}catch{}}
  if(seq===postSeq)postRender();
 },now?0:260);
}
const postSuggestStep=()=>postSuggest.repeat?postSuggest.repeat.step:({op:'unpivot',mode:'other',columns:postSuggest.keep,attr:postSuggest.attr,value:'値'});
/* 見本の列名に、1回分が2列以上の番号付きの繰り返し（品番1・品名1・品番2…）があれば、ピボット解除より先に「繰り返し列の展開」を勧める（2.7.0） */
async function postFindRepeat(d){
 let inp=(d||{}).input;if(!inp||postActive()||!(inp.columns||[]).length)return null;
 try{let r=await fetch('/api/m-query/repeat',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({columns:inp.columns})}).then(x=>x.json());
  let c=(r.candidates||[]).find(x=>x.width>=2);return c?{repeat:{...c,step:{...c.step,op:'repeat'}}}:null}catch{return null}
}
/* いまの後処理のステップ名（クエリの出すクエリのステップ。最初の「ソース」は取り出した表なので除く） */
function postStepNames(){
 let v=postView||{};
 if(post.mode==='steps')return (post.steps||[]).map(s=>POST_LABEL[s.op]||s.op);
 let q=(v.queries||[]).find(x=>x.name===v.query);return q?q.steps.filter((s,i)=>!(i===0&&/^ソース$|^Source$/.test(s))):[];
}
function postRender(){
 let box=$('#post-pane');if(!box||!editing)return;
 let v=postView||{},inp=v.input,on=postActive();
 let q=mqCache.find(x=>x.id===post.query_id),qName=q?q.name:'';
 let out=v.ok?{rows:v.row_count,columns:(v.columns||[]).map(c=>c.name)}:null;
 let state=on?`<span class="post-state on">後処理あり · ${post.mode==='query'?`クエリ「${E(qName||'？')}」`:`手順 ${post.steps.length}`}</span>`:`<span class="post-state off">後処理なし（取り出した表のまま出す）</span>`;
 let src=`<div class="post-node io"><b>取り出した表</b><small>${inp?postSize(inp):'見本なし'}</small></div>`,mid;
 if(on){let names=postStepNames(),err=v.error&&!v.ok;
  mid=`<div class="post-node wide on${err?' ng':''}"><span class="k"><i>${post.mode==='query'?'Q':'手'}</i><b>${post.mode==='query'?`クエリ「${E(qName||'？')}」`:'手順で組んだ後処理'}</b></span>
   <span class="post-steps">${names.length?names.map(n=>`<em>${E(n)}</em>`).join('<span>→</span>'):'<small>ステップはまだありません（取り出した表のまま）</small>'}</span>${err?'<small class="ng">止まりました（下に理由）</small>':''}</div>`}
 else if(postSuggest?.repeat){let c=postSuggest.repeat;mid=`<div class="post-node next wide"><span class="post-next-t"><b>おすすめ: 繰り返し列の展開（${c.first}〜${c.last}列目の ${c.width}列×${c.count}回を行に）</b><small>番号付きで横に繰り返す列があります。${E(c.step.names.slice(0,4).join('・'))}${c.width>4?` ほか${c.width-4}列`:''} にまとめ、番号の列「${E(c.step.index)}」を足します${postSuggest.after?`（→ ${postSize(postSuggest.after)}）`:''}</small></span><button type="button" class="post-btn pri" id="post-suggest-go">繰り返し列を展開してエディターで開く</button></div>`}
 else if(postSuggest)mid=`<div class="post-node next wide"><span class="post-next-t"><b>おすすめ: ピボット解除（${E(postSuggest.nums[0])}〜${E(postSuggest.nums[postSuggest.nums.length-1])} の${postSuggest.nums.length}列を縦に）</b><small>${E(postSuggest.why)}。${E(postSuggest.keep.join('・'))} は残し「${E(postSuggest.attr)}」「値」の2列に${postSuggest.after?`（→ ${postSize(postSuggest.after)}）`:''}</small>${postSuggest.after?.dropped?`<small><em>空のセル ${postSuggest.after.dropped.toLocaleString()}件は出さない</em></small>`:''}</span><button type="button" class="post-btn pri" id="post-suggest-go">ピボット解除して開く</button></div>`;
 else mid=`<div class="post-node empty wide">後処理はまだありません（下の「Power Query エディターで作る」から始めます）</div>`;
 let outNode=`<div class="post-node out"><b>出す表</b><small>${on?postSize(out):'取り出した表のまま'}</small></div>`;
 let flow=`<div class="post-flow">${src}<span class="post-arr">→</span>${mid}<span class="post-arr">→</span>${outNode}</div>`;
 let outs=q?(q.queries||[]):[];
 // 選べるのは、取り出した表を受け取るクエリ（後処理のクエリ）だけ。ほかの入力用のクエリを選んでも、後処理にはならない
 let usable=mqCache.filter(x=>x.id===post.query_id||String(x.code||'').includes('取り出した表'));
 let acts=`<div class="post-acts"><button type="button" class="post-btn${on||!postSuggest?' pri':''}" id="post-open">${on?'Power Query エディターで開く':'Power Query エディターで作る'}</button>
  ${usable.length?`<label class="post-inl">使うクエリ<select id="post-query" class="post-in"><option value="">${on&&post.mode==='steps'?'（手順で組んだ後処理）':'選んでください'}</option>${usable.map(x=>`<option value="${E(x.id)}"${x.id===post.query_id&&post.mode==='query'?' selected':''}>${E(x.name)}</option>`).join('')}</select></label>`:''}
  ${on&&post.mode==='query'&&outs.length>1?`<label class="post-inl">出すクエリ<select id="post-query-out" class="post-in"><option value="">クエリの既定（${E(q.output||q.main||'')}）</option>${outs.map(n=>`<option${n===post.query_out?' selected':''}>${E(n)}</option>`).join('')}</select></label>`:''}
  <span class="sp"></span>${on?'<button type="button" class="post-btn danger" id="post-off">後処理を外す</button>':''}</div>`;
 let err=v.error&&!v.ok?`<div class="post-msg ng"><b>${E(v.error.step?`ステップ「${v.error.step}」で止まりました`:'式が止まりました')}</b>${E(v.error.message||'')}</div>`:'';
 let cap=on?'出す表（後処理のあと）':'取り出した表（いまはこのまま出します）';
 let tbl=v.no_sample?`<div class="post-nosample"><b>見本がありません</b><span>${E(v.no_sample)}</span><span class="note">見本が無くても、Power Query エディターで式を書いて作れます。</span></div>`:postTable(v);
 let bar=v.ok?`<div class="post-bar"><span>${postSize(out)}${v.row_count>(v.rows||[]).length?` · 先頭 ${(v.rows||[]).length}行を表示`:''}${v.error_cells?` · 誤りのセル ${v.error_cells}か所（出すときは空にします）`:''}</span><span>${inp?`見本: ${inp.source==='sample'?'前回の実行で取り出した表':'いまの出力ファイル'}${inp.value?`（値 ${E(inp.value)}）`:''} ${E((inp.saved_at||'').replace('T',' ').slice(0,16))} · ${Number(inp.rows).toLocaleString()}行`:''}</span></div>`:'';
 box.innerHTML=`<div class="post-head">${state}<span class="note">取り出した表を、ファイルに出す前に Power Query の式で整えます（ピボット・ピボット解除・グループ化など）</span></div>${flow}${acts}<div class="post-card post-grow"><div class="post-cap"><b>${E(cap)}</b></div>${err}<div class="post-tblbox">${tbl}${bar}</div></div>`;
 postBind(box);postFit();
}
function postTable(v){
 if(!v.columns||!v.columns.length)return '<div class="post-tbl"></div>';
 let num=(v.columns||[]).map(c=>c.out!=='text');
 return `<div class="post-tbl"><table><thead><tr>${v.columns.map((c,k)=>`<th class="${num[k]?'n':''}"><em>${E(MQ_TYPE[c.out]||'ABC')}</em>${E(c.name)}</th>`).join('')}</tr></thead><tbody>${(v.rows||[]).map(r=>`<tr>${r.map((x,k)=>x===null?'<td class="nul">null</td>':(x&&typeof x==='object')?`<td class="${x.e?'err':'nest'}">${E(x.e?'Error':x.n)}</td>`:`<td class="${num[k]?'n':''}">${E(x)}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`;
}
function postBind(box){
 let open=()=>postOpen();
 let b=$('#post-open');if(b)b.onclick=open;
 let go=$('#post-suggest-go');if(go)go.onclick=()=>postOpen([postSuggestStep()]);
 let qs=$('#post-query');if(qs)qs.onchange=async()=>{post={...post,mode:'query',query_id:qs.value,query_out:''};if(!qs.value)post.steps=[];dirty();postChanged()};
 let qo=$('#post-query-out');if(qo)qo.onchange=()=>{post.query_out=qo.value;dirty();postPreview(true)};
 let off=$('#post-off');if(off)off.onclick=()=>{post={enabled:false,mode:'query',steps:[],query_id:'',query_out:''};dirty();postChanged();toast('後処理を外しました（クエリは「共通設定 → Power Query」に残っています）')};
}
/* Power Query エディターで開く。まだ後処理が無ければ、取り出した表を「ソース」に受け取るクエリを作ってから開く（steps を渡すと、その手順も足しておく）。
   エディターは、この対象の見本を「取り出した表」に入れて下読みする。閉じたら（保存したクエリを）後処理に選ぶ */
async function postOpen(steps){
 await mqLoad();
 let item=post.mode==='query'?mqCache.find(x=>x.id===post.query_id):null;
 if(!item){
  let name=`${$('#m-name').value.trim()||'対象'}の後処理`;
  try{let r=await fetch('/api/post/to-query',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({steps:steps||(post.mode==='steps'?post.steps:[]),name,job_name:$('#m-name').value.trim()})}),d=await r.json();
   if(!r.ok||!d.ok)return toast(d.error||'後処理のクエリを作れませんでした');
   await mqLoad();item=mqCache.find(x=>x.id===d.query.id)||d.query;
   post={enabled:true,mode:'query',steps:[],query_id:item.id,query_out:''};dirty();postChanged();
  }catch(e){return toast('後処理のクエリを作れませんでした: '+e.message)}
 }
 mqOpen(item,async saved=>{await mqLoad();if(saved){post={...post,mode:'query',query_id:saved.id}}dirty();postChanged()},editing.id);
}
/* 表は、ダイアログの本文の残りの高さいっぱい（下の帯で行×列を示し、下を空けない） */
function postFit(){
 let pane=$('#post-pane'),body=pane?.closest('.modalbody');if(!pane||!body||!pane.offsetParent)return;
 let top=pane.getBoundingClientRect().top-body.getBoundingClientRect().top+body.scrollTop;
 let pad=parseFloat(getComputedStyle(body).paddingBottom)||0;
 pane.style.height=Math.max(380,body.clientHeight-top-pad-2)+'px';
}
window.addEventListener('resize',()=>{if(currentEditorTab()==='post')postFit()});
document.querySelector('.editor-tab[data-etab="post"]')?.addEventListener('click',()=>{postRender();if(!postView)postPreview(true)});
/* 一覧の「入力」欄の下に、後処理を1行で（取り出したあと整えて出すことが、一覧から分かるように） */
function postCellLine(j){
 let p=j.post||{};if(!p.enabled)return '';
 let t=p.mode==='query'?`クエリ「${(mqCache.find(x=>x.id===p.query_id)||{}).name||'？'}」`:(p.steps||[]).map(s=>POST_LABEL[s.op]||s.op).join(' → ');
 return `<div class="subtext post-line"><i class="src-tag src-tag-post">後処理</i>${E(t)}</div>`;
}
/* Power Query エディターの「変換」の札（2.6.0）: Excel のリボンの「変換」と同じく、選んだ列にピボット解除・ピボット列・グループ化などを当て、
   選んでいるクエリの最後にステップを足す（式はバックエンドの /api/m-query/add-step が Power Query と同じ関数・同じステップ名で書く）。
   足す先は最後のステップのあと。途中のステップを見ているときは使えない（後ろのステップの参照が崩れるため。理由は札に出す） */
const MQ_OPS=[
 {k:'unpivot',ic:'⇣',label:'列のピボット解除',need:'cols',menu:[['unpivot-sel','列のピボット解除','選んだ列を「属性」「値」の縦にする（ほかの列は残す）'],['unpivot-other','その他の列のピボット解除','選んだ列を残し、ほかの列を縦にする'],['unpivot-only','選択した列のみをピボット解除','選んだ列だけを縦にする（あとから列が増えても縦にしない）']]},
 {k:'repeat',ic:'⇊',label:'繰り返し列の展開',need:'any',tip:'番号付きで横に繰り返す列（品番1・品名1・品番2…）を、番号を除いた名前の列にまとめ、繰り返しごとの行にします（列名から見つけます。1回分の列を選んでから押すと、その並びで決めます）'},
 {k:'pivot',ic:'⇢',label:'ピボット列',need:'one',tip:'選んだ列の値を見出しにして横に並べ、値の列を集計します'},
 {k:'group',ic:'Σ',label:'グループ化',need:'any',tip:'選んだ列（キー）ごとに行をまとめ、合計・件数などを出します'},
 {k:'select',ic:'▥',label:'他の列の削除',need:'cols',tip:'選んだ列だけを残します'},
 {k:'remove',ic:'✕',label:'列の削除',need:'cols',tip:'選んだ列を消します'},
 {k:'rename',ic:'Aa',label:'名前の変更',need:'one',tip:'選んだ列の名前を変えます'},
 {k:'asc',ic:'↑',label:'昇順',need:'cols',tip:'選んだ列の小さい順に並べ替えます'},
 {k:'desc',ic:'↓',label:'降順',need:'cols',tip:'選んだ列の大きい順に並べ替えます'},
];
function mqAtLast(){let d=mqView||{},q=mqCurQuery();return !!(d.ok&&q&&d.columns&&d.columns.length&&q.steps.indexOf(d.step)===q.steps.length-1)}
function mqRenderRibbon(){
 let box=$('#mqx-ribbon');if(!box)return;
 let d=mqView||{},q=mqCurQuery(),n=mqColSel.length,last=mqAtLast();
 let why=!d.ok||!d.columns||!d.columns.length?'表を返すステップを選ぶと使えます':!last?`最後のステップ（${q?q.steps[q.steps.length-1]:''}）を選ぶと使えます。足すのはいつも最後のあとです`:'';
 let able=o=>!why&&(o.need==='any'||(o.need==='one'?n===1:n>=1));
 let hint=why||(n?`選んだ列: ${mqColSel.slice(0,4).join('・')}${n>4?` ほか${n-4}列`:''}`:'表の見出しを押して列を選びます（Ctrl・Shift で複数）');
 box.innerHTML=`<b class="mqx-rbcap">変換</b>${MQ_OPS.map(o=>`<span class="mqx-rbw"><button type="button" class="mqx-rb" data-op="${o.k}"${able(o)?'':' disabled'} title="${E(o.tip||o.menu[0][2])}${!able(o)&&!why?`（列を${o.need==='one'?'1つ':''}選んでください）`:''}"><i>${o.ic}</i>${E(o.label)}${o.menu?' ▾':''}</button></span>`).join('')}<span class="mqx-rbhint${why?' warn':''}">${E(hint)}</span>`;
 box.querySelectorAll('.mqx-rb').forEach(b=>b.onclick=e=>mqOp(b.dataset.op,b));
}
function mqOp(k,btn){
 let cols=((mqView||{}).columns||[]).map(c=>c.name),sel=mqColSel.slice(),other=cols.filter(c=>!sel.includes(c));
 if(k==='unpivot')return mqMenu(btn,MQ_OPS[0].menu,v=>mqOp(v));
 if(k==='unpivot-sel')return mqAddStep({op:'unpivot',mode:'other',columns:other,attr:'属性',value:'値'});
 if(k==='unpivot-other')return mqAddStep({op:'unpivot',mode:'other',columns:sel,attr:'属性',value:'値'});
 if(k==='unpivot-only')return mqAddStep({op:'unpivot',mode:'selected',columns:sel,attr:'属性',value:'値'});
 if(k==='repeat')return mqRepOpen();
 if(k==='select'||k==='remove')return mqAddStep({op:k,columns:sel});
 if(k==='asc'||k==='desc')return mqAddStep({op:'sort',keys:sel.map(c=>[c,k])});
 if(k==='pivot')return mqOpDialog('ピボット列',`<p class="hint">列「<b>${E(sel[0])}</b>」の値を、新しい列の名前にします（Excel の「ピボット列」と同じ）。</p>
  <label class="mq-op-f">値列<select id="mq-op-value">${other.map(c=>`<option>${E(c)}</option>`).join('')}</select></label>
  <label class="mq-op-f">値の集計関数<select id="mq-op-agg">${POST_AGGS.map(a=>`<option value="${a[0]}">${a[1]}</option>`).join('')}</select></label>`,
  '合計などは、1,200 のような文字も数に直して集計します',()=>({op:'pivot',column:sel[0],value:$('#mq-op-value').value,agg:$('#mq-op-agg').value}),()=>{let nums=((mqView||{}).columns||[]).filter(c=>c.out!=='text'&&c.name!==sel[0]);if(nums.length)$('#mq-op-value').value=nums[nums.length-1].name});
 if(k==='rename')return mqOpDialog('名前の変更',`<label class="mq-op-f">列「${E(sel[0])}」の新しい名前<input id="mq-op-name" value="${E(sel[0])}" maxlength="120"></label>`,'',()=>({op:'rename',pairs:[[sel[0],$('#mq-op-name').value.trim()]]}),()=>{let i=$('#mq-op-name');i.focus();i.select()});
 if(k==='group'){
  let nums=((mqView||{}).columns||[]).filter(c=>c.out!=='text'&&!sel.includes(c.name)).map(c=>c.name);
  let row=(a,i)=>`<div class="mq-op-row" data-i="${i}"><input class="mq-op-gname" value="${E(a.name)}" placeholder="新しい列名"><select class="mq-op-gfunc">${POST_GROUP_AGGS.map(g=>`<option value="${g[0]}"${g[0]===a.func?' selected':''}>${g[1]}</option>`).join('')}</select><select class="mq-op-gcol"${a.func==='count'?' disabled':''}>${cols.map(c=>`<option${c===a.column?' selected':''}>${E(c)}</option>`).join('')}</select><button type="button" class="mq-op-x" aria-label="この集計を消す">×</button></div>`;
  let init=nums.length?[{name:nums[0]+'の合計',func:'sum',column:nums[0]},{name:'件数',func:'count',column:''}]:[{name:'件数',func:'count',column:''}];
  return mqOpDialog('グループ化',`<p class="hint">グループ化に使う列（キー）: <b>${sel.length?E(sel.join('・')):'なし（全体を1行にまとめる）'}</b></p>
   <div class="mq-op-cap"><span>新しい列名</span><span>操作</span><span>列</span><span></span></div><div id="mq-op-rows">${init.map(row).join('')}</div>
   <button type="button" class="secondary" id="mq-op-add">集計の追加</button>`,'',
   ()=>({op:'group',keys:sel,aggs:[...document.querySelectorAll('#mq-op-rows .mq-op-row')].map(r=>({name:r.querySelector('.mq-op-gname').value.trim(),func:r.querySelector('.mq-op-gfunc').value,column:r.querySelector('.mq-op-gfunc').value==='count'?'':r.querySelector('.mq-op-gcol').value}))}),
   ()=>{let bind=()=>{document.querySelectorAll('#mq-op-rows .mq-op-row').forEach(r=>{let f=r.querySelector('.mq-op-gfunc'),c=r.querySelector('.mq-op-gcol'),nm=r.querySelector('.mq-op-gname');
     let auto=()=>{if(nm.dataset.typed)return;nm.value=f.value==='count'?'件数':`${c.value}の${(POST_GROUP_AGGS.find(g=>g[0]===f.value)||['',''])[1]}`};
     f.onchange=()=>{c.disabled=f.value==='count';auto()};c.onchange=auto;nm.oninput=()=>{nm.dataset.typed='1'};r.querySelector('.mq-op-x').onclick=()=>{r.remove()}})};
    bind();$('#mq-op-add').onclick=()=>{$('#mq-op-rows').insertAdjacentHTML('beforeend',row({name:'件数',func:'count',column:''},Date.now()));bind()}});
 }
}
function mqMenu(btn,items,pick){
 document.querySelector('.mqx-menu')?.remove();
 let m=document.createElement('div');m.className='mqx-menu';m.setAttribute('role','menu');
 m.innerHTML=items.map(([v,l,t])=>`<button type="button" role="menuitem" data-v="${v}"><b>${E(l)}</b><small>${E(t)}</small></button>`).join('');
 btn.closest('.mqx-rbw').appendChild(m);
 let close=e=>{if(!m.contains(e.target)&&e.target!==btn){m.remove();document.removeEventListener('mousedown',close,true)}};
 setTimeout(()=>document.addEventListener('mousedown',close,true));
 m.querySelectorAll('button').forEach(b=>b.onclick=()=>{m.remove();document.removeEventListener('mousedown',close,true);pick(b.dataset.v)});
 m.querySelector('button')?.focus();
}
let mqOpDone=null;
function mqOpDialog(title,body,note,build,after){
 $('#mq-op-title').textContent=title;$('#mq-op-body').innerHTML=body;$('#mq-op-note').textContent=note||'';
 mqOpDone=build;$('#mq-op-dialog').showModal();if(after)after();
}
if($('#mq-op-ok'))$('#mq-op-ok').onclick=async()=>{if(!mqOpDone)return;let ok=await mqAddStep(mqOpDone());if(ok){mqOpDone=null;$('#mq-op-dialog').close()}};
['#mq-op-cancel','#mq-op-close'].forEach(s=>{if($(s))$(s).onclick=()=>{mqOpDone=null;$('#mq-op-dialog').close()}});
async function mqAddStep(step){
 if(!mqEditing||mqFxPending())return false;
 let q=mqCurQuery(),d;
 try{d=await fetch('/api/m-query/add-step',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({code:mqEditing.code,name:mqEditing.name||'クエリ1',query:q?q.name:null,step})}).then(r=>r.json())}
 catch(e){d={ok:false,error:e.message}}
 if(!d.ok){let note=$('#mq-op-dialog').open?$('#mq-op-note'):$('#mq-rep-dialog')?.open?$('#mq-rep-note'):null;note?(note.textContent=d.error||'足せませんでした'):mqMsg(d.error||'ステップを足せませんでした');return false}
 mqEditing.code=d.code;mqSel={query:d.query,step:d.step};mqColSel=[];mqSetDirty();mqSampleKey='';mqMsg('');
 await mqPreview();return true;
}
/* 繰り返し列の展開（2.7.0）: 1行に番号付きで繰り返す列（品番1・品名1…品番2…）を、繰り返しごとの行に戻す。
   開くと列名から繰り返しを見つけ（/api/m-query/repeat）、要約と列の帯 → まとめた列（札）→ 展開したあとの見本 を出す。ふつうは「行に展開」だけで済む。
   違うときは「並びで決める」（先頭の列・1回分の列数・回数）と「名前を直す」。名前の重なりは赤い帯と欄で示し、直すまで足さない。
   案の比べ方は tests/ui-proposals/2026-10-repeat.*（3回目の1位 M） */
let mqRep=null,mqRepTimer=null;
const mqRepPost=(u,b)=>fetch(u,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(b)}).then(r=>r.json());
async function mqRepOpen(){
 let cols=((mqView||{}).columns||[]).map(c=>c.name),sel=mqColSel.slice(),d;
 try{d=await mqRepPost('/api/m-query/repeat',{columns:cols})}catch(e){return mqMsg('繰り返しを調べられませんでした: '+e.message)}
 let cands=d.candidates||[];
 // 列を選んでから押したときは、選んだ列を含む候補を使う。無ければ、選んだ列を1回分として並びで決める
 let ci=sel.length?cands.findIndex(c=>sel.every(n=>c.step.groups.some(g=>g.includes(n)))):0;
 mqRep={cols,cands,ci:Math.max(0,ci),mode:cands.length&&ci>=0?'auto':'layout',layout:null,info:null,step:null,edit:false,problems:[],after:null,busy:true,seq:0,rowsIn:(mqView||{}).row_count||0};
 if(mqRep.mode==='layout'){let s=sel.length?cols.indexOf(sel[0])+1:1,w=Math.max(1,sel.length);mqRep.layout={start:s,width:w,count:Math.max(2,Math.floor((cols.length-s+1)/w))}}
 $('#mq-rep-dialog').showModal();
 await mqRepShape();
}
/* 形（どの列が何回目か）を決め直す。名前の直しは、形が変わったら見つけた名前に戻す */
async function mqRepShape(){
 let r=mqRep;if(!r)return;
 r.layoutError='';
 if(r.mode==='auto'&&r.cands.length){r.info=r.cands[r.ci];r.step=structuredClone(r.info.step)}
 else{
  let d;try{d=await mqRepPost('/api/m-query/repeat',{columns:r.cols,layout:r.layout})}catch(e){d={layout_error:e.message}}
  if(r!==mqRep)return;
  r.info=d.layout||null;r.step=d.layout?structuredClone(d.layout.step):null;r.layoutError=d.layout_error||'';
 }
 await mqRepCheck(true);
}
/* 足りないところを確かめ、よければ展開したあとの見本を出す（本物の式を足して下読みする。エディターの式は変えない） */
async function mqRepCheck(now){
 clearTimeout(mqRepTimer);
 let r=mqRep;if(!r)return;
 r.busy=true;mqRepRender();
 mqRepTimer=setTimeout(async()=>{
  let seq=++r.seq;
  if(!r.step){r.problems=[];r.after=null;r.busy=false;return mqRepRender()}
  try{
   let c=await mqRepPost('/api/m-query/repeat',{columns:r.cols,step:r.step});
   if(seq!==r.seq)return;
   r.problems=c.problems||[];r.after=null;
   if(!r.problems.length){
    let q=mqCurQuery(),a=await mqRepPost('/api/m-query/add-step',{code:mqEditing.code,name:mqEditing.name||'クエリ1',query:q?q.name:null,step:{...r.step,op:'repeat'}});
    if(a.ok)r.after=await mqRepPost('/api/m-query/preview',{code:a.code,name:mqEditing.name||'クエリ1',query:a.query,query_id:mqEditing.id||'',sample_job:mqSampleJob||''});
    else r.problems=[a.error||'足せませんでした'];
   }
  }catch(e){r.problems=['確かめられませんでした: '+e.message]}
  if(seq!==r.seq)return;
  r.busy=false;mqRepRender();
 },now?0:250);
}
/* 欄ごとの誤り（赤い枠と、元の列の注記の横の理由）。言葉はバックエンドの repeat_problems と同じ考え */
function mqRepBad(j){
 let st=mqRep.step,n=j<0?st.index:st.names[j],outs=[...st.names,st.index];
 let used=new Set(st.groups.flat().filter(Boolean));
 if(!n)return '名前が空です';
 if(n.startsWith('__'))return '「__」で始まる名前は使えません';
 if(outs.filter(x=>x===n).length>1)return '名前が重なっています';
 if(mqRep.cols.includes(n)&&!used.has(n))return '共通の列と同じ名前です';
 return '';
}
function mqRepStrip(st,info){
 let at=new Map();st.groups.forEach((g,k)=>g.forEach(c=>c&&at.set(c,k)));
 let cols=mqRep.cols,cells=cols.map(c=>at.has(c)?`<span class="r${at.get(c)%2}" title="${E(c)}（${at.get(c)+1}回目）"></span>`:`<span title="${E(c)}（共通）"></span>`).join('');
 let a=info.first-1,b=info.last,L=cols.length,W=st.names.length;
 let mid=info.layout==='block'?st.groups.map((g,k)=>`<span style="flex:${W}">${st.numbers[k]}回目</span>`).join(''):`<span style="flex:${b-a}">繰り返し（列ごとの並び）</span>`;
 return `<div class="mrp-strip">${cells}</div><div class="mrp-strip-l">${a?`<span style="flex:${a}">共通 ${a>1?`1〜${a}`:'1'}列目</span>`:''}${mid}${b<L?`<span style="flex:${L-b}">共通 ${b+1}${L>b+1?`〜${L}`:''}列目</span>`:''}</div>`;
}
/* 展開したあとの見本。元の1行から出た行のまとまりの間（番号が振り直される所）に線を引く */
function mqRepTable(a,st){
 let cols=(a.columns||[]).map(c=>c.name),idx=cols.indexOf(st.index),W=st.names.length;
 // 見るのは「どの共通の行から、何番目の何が出たか」。共通の列は左の3列だけにし、残りは数で言う（窓の幅で右が切れないように）
 let keep=cols.map((c,i)=>i).filter(i=>(i<idx&&i<3)||(i>=idx&&i<=idx+W)),hid=cols.length-keep.length;
 let fit=innerHeight<1000?(mqRep.edit?3:6):(mqRep.edit?6:9);
 return `<div class="mrp-tbl"><table><thead><tr>${keep.map(i=>`<th class="${i===idx?'idx':i>idx?'new':''}">${E(cols[i])}</th>`).join('')}</tr></thead><tbody>${(a.rows||[]).slice(0,fit).map((row,q,rs)=>`<tr class="${q&&idx>=0&&row[idx]<=rs[q-1][idx]?'grp':''}">${keep.map(i=>{let x=row[i];return x===null?'<td class="nul">null</td>':`<td class="${i===idx?'k':''}">${E(x&&typeof x==='object'?(x.e?'Error':x.n):x)}</td>`}).join('')}</tr>`).join('')}</tbody></table></div>${hid?`<small class="mrp-hid">ほかの共通の列 ${hid}列も、どの行にもそのまま写ります（行に展開すると、エディターの表で全部見られます）</small>`:''}`;
}
function mqRepRender(){
 let r=mqRep,b=$('#mq-rep-body');if(!r||!b)return;
 let st=r.step,info=r.info,man=r.mode==='layout',W=st?st.names.length:0,N=st?st.groups.length:0;
 let bad=r.problems.length>0||!!r.layoutError,edit=r.edit||r.problems.length>0;
 let fixWhat=r.layoutError?'先頭の列・列数・回数':st&&[...st.names.keys(),-1].some(j=>mqRepBad(j))?'名前':'設定';
 let sub=man?(st?`並びで決めています（${info.first}列目から）`:'先頭の列・1回分の列数・回数を入れてください'):`${info.first}〜${info.last}列目を、列名から見つけました`;
 let pick=!man&&r.cands.length>1?`<select id="mrp-cand" aria-label="ほかの候補">${r.cands.map((c,i)=>`<option value="${i}"${i===r.ci?' selected':''}>${c.width}列 × ${c.count}回（${c.first}〜${c.last}列目）</option>`).join('')}</select>`:'';
 let seg=`<span class="mrp-seg" role="group" aria-label="繰り返しの決め方"><button type="button" data-m="auto" class="${man?'':'on'}"${r.cands.length?'':' disabled title="列名に番号の付いた繰り返しがありません"'}>列名から見つける</button><button type="button" data-m="layout" class="${man?'on':''}">並びで決める</button></span>`;
 let L=r.layout||{start:info?info.first:1,width:W||1,count:N||2};
 let num=man?`<div class="mrp-num"><label>先頭の列<span class="mrp-unit"><input type="number" min="1" max="${r.cols.length}" data-l="start" value="${L.start}"><em>列目${r.cols[L.start-1]?`（${E(r.cols[L.start-1])}）`:''}</em></span></label><label>1回分の列数<span class="mrp-unit"><input type="number" min="1" data-l="width" value="${L.width}"><em>列</em></span></label><label>回数<span class="mrp-unit"><input type="number" min="1" data-l="count" value="${L.count}"><em>回</em></span></label></div>`:'';
 let box=`<div class="mrp-box${man?' manual':''}"><div class="mrp-top"><span class="mrp-big">${st?`${W}列 × ${N}回`:'—'}</span><small>${E(sub)}</small>${pick}<span class="mrp-sp"></span>${seg}</div>${num}${st&&info?mqRepStrip(st,info):''}</div>`;
 let err=bad?`<div class="mrp-err" role="alert"><i>!</i><span>${E(r.layoutError||r.problems[0])}</span></div>`:'';
 let names='';
 if(st){
  let srcOf=j=>{let g=st.groups.map(x=>x[j]).filter(Boolean);return g.length?`← ${g[0]}${g.length>1?` … ${g[g.length-1]}`:''}`:''};
  let grid=`<div class="mrp-names">${st.names.map((n,j)=>{let why=mqRepBad(j);return `<div class="mrp-nm"><input data-n="${j}" value="${E(n)}" maxlength="120" class="${why?'bad':''}" aria-label="${E(srcOf(j))} のまとめた名前"><small title="${E(srcOf(j))}">${why?`<b>${E(why)}</b>`:E(srcOf(j))}</small></div>`}).join('')}</div>`;
  let ib=mqRepBad(-1);
  let opts=`<div class="mrp-opts"><label>番号の列の名前<input type="text" data-n="-1" value="${E(st.index)}" maxlength="120" class="${ib?'bad':''}"></label>${ib?`<small><b style="color:#a12d1a">${E(ib)}</b></small>`:''}<label><input type="checkbox" id="mrp-drop"${st.drop_empty?' checked':''}>値がすべて空の回は行にしない</label><small>（${N}回分の枠のうち、使っていない回）</small></div>`;
  names=`<div class="mrp-card"><div class="mrp-cap">まとめた列 <small>番号を除いた名前 · 番号の列「${E(st.index)}」 · ${st.drop_empty?'値がすべて空の回は行にしない':'空の回も行にする'}</small><span class="mrp-sp"></span>${edit?'':'<button type="button" class="secondary" id="mrp-edit">名前を直す</button>'}</div>
   ${edit?grid+opts:`<div class="mrp-chips">${st.names.map(n=>`<span title="${E(n)}">${E(n)}</span>`).join('')}</div>`}</div>`;
 }
 let size=r.after&&r.after.ok?`${r.rowsIn.toLocaleString()}行 → ${Number(r.after.row_count).toLocaleString()}行 · ${(r.after.columns||[]).length}列`:'';
 let after=`<div class="mrp-card"><div class="mrp-cap">展開したあと <small>${E(size)}</small></div>${!st?'<div class="mrp-none wait">繰り返しが決まると、ここに展開したあとの表が出ます</div>'
  :r.problems.length?`<div class="mrp-none">${fixWhat==='名前'?'名前が重なっているため、':''}展開したあとの表はまだ出せません（${E(fixWhat)}を直すと出ます）</div>`
  :r.after&&r.after.ok?mqRepTable(r.after,st):r.after&&!r.after.ok?`<div class="mrp-none">${E((r.after.error||{}).message||'下読みできませんでした')}</div>`:'<div class="mrp-none wait">展開したあとの表を作っています…</div>'}</div>`;
 let focus=document.activeElement&&b.contains(document.activeElement)?document.activeElement.dataset:null,caret=focus?document.activeElement.selectionStart:null;
 b.innerHTML=`<div class="mrp">${box}${err}${names}${after}</div>`;
 if(focus&&(focus.n!==undefined||focus.l)){let el=b.querySelector(focus.n!==undefined?`[data-n="${focus.n}"]`:`[data-l="${focus.l}"]`);if(el){el.focus();try{if(caret!==null)el.setSelectionRange(caret,caret)}catch{}}}
 let note=$('#mq-rep-note');
 note.textContent=bad?`${fixWhat}を直すと展開できます`:!st?'':r.busy?'確かめています…':size;
 $('#mq-rep-ok').disabled=!st||bad||r.busy;
}
if($('#mq-rep-body')){
 let b=$('#mq-rep-body');
 b.addEventListener('click',e=>{
  let m=e.target.closest('[data-m]');
  if(m&&!m.disabled&&mqRep&&m.dataset.m!==mqRep.mode){mqRep.mode=m.dataset.m;mqRep.edit=false;if(mqRep.mode==='layout'&&!mqRep.layout){let i=mqRep.info,st=mqRep.step;mqRep.layout=i&&st?{start:i.first,width:st.names.length,count:st.groups.length}:{start:1,width:1,count:2}}mqRepShape()}
  if(e.target.id==='mrp-edit'){mqRep.edit=true;mqRepRender();b.querySelector('[data-n="0"]')?.focus()}
 });
 b.addEventListener('input',e=>{
  let t=e.target,r=mqRep;if(!r)return;
  if(t.dataset.n!==undefined&&r.step){let j=+t.dataset.n;if(j<0)r.step.index=t.value.trim();else r.step.names[j]=t.value.trim();mqRepCheck()}
  else if(t.dataset.l){r.layout={...r.layout,[t.dataset.l]:Math.max(1,parseInt(t.value,10)||1)};clearTimeout(mqRepTimer);mqRepTimer=setTimeout(mqRepShape,300)}
 });
 b.addEventListener('change',e=>{
  let r=mqRep;if(!r)return;
  if(e.target.id==='mrp-drop'&&r.step){r.step.drop_empty=e.target.checked;mqRepCheck(true)}
  if(e.target.id==='mrp-cand'){r.ci=+e.target.value;r.edit=false;mqRepShape()}
 });
 let close=()=>{mqRep=null;clearTimeout(mqRepTimer);$('#mq-rep-dialog').close()};
 ['#mq-rep-cancel','#mq-rep-close'].forEach(s=>{if($(s))$(s).onclick=close});
 $('#mq-rep-ok').onclick=async()=>{let r=mqRep;if(!r||!r.step||r.busy||r.problems.length)return;if(await mqAddStep({...r.step,op:'repeat'}))close()};
}
