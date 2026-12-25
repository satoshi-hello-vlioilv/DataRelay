/* サーバー版を、サーバーの PC の画面から新しい版へ替える・前の版へ戻す画面の案。共通設定の「バージョン情報」の欄に描いて撮る。
   use(案, 場面): 場面は 'new'（ダウンロードのフォルダーに、新しい版の ZIP がある）・'none'（まだ落としていない）・
   'done'（替えたあと）・'fail'（新しい版が動かず、前の版に戻った）。版の番号と題は見本。
   1 回目 = A〜G（A〜E は置き場所と見せ方の違い。F は画面の上の知らせから始める、G は次の起動のとき自動で替え、例外だけ選ばせる） */
window.UPDATE=(()=>{
const I={up:'M12 19V5M6 11l6-6 6 6',back:'M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3',ok:'M5 12.5l4.5 4.5L19 7.5',warn:'M12 4l9 16H3zM12 10v4M12 17v.5',zip:'M6 3h8l4 4v14H6zM14 3v4h4M10 11h4M10 14h4M10 17h4',now:'M3 5h18v11H3zM8 20h8M12 16v4',down:'M12 4v11M7 11l5 5 5-5M5 20h14',clock:'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2'};
const ic=(n,s=22)=>`<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${I[n]}"/></svg>`;
const css=`
.up .changelog{margin-top:0}.up .sv-places li b i{margin-left:9px;font-style:normal}.up .sv-row{margin-top:0}
.up-two{display:grid;grid-template-columns:1fr 1fr;gap:16px;align-items:stretch}.up-card{display:flex;flex-direction:column;padding:18px;border:1px solid #d7e0e5;border-radius:11px}.up-card h3{display:flex;align-items:center;gap:9px;margin:0 0 12px;font-size:15px}.up-card h3 svg{color:#0b6577}.up-card>.sv-row{margin-top:auto;padding-top:14px}.up-card ul.n{margin:8px 0 0;padding-left:18px;font-size:12.5px;line-height:1.7;color:#3c5561}
.up-line{margin:0;padding:0;list-style:none}.up-line>li{position:relative;padding:0 0 14px 44px}.up-line>li:before{content:"";position:absolute;left:14px;top:30px;bottom:-14px;width:2px;background:#d7e0e5}.up-line>li:last-child:before{display:none}.up-line .dot{position:absolute;left:0;top:11px;display:grid;place-items:center;width:30px;height:30px;border-radius:50%;background:#eceff1;color:#6b7f89}.up-line .new .dot{background:#0b6577;color:#fff}.up-line .now .dot{background:#e2f2ea;color:#12694a}
.up-ver{display:flex;align-items:center;gap:14px;min-height:54px;padding:9px 12px 9px 17px;border:1px solid #d7e0e5;border-radius:10px;background:#fff}.up-ver>div{flex:1;min-width:0}.up-ver b{font-size:13.5px}.up-ver small{display:block;margin-top:2px;font-size:12px;color:#566973}.new .up-ver{border-color:#8fc4cf;background:#eff7f8}.now .up-ver{border-color:#b9e0cd}
.up-st{display:grid;grid-template-columns:repeat(3,1fr);gap:12px;margin:0;padding:0;list-style:none}.up-st li{display:flex;flex-direction:column;gap:6px;padding:15px 16px;border:1px solid #d7e0e5;border-radius:11px;font-size:12.5px;color:#566973}.up-st b{display:flex;align-items:center;gap:9px;font-size:13.5px;color:#17232d}.up-st i{display:grid;place-items:center;width:24px;height:24px;border-radius:50%;background:#eceff1;color:#56646c;font-style:normal;font-weight:800;font-size:12.5px}.up-st .y i{background:#e2f2ea;color:#12694a}.up-st .on{border-color:#0b6577;box-shadow:inset 0 0 0 1px #0b6577;background:#eff7f8}.up-st .on i{background:#0b6577;color:#fff}.up-st button{align-self:flex-start;margin-top:auto}
.up-pop{position:fixed;left:104px;top:48px;z-index:60;width:410px;display:grid;gap:9px;padding:15px 16px;border:1px solid #d3dfe4;border-radius:12px;background:#fff;box-shadow:0 18px 44px #17333d3d;font-size:12.5px;line-height:1.6;color:#33505d}.up-pop h3{margin:0;font-size:15px;color:#17384e}.up-pop p{margin:0}.up-pop .r{display:flex;gap:8px;justify-content:flex-end}
.up-sw{width:46px;height:26px;border-radius:13px;background:#0b6577;position:relative;flex:none}.up-sw:after{content:"";position:absolute;right:3px;top:3px;width:20px;height:20px;border-radius:50%;background:#fff}`;
const btn=(t,k='')=>`<button type="button"${k?` class="${k}"`:''}>${t}</button>`;
const NEW='2.257.0',CUR='2.256.0',title={'2.257.0':'カレンダーの予定を、印刷できるようにした','2.256.0':'サーバー版を、画面から新しい版へ替えられるようにした','2.255.0':'サーバー版を、サインインしたときに自動で起動できるようにした','2.254.0':'サーバー版を、社内のほかの PC のブラウザーから開けるようにした'},day={'2.257.0':'12/25 10:42','2.256.0':'12/25 09:12','2.255.0':'12/24 18:02','2.254.0':'12/22 08:55'};
const cur=s=>s==='done'?NEW:CUR,kept=s=>s==='done'?['2.256.0','2.255.0']:['2.255.0','2.254.0'];
const log=s=>`<div class="changelog">${renderChangelog([...(s==='done'?[{version:NEW,title:title[NEW],date:'2026-12-26',notes:['【追加】','カレンダーの月の予定を、A4 横 1 枚に印刷できるようにした。']}]:[]),...versionInfo.changelog.map((e,i)=>({...e,version:[CUR,'2.255.0','2.254.0','2.253.0'][i]||e.version,title:title[[CUR,'2.255.0','2.254.0'][i]]||e.title}))],cur(s))}</div>`;
const top=(t,p)=>`<div class="sv-top"><h2>${t}</h2><p>${p}</p></div>`,part=(t,s='',a='')=>`<div class="sv-part"><h3>${t}</h3><small>${s}</small>${a}</div>`;
const band=(k,i,b,s,go='')=>`<div class="sv-mode ${k}">${ic(i)}<div><b>${b}</b><span>${s}</span></div>${go}</div>`;
const rows=(s,list=kept(s))=>`<ul class="sv-places">${list.map(v=>`<li>${ic('back')}<div><b>${v}<i class="sv-tag">${day[v]} まで使用</i></b><small>${title[v]}</small></div>${btn('この版へ戻す','secondary')}</li>`).join('')}</ul>`;
const node=(k,i,b,s)=>`<li class="${k}"><span>${ic(i,26)}</span><b>${b}</b><small>${s}</small></li>`,line=y=>`<li class="line ${y?'is-on':''}" aria-hidden="true"></li>`;
const STOP='替えるあいだ（1 分ほど）は、ほかの PC からも使えません。終わったら、みなさんログインし直しになります';
const DL='新しい版は、Releases のページから DataRelayServer_v….zip をダウンロードします。ダウンロードのフォルダーにあれば、ここに自動で出ます';
const state=(s,go=btn('新しい版へ替える'),again=btn('もう一度、替える','secondary'))=>s==='new'?band('','up',`新しい版 ${NEW} があります`,`${title[NEW]}<br>${STOP}`,go)
 :s==='none'?band('','down','新しい版は、まだ見つかっていません',DL,btn('ダウンロードのページを開く')+btn('ZIP を選ぶ','secondary'))
 :s==='done'?band('is-ok','ok',`新しい版 ${NEW} に替わりました`,`今日 10:42・${CUR} から。設定はそのまま使えます`)
 :band('is-bad','warn',`新しい版 ${NEW} が動かなかったので、${CUR} に戻しました`,'今日 10:42・いまは、替える前と同じように使えます<br>理由: 起こしてから、答えが返りませんでした',again);
const T='バージョン情報',N=s=>`いまの版は ${cur(s)} です`;
const V={
// 帯で知らせ、戻せる版と更新履歴を下に並べる
A:s=>top(T,N(s))+state(s)+part('前の版へ戻す','うまく動かないときに。設定は、いまのまま使います')+rows(s)+part('更新履歴')+log(s),
// 図で「いまの版 → 新しい版」を見せる
B:s=>top(T,'いま使っている版と、次に使える版')+state(s)+`<ol class="sv-map">${node('','back','戻せる版',kept(s).join('・'))}${line(1)}${node('is-on','now','いまの版',cur(s))}${line(s==='new')}${node(s==='new'?'is-on':s==='fail'?'is-bad':'',s==='fail'?'warn':'zip','新しい版',s==='new'?`${NEW} を取得済み`:s==='fail'?`${NEW} は動きませんでした`:'まだありません')}</ol>`+part('前の版へ戻す','うまく動かないときに')+rows(s)+part('更新履歴')+log(s),
// 1 本の版の列。替える・戻すを、版の行のボタンにまとめる
C:s=>{let r=(k,i,v,tag,sub,a='')=>`<li class="${k}"><span class="dot">${ic(i,17)}</span><div class="up-ver"><div><b>${v}</b> ${tag}<small>${sub}</small></div>${a}</div></li>`;
 return top(T,'上が新しい版です。使う版を選べます')+(s==='done'||s==='fail'?state(s,'','')+'<div style="height:16px"></div>':'')+`<ol class="up-line">${s==='new'||s==='fail'?r('new','up',NEW,`<i class="sv-tag${s==='fail'?' is-stop':''}">${s==='fail'?'動きませんでした':'新しい版'}</i>`,`${title[NEW]}${s==='new'?`<br>${STOP}`:''}`,btn(s==='fail'?'もう一度、替える':'この版へ替える',s==='fail'?'secondary':'')):s==='none'?r('new','down','新しい版は、まだ見つかっていません','',DL,btn('ダウンロードのページを開く')+btn('ZIP を選ぶ','secondary')):''}${r('now','ok',cur(s),'<i class="cl-flag">いまの版</i>',title[cur(s)])}${kept(s).map(v=>r('','back',v,`<i class="sv-tag">${day[v]} まで使用</i>`,title[v],btn('この版へ戻す','secondary'))).join('')}</ol>`+part('更新履歴')+log(s)},
// 左に新しい版、右に前の版
D:s=>top(T,N(s))+(s==='done'||s==='fail'?state(s,'','')+'<div style="height:16px"></div>':'')+`<div class="up-two"><div class="up-card"><h3>${ic('up',20)}新しい版へ替える</h3>${s==='new'||s==='fail'?`<b>${NEW}</b><ul class="n"><li>${title[NEW]}</li></ul><div class="sv-row"><small>${STOP}</small><span class="sp"></span>${btn(s==='fail'?'もう一度、替える':'替える',s==='fail'?'secondary':'')}</div>`:`<p class="sv-note" style="margin:0">${DL}</p><div class="sv-row">${btn('ダウンロードのページを開く')}${btn('ZIP を選ぶ','secondary')}</div>`}</div><div class="up-card"><h3>${ic('back',20)}前の版へ戻す</h3>${rows(s)}</div></div>`+part('更新履歴')+log(s),
// 3 つの手順
E:s=>{let at=s==='new'||s==='fail'?3:1,st=(n,t,p,b)=>`<li class="${n<at?'y':n===at?'on':''}"><b><i>${n<at?ic('ok',14):n}</i>${t}</b>${p}${n===at?b:''}</li>`;
 return top('新しい版へ替える',N(s))+(s==='done'||s==='fail'?state(s,'','')+'<div style="height:16px"></div>':'')+`<ol class="up-st">${st(1,'ダウンロードする','Releases のページから、ZIP を落とします',btn('ダウンロードのページを開く'))}${st(2,'ZIP を選ぶ',at===3?`DataRelayServer_v${NEW}.zip`:'ダウンロードのフォルダーにあれば、自動で選びます',btn('ZIP を選ぶ'))}${st(3,'替える',at===3?`${CUR} → ${NEW}<br>${STOP}`:'1 分ほどで終わります',btn(s==='fail'?'もう一度、替える':'新しい版へ替える'))}</ol>`+part('前の版へ戻す','うまく動かないときに')+rows(s)+part('更新履歴')+log(s)},
// 画面の上の、版の番号のとなりの知らせから
F:s=>top(T,N(s))+(s==='new'?'':state(s))+part('更新履歴','',btn('ほかの ZIP を選ぶ','secondary')+btn('前の版へ戻す','secondary'))+log(s),
// 次の起動のとき、自動で替える
G:s=>top(T,N(s))+(s==='new'?band('','clock',`新しい版 ${NEW} は、次に起動したときに替わります`,`${title[NEW]}<br>動かなければ、自動で ${CUR} に戻ります`,btn('この版は使わない','secondary')+btn('いま替える')):state(s))+`<ul class="sv-places" style="margin-top:14px"><li>${ic('clock')}<div><b>新しい版の ZIP があれば、起動したときに自動で替える</b><small>ダウンロードのフォルダーを見ます。実行中の対象があるあいだは、替えません</small></div><i class="up-sw"></i></li></ul>`+part('前の版へ戻す','戻した版は、自動では替わりません')+rows(s)+part('更新履歴')+log(s),
};
function use(k,s){
 if(!document.getElementById('up-css')){let c=document.createElement('style');c.id='up-css';c.textContent=css;document.head.append(c)}
 document.querySelectorAll('.up-pop,.upd-pill').forEach(x=>x.remove());
 let badge=document.getElementById('version-badge');badge.textContent='ver '+cur(s);
 if(k==='F'&&s==='new'){badge.insertAdjacentHTML('afterend',`<button type="button" class="upd-pill">新しい版</button>`);document.body.insertAdjacentHTML('beforeend',`<div class="up-pop sv"><h3>${CUR} → ${NEW}</h3><p>${title[NEW]}</p><p>${STOP}</p><div class="r">${btn('あとで','secondary')}${btn('新しい版へ替える')}</div></div>`)}
 let p=document.querySelector('.settings-pane[data-cat="version"]');p.classList.add('sv');p.innerHTML='<div class="up">'+V[k](s)+'</div>';p.scrollTop=0;
}
return {use,add:(k,f)=>{V[k]=f},parts:{ic,btn,top,part,band,state,rows,node,line,log,NEW,CUR,title,day,cur,kept,STOP,DL,T,N}};
})();
