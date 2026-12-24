/* 文字の濃さ・主なボタンの色・印のそろえ方の比べ（2.239.0）。画面に読み込んで TONE.use('A') で切り替える。
   色はスタイルの宣言を読み取って置き換える（置き換えの決まりを、そのまま app.css の直しに使うため）。採点は 2026-12-tone.json */
window.TONE=(()=>{
const hex=c=>{const m=c.match(/^rgb\((\d+), (\d+), (\d+)\)$/);return m?m.slice(1).map(Number):null};
const lin=v=>(v/=255)<=.03928?v/12.92:((v+.055)/1.055)**2.4,lum=c=>.2126*lin(c[0])+.7152*lin(c[1])+.0722*lin(c[2]),onWhite=c=>1.05/(lum(c)+.05);
// 暗い地の上で使う文字（濃くすると読めなくなる）
const DARK=/log-line|\.lg-ln|ilog|appbar|\.ctl|rt-text|np-label|preview|rl-text|rule-live|version-hero|vchip|bg-task|md-code|update-badge|jb-sel|toast|splash|boot|pause|waiting|:disabled|\[disabled\]|code|pre\b/;
// 主なボタン・選んだ印に使っている青緑（場所ごとにばらばらに書かれている）
const MAIN=['8,124,152','13,129,145','11,101,119','8,132,154','11,109,134','11,101,112','11,126,143','20,168,159'];
let base=null;
const rules=()=>{const out=[],go=l=>{for(const r of l)r.cssRules&&!r.selectorText?go(r.cssRules):r.style&&out.push(r)};for(const s of document.styleSheets)if((s.href||'').includes('app.css'))go(s.cssRules);return out};
function recolor({sub,main,on}){
 base=base||rules().map(r=>[r,r.style.color,r.style.backgroundColor,r.style.borderColor]);
 for(const [r,c,b,bd] of base){r.style.color=c;if(b)r.style.backgroundColor=b;
  const h=hex(c),sel=r.selectorText;
  if(sub&&h&&!DARK.test(sel)){const q=onWhite(h),sat=Math.max(...h)-Math.min(...h);if(q>1.95&&q<5&&sat<60)r.style.color=sub}
  if(sel==='button'&&main){r.style.background=main;continue}      // 土台のボタン（色を変数で書いている）
  const k=b&&hex(b)?.join();
  if(k&&MAIN.includes(k)){const isOn=/\.on|today|date-tag|alias|badge|\bi$|colgroup|pc-ico/.test(sel);const v=isOn?(on||main):main;if(v){r.style.backgroundColor=v;if(bd&&/11, 101, 119/.test(bd))r.style.borderColor=v}}}
}
const svg=d=>`<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d}</svg>`;
const IC={summary:'<path d="M4 5h7v6H4zM13 5h7v6h-7zM4 13h7v6H4zM13 13h7v6h-7z"/>',conn:'<path d="M9 8V4M15 8V4M7 8h10v4a5 5 0 0 1-10 0zM12 17v4"/>',place:'<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',run:'<path d="M7 5l11 7-11 7z"/>',safe:'<path d="M12 3l8 3v6c0 5-3.5 8-8 9-4.500-1-8-4-8-9V6z"/>',bundle:'<path d="M12 4v11M8 11l4 4 4-4M5 20h14"/>',release:'<path d="M12 20V9M8 13l4-4 4 4M5 4h14"/>',docs:'<path d="M6 3h9l4 4v14H6zM9 12h7M9 16h7"/>',version:'<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8v.1"/>',
 info:'<path d="M4 6h16M4 12h16M4 18h10"/>',入:'<path d="M12 4v11M8 11l4 4 4-4M5 20h14"/>',出:'<path d="M12 16V5M8 9l4-4 4 4M5 20h14"/>'};
function icons(){
 document.querySelectorAll('.settings-badge').forEach(e=>{const k=e.closest('[data-cat]')?.dataset.cat;if(IC[k])e.innerHTML=svg(IC[k])});
 document.querySelectorAll('.sect-badge').forEach(e=>{const t=e.dataset.t||(e.dataset.t=e.textContent.trim());const k={基:'info',入:'入',出:'出'}[t];if(k)e.innerHTML=svg(IC[k])});
}
// どの案にも入れる直し
const COMMON=`.rp-when{vertical-align:baseline!important}.rp-line,.rowprog>div:first-child{align-items:baseline}
.jt.new,.sec-head.new,.grp-chip.new{--st:#45587a;--st-bg:#f1f4fa;--st-line:#d9e1ef;--dot:#8a9cc0}.rp-age.never{color:#45587a}.jobs-table th .th-sub{color:#3f6b7a}`;
function common(){
 JOB_STATE.never.tone='new';render();
 document.querySelectorAll('#jobs-head th.col-state').forEach(e=>{e.childNodes[0]&&(e.childNodes[0].textContent='有効')});
 document.querySelectorAll('.foot-hint b').forEach(e=>{if(e.textContent==='状態')e.textContent='有効'});
 document.querySelectorAll('tr.sec-head').forEach(r=>{if(/未実行/.test(r.textContent)){const s=r.querySelector('svg');if(s)s.innerHTML='<circle cx="12" cy="12" r="8.500" stroke-dasharray="3.200 3.200"/>'}});
}
// 2 回目に、どの案にも入れた直し（1 回目で全案に共通だった指摘）
const FIX2=`.src-pick{grid-template-columns:repeat(3,minmax(0,1fr))!important}.src-btn{padding:8px!important}.settings-nav{margin-top:0!important}#logs.on{padding-top:8px}
.etab-badge{background:#dbe7eb!important;color:#3f5966!important}.editor-tab.on .etab-badge{background:var(--act,#0b6577)!important;color:#fff!important}
.settings-navbtn.on{background:#e6f2f5!important;border-color:#9fcbd3!important;box-shadow:inset 3px 0 0 var(--act,#0b6577)}#log-delete-run{margin-left:18px}`;
const IC2={bundle:'<path d="M4 8h16v12H4zM3 4h18v4H3zM10 12h4"/>',release:'<path d="M3 5h18v11H3zM8 20h8M12 16v4"/>',入:'<path d="M20 4v16M4 12h11M11 8l4 4-4 4"/>',出:'<path d="M4 4v16M9 12h11M16 8l4 4-4 4"/>'};
function common2(){Object.assign(IC,IC2);
 document.querySelectorAll('#log-delete-run').forEach(e=>e.textContent='この記録を消す');
 document.querySelectorAll('small').forEach(e=>{if(/一覧の状態バッジ/.test(e.textContent))e.textContent='ここだけは切り替えた時点で反映されます（一覧の「有効」の札も変わります）'});
}
const LINE='.secondary,.browse-btn,.mini-btn,.lg-band>button.secondary{background:#fff!important;color:#24505f!important;border:1px solid #bfd0d7!important}.secondary:hover{background:#f1f7f9!important}.danger-lite{color:#a4362c!important;border-color:#e6bdb8!important}';
const ICON='.settings-badge,.sect-badge{background:#e8f1f4!important;color:#24606f!important}';
const SMALL='.settings-navtext small,.etab-text small,.src-btn small,[data-src] small,label small,.cl-meta,.ri-note{font-size:11.5px!important;font-weight:400!important}.src-btn small,[data-src] small{font-size:11px!important;letter-spacing:-.02em;white-space:nowrap}.settings-navtext small{font-size:11px!important;letter-spacing:-.02em}';
const P={
0:{},
A:{t:'濃さだけ底上げ: 薄い文字を読める濃さにし、ボタンは今の青に寄せる',c:{sub:'#5b6e78',main:'#087c98'},css:'#run-all{background:#087c98!important}'},
B:{t:'深い青緑 1 色: 主なボタンを新規追加と同じ深い青緑に、控えめなボタンは白地に枠',c:{sub:'#566973',main:'#0b6577',on:'#0b6577'},css:LINE+ICON+'#run-all{background:#fff!important;color:#0b5a6a!important}',icon:1},
C:{t:'明るい青緑 1 色: 全件実行の色味に寄せ、白い字が読める所まで濃くする',c:{sub:'#566973',main:'#0a7d78',on:'#0a7d78'},css:LINE+ICON+'#run-all{background:#0a7d78!important}',icon:1},
D:{t:'紺 1 色: 帯の紺を主なボタンにも使い、色は状態にだけ使う',c:{sub:'#566973',main:'#1b4a63',on:'#1b4a63'},css:LINE+ICON.replace(/#e8f1f4/,'#e9eef3').replace(/#24606f/,'#1b4a63')+'#run-all{background:#fff!important;color:#1b4a63!important}',icon:1},
E:{t:'B に加えて、説明の文字を 11〜11.5px のふつうの太さにする',c:{sub:'#566973',main:'#0b6577',on:'#0b6577'},css:LINE+ICON+SMALL+'#run-all{background:#fff!important;color:#0b5a6a!important}',icon:1},
F:{t:'（方向が違う）説明の文字を減らす: 名前だけを出し、説明は触れた所にだけ出す',c:{sub:'#566973',main:'#0b6577',on:'#0b6577'},css:LINE+ICON+'.settings-navbtn:not(:hover):not(.on) small,.editor-tab:not(.on):not(:hover) small{display:none!important}#run-all{background:#fff!important;color:#0b5a6a!important}',icon:1},
G:{t:'（方向が違う）濃いボタンは 1 画面に 1 つ: いちばんの操作だけを塗り、ほかの主なボタンは淡い地にする',c:{sub:'#566973',main:'#0b6577',on:'#0b6577'},css:LINE+ICON+SMALL+'.tbtn.add,#run-all{background:#dcecf0!important;color:#0b5a6a!important;border-color:#b9d6db!important}.sec-head .tbtn.add{background:#0b6577!important;color:#fff!important;border-color:#0b6577!important}',icon:1},
};
// 2 回目: B・C・D と、良い所を組み合わせた 4 案
const ONE='.tbtn.add{background:#fff!important;color:#0b5a6a!important;border-color:#8fbcc5!important}.sec-head .tbtn.add{background:#0b6577!important;color:#fff!important;border-color:#0b6577!important}',RUNW='#run-all{background:#fff!important;color:#0b5a6a!important}',RUNL='#run-all{background:transparent!important;color:#fff!important;border:1px solid #ffffff8c!important}';
Object.assign(P,{
H:{t:'B の色に、E の読みやすい説明の文字（大きめ・ふつうの太さ）を合わせる',c:P.B.c,css:LINE+ICON+SMALL+RUNW,icon:1},
I:{t:'H に、G の「濃いボタンは 1 画面に 1 つ」を合わせる。新規追加は枠、全件実行は白',c:P.B.c,css:LINE+ICON+SMALL+ONE+RUNW,icon:1},
J:{t:'I からさらに、帯の全件実行も枠だけにして、濃さを「次にすること」だけに使う',c:P.B.c,css:LINE+ICON+SMALL+ONE+RUNL,icon:1},
K:{t:'D の紺を、選んだ印・リンクにも広げ、説明の文字は E にする',c:P.D.c,css:P.D.css+SMALL+'.run-one,.output-link:not(.out-place),.src-btn.on b,.editor-tab.on b,.ss-card a,.ss-go,.modalhead small{color:#1b4a63!important}.src-btn.on{border-color:#1b4a63!important;background:#eef3f7!important}.run-one{border-color:#a9bccb!important}:root{--act:#1b4a63}',icon:1}});
// 3 回目に、どの案にも入れた直し（2 回目で全案に共通だった指摘）。失敗の残り方・ログの帯と直すボタン・「要対応」の数字は、案ではなくアプリの側で直した
const FIX3=`.src-tag{font-size:11px!important}.jobs-table th .th-sub{font-size:11px}.rp-metrics,.rp-metrics em,.rp-when{font-size:11.5px!important}
.lg-run>small,.lg-rt em{font-size:11.5px!important;font-weight:400!important}.lg-rt time{font-size:12px}
.lg-run .pill,#log-run-state,#log-run-jobs .pill,.sn-st{border-radius:5px!important;font-size:11px!important;font-weight:800!important}.rp-flag{font-size:11px!important}
input[type=checkbox],input[type=radio]{accent-color:var(--act,#0b6577)}.settings-navbtn.on .settings-badge{background:#fff!important}`;
const SRC={rne:'Navigator から受け取る',text:'位置か区切りで切る',join:'キーで突き合わせる',mquery:'M の式で整える',folder:'中の物を一覧にする'};
const ETAB={variant:'値ごとに別ファイル',post:'ピボット・集計'};
function common3(){document.querySelectorAll('.editor-tab[data-etab] small').forEach(e=>{const t=ETAB[e.closest('[data-etab]').dataset.etab];if(t)e.textContent=t});document.querySelectorAll('.src-btn[data-src] small').forEach(e=>{const t=SRC[e.parentElement.dataset.src];if(t)e.textContent=t})}
// 共通設定のまとめ: 直すところがあるカードには、開く代わりに直すボタン（先頭だけ塗る）
const GO={conn:'接続を設定する',place:'場所を直す'};
function fixCards(){let n=0;document.querySelectorAll('#ss-cards .ss-card.is-ng').forEach(c=>{const g=c.querySelector('.ss-go');g.textContent=GO[c.dataset.go];g.className='ss-go ss-fix'+(n++?'':' is-main')})}
const CARDS='.ss-card .ss-fix{right:16px;top:50%;bottom:auto;transform:translateY(-50%);padding:7px 14px;border:1px solid #8fbcc5;border-radius:7px;font-size:12.5px;color:#0b5a6a;background:#fff}.ss-card .ss-fix.is-main{background:#0b6577;border-color:#0b6577;color:#fff}.ss-card.is-ng{padding-right:150px}';
const REPORT='.lg-why .tbtn.add{background:#0b6577!important;color:#fff!important;border-color:#0b6577!important}#log-report-open{background:#fff!important;color:#24505f!important;border:1px solid #bfd0d7!important}';
const TODO='.ss-cards{grid-template-columns:1fr!important;gap:8px!important}.ss-card{grid-template-columns:88px 74px 1fr;align-items:center;gap:10px!important;padding:12px 16px!important;box-shadow:none!important}.ss-card.is-ng{padding-right:160px!important;background:#fdf1ef!important}.ss-card small{padding-right:52px;letter-spacing:-.01em}.ss-card .ss-go:not(.ss-fix){top:50%;bottom:auto;transform:translateY(-50%)}';
const MARK='.sn-st.is-ok::before,.pill.is-ok::before{content:"✓ "}.sn-st.is-ng::before,.pill.is-ng::before,.rp-flag.ng::before{content:"! "}.settings-nav .sn-st.is-ok::before{content:none}';
Object.assign(P,{
L:{t:'I に加えて、塗るボタンを全画面で「次にすること」だけにする（ログは直すボタン、共通設定は直すカード。報告用にコピーは枠）',c:P.B.c,css:P.I.css+REPORT+CARDS,icon:1,go:fixCards},
M:{t:'L に加えて、共通設定のまとめを、直す物が上の縦 1 列にする',c:P.B.c,css:P.I.css+REPORT+CARDS+TODO,icon:1,go:fixCards},
N:{t:'L に加えて、状態の札に ✓ と ! の印を付ける（色だけに頼らない）',c:P.B.c,css:P.I.css+REPORT+CARDS+MARK,icon:1,go:fixCards},
O:{t:'M と N を合わせる',c:P.B.c,css:P.I.css+REPORT+CARDS+TODO+MARK,icon:1,go:fixCards}});
function use(k,round){const round2=round>=2,p=P[k];recolor(p.c||{});let s=document.getElementById('tone-css');if(!s){s=document.createElement('style');s.id='tone-css';document.body.append(s)}s.textContent=k==='0'?'':COMMON+(round2?FIX2:'')+(round>=3?FIX3:'')+(p.css||'');if(round2)common2();if(round>=3)common3();p.go?.();if(k!=='0')common();if(p.icon)icons()}
return {P,use};
})();
