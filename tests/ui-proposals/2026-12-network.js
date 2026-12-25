/* サーバー版で、管理する人が「ほかの PC から開けるようにする」画面の案。共通設定の右の欄に描いて撮る。
   use(案, 場面): 場面は 'start'（まだ開けていない。利用者は 3 人いるが、読み書きできる場所を決めていない）・
   'open'（開けていて、ほかの PC から届いている）・'stuck'（開けたが、Windows の許可が無く、まだ 1 台も届いていない）。
   PC の名前と番号は見本。1 回目 = A〜G（A〜E は並べ方の違い、F は「利用者」の欄に置く、G は「みんなに渡す案内」から始める） */
window.NET=(()=>{
const I={ok:'M5 12.5l4.5 4.5L19 7.5',warn:'M12 4l9 16H3zM12 10v4M12 17v.5',pc:'M3 5h18v11H3zM8 20h8M12 16v4',many:'M2.5 6h11v8h-11zM6 18h4M8 14v4M16 9h5.5v9H16zM17.5 21h2.5',link:'M9.5 14.5l5-5M8 11l-2.5 2.5a3.5 3.5 0 0 0 5 5L13 16M16 13l2.5-2.5a3.5 3.5 0 0 0-5-5L11 8',dir:'M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z',people:'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM2.5 20c.6-3.6 3-5.5 6.5-5.5s5.9 1.9 6.5 5.5M16 4.5a3.5 3.5 0 0 1 0 6.5M18 15c2 .7 3.2 2.3 3.5 5',wall:'M4 5h16v14H4zM4 9.7h16M4 14.3h16M9 5v4.7M15 9.7v4.6M9 14.3V19',shut:'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3'};
const ic=(n,s=19)=>`<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${I[n]}"/></svg>`;
const URL_='http://pc-01:5031/',IP='http://192.168.1.20:5031/';
const css=`
.nt svg{flex:none}.nt h3{display:flex;align-items:baseline;gap:10px;margin:22px 0 9px;font-size:13.5px;color:#17232d}.nt h3 small{font-size:12px;font-weight:400;color:#566973}
.nt-row{display:flex;align-items:center;gap:13px;min-height:54px;padding:8px 12px 8px 16px;border:1px solid #d7e0e5;border-radius:10px;background:#fff}.nt-row+.nt-row{margin-top:8px}.nt-row>svg{color:#5a7783}.nt-row>div{flex:1;min-width:0}.nt-row b{display:block;font-size:13.5px}.nt-row small{display:block;margin-top:1px;font-size:12px;color:#566973}
.nt-row.is-out{border-color:#e6c98a;background:#fffaf0}.nt-row.is-out>svg{color:#a86a00}.nt-row.is-ok>svg{color:#12694a}
.nt-url{display:flex;align-items:center;gap:14px;padding:18px 20px;border:1px solid #cfdde2;border-radius:12px;background:#fff}.nt-url code{flex:1;font:700 21px/1.3 Consolas,"Meiryo",monospace;color:#0b5a66}.nt-url small{display:block;font:400 12px/1.6 "Yu Gothic UI","Meiryo",sans-serif;color:#566973}
.nt .sv-mode{margin-bottom:18px}.nt .nt-mail+.sv-mode,.nt .nt-foot+.nt-url{margin-top:16px}
.nt .sv-mode.is-ok{background:#e9f6ef;color:#12694a}
.nt-sw{width:46px;height:26px;border-radius:13px;background:#c3cfd5;position:relative;flex:none}.nt-sw:after{content:"";position:absolute;left:3px;top:3px;width:20px;height:20px;border-radius:50%;background:#fff}.nt-sw.on{background:#0b6577}.nt-sw.on:after{left:23px}
.nt-step{display:grid;grid-template-columns:34px 1fr auto;gap:4px 14px;align-items:center;padding:14px 16px;border-left:0}.nt-step+.nt-step{border-top:1px solid #e8eef1}.nt-step i{display:grid;place-items:center;width:30px;height:30px;border-radius:50%;background:#eceff1;color:#56646c;font-style:normal;font-weight:800;font-size:13px}.nt-step.done i{background:#e2f2ea;color:#12694a}.nt-step.now i{background:#0b6577;color:#fff}.nt-step b{font-size:13.5px}.nt-step small{display:block;font-size:12px;font-weight:400;color:#566973}.nt-steps{border:1px solid #d7e0e5;border-radius:12px}
.nt-map{display:grid;grid-template-columns:210px 1fr 170px 1fr 210px;align-items:center;margin:6px 0 20px;padding:26px 24px;border:1px solid #d7e0e5;border-radius:13px}.nt-map .n{display:grid;justify-items:center;gap:7px;text-align:center;font-size:13px}.nt-map .n b{font-size:13.5px}.nt-map .n small{font-size:12px;color:#566973}.nt-map .n span{display:grid;place-items:center;width:64px;height:64px;border-radius:16px;background:#e4eef1;color:#0b5a66}.nt-map .bad span{background:#fdecc8;color:#7a4b00}.nt-map .off span{background:#eceff1;color:#8a99a1}
.nt-map hr{width:100%;border:0;border-top:3px solid #0b6577;margin:0 0 40px}.nt-map hr.no{border-top:3px dashed #c3cfd5}
.nt-tab{width:100%;border-collapse:collapse;font-size:13px}.nt-tab th{width:220px;height:48px;text-align:left;font-weight:700;color:#3c5561}.nt-tab td{height:48px}.nt-tab tr{border-bottom:1px solid #e8eef1}.nt-tab td:last-child{text-align:right}
.nt-mail{padding:18px 20px;border:1px solid #d7e0e5;border-radius:12px;background:#fbfcfd;font-size:13.5px;line-height:1.9;white-space:pre-line}
.nt-foot{display:flex;align-items:center;gap:10px;margin-top:16px}.nt-foot p{flex:1;margin:0;font-size:12.5px;color:#566973}`;
const top=(t,p,b='')=>`<div class="sv-top"><h2>${t}</h2><p>${p}</p>${b}</div>`;
const band=(k,i,b,s,go='')=>`<div class="sv-mode ${k}">${ic(i,22)}<div><b>${b}</b><span>${s}</span></div>${go}</div>`;
const row=(k,i,b,s,a='')=>`<div class="nt-row ${k}">${ic(i)}<div><b>${b}</b><small>${s}</small></div>${a}</div>`;
const btn=(t,k='')=>`<button type="button"${k?` class="${k}"`:''}>${t}</button>`;
const url=(b=btn('URL をコピー'))=>`<div class="nt-url"><code>${URL_}<small>開けない PC では ${IP}</small></code>${b}</div>`;
const T='ほかの PC から開く',N='社内のほかの PC のブラウザーから、この一覧を使えるようにします';
const close=btn('開けないようにする','sv-stop'),came='最後に届いた: 今日 9:12（192.168.1.34）';
const warnNet='通信はまだ暗号化していません。ほかで使っているパスワードは、使わないでください';
const V={
A:s=>top(T,N)+`<div class="nt-row"><i class="nt-sw ${s==='start'?'':'on'}"></i><div><b>ほかの PC から開けるようにする</b><small>${s==='start'?'オフ・このサーバーの中からだけ開けます':'オン・社内のほかの PC から開けます'}</small></div></div>
 <h3>設定</h3>${row('','link','URL',URL_,btn('コピー','secondary'))}${row('','wall','ポート','5031',btn('変える','secondary'))}${row('','dir','読み書きできる場所',s==='start'?'まだ決めていません':'3 か所',btn('開く','secondary'))}${s==='stuck'?row('is-out','warn','Windows の許可','登録されていません',btn('許可する')):row('','wall','Windows の許可',s==='start'?'オンにすると聞かれます':'登録済み')}`,
B:s=>{let st=(n,k,b,x,a='')=>`<div class="nt-step ${k}"><i>${k==='done'?ic('ok',16):n}</i><b>${b}<small>${x}</small></b>${a}</div>`;return top(T,N)+`<div class="nt-steps">${st(1,s==='start'?'now':'done','読み書きできる場所を決める',s==='start'?'いまは、どこでも読み書きできます':'3 か所に絞っています',s==='start'?btn('いま使っている 4 か所に絞る'):'')}${st(2,'done','使う人を登録する','3 人が登録済み')}${st(3,s==='start'?'':s==='stuck'?'now':'done','Windows の許可を足す',s==='open'?'登録済み':'Windows が 1 度だけ確かめます',s==='stuck'?btn('許可を足す'):'')}${st(4,s==='open'?'done':'','ほかの PC で開く',s==='open'?came:'下の URL を、使う人に伝えます')}</div>${s==='start'?'':`<h3>使う人に伝える URL</h3>${url()}<div class="nt-foot"><p>${warnNet}</p>${close}</div>`}`},
C:s=>top(T,N)+(s==='start'?band('','shut','いまは、このサーバーの中からだけ開けます','開けるようにすると、社内のほかの PC から、登録した 3 人が使えます','<button type="button" disabled>開けるようにする</button>')+`<h3>先に済ませること<small>1 つ</small></h3>${row('is-out','warn','読み書きできる場所を決める','いまの対象が使っている 4 か所に絞ります。いまの対象は、そのまま動きます',btn('4 か所に絞る'))}
 <h3>そろっている物</h3>${row('is-ok','ok','使う人','3 人が登録済み')}`
 :s==='open'?band('is-ok','many','社内のほかの PC から開けます',came,close)+`<h3>使う人に伝える URL<small>登録した名前とパスワードで入ります</small></h3>${url()}<p class="sv-note">${warnNet}</p>`
 :band('is-open','warn','開けるようにしましたが、まだ 1 台も届いていません','Windows が、ほかの PC からの通信を止めています',btn('Windows の許可を足す'))+`<h3>使う人に伝える URL<small>登録した名前とパスワードで入ります</small></h3>${url(btn('URL をコピー','secondary'))}<div class="nt-foot"><p>${warnNet}</p>${close}</div>`),
D:s=>top(T,N,s==='start'?'':close)+`<div class="nt-map"><div class="n"><span>${ic('pc',32)}</span><b>この PC</b><small>pc-01・動いています</small></div><hr class="${s==='start'?'no':''}"><div class="n ${s==='start'?'off':s==='stuck'?'bad':''}"><span>${ic('wall',32)}</span><b>Windows の許可</b><small>${s==='start'?'まだ':s==='stuck'?'ここで止まっています':'通します'}</small></div><hr class="${s==='open'?'':'no'}"><div class="n ${s==='open'?'':'off'}"><span>${ic('many',32)}</span><b>ほかの PC</b><small>${s==='open'?'今日 9:12 に届きました':'まだ届いていません'}</small></div></div>
 ${s==='start'?`<div class="nt-foot"><p>先に「読み書きできる場所」を決めてください（いまは、どこでも読み書きできます）</p>${btn('4 か所に絞って、開けるようにする')}</div>`:s==='stuck'?`<div class="nt-foot"><p>Windows が 1 度だけ確かめます。「はい」を押してください</p>${btn('Windows の許可を足す')}</div>${url(btn('コピー','secondary'))}`:url()}`,
E:s=>top(T,N,s==='start'?btn('開けるようにする'):close)+`<table class="nt-tab"><tbody>${[['いまの様子',s==='start'?'このサーバーの中だけ':'社内のほかの PC から開けます',''],['URL',s==='start'?'—':URL_,s==='start'?'':btn('コピー','secondary')],['番号で開く URL',s==='start'?'—':IP,s==='start'?'':btn('コピー','secondary')],['Windows の許可',s==='open'?'登録済み':'<b style="color:#a86a00">まだありません</b>',s==='stuck'?btn('許可する','secondary'):''],['読み書きできる場所',s==='start'?'<b style="color:#a86a00">まだ決めていません</b>':'3 か所',btn('決める','secondary')],['使う人','3 人',btn('見る','secondary')],['最後に届いた通信',s==='open'?'今日 9:12（192.168.1.34）':'まだありません',''],['暗号化','していません','']].map(r=>`<tr><th>${r[0]}</th><td>${r[1]}</td><td>${r[2]}</td></tr>`).join('')}</tbody></table>`,
F:s=>top('利用者','利用中 3 人。行を押すと、変更・停止・パスワードの付け直しができます',btn('＋ 利用者を追加','secondary'))+(s==='start'?band('is-open','shut','登録した人は、まだほかの PC から開けません','先に「読み書きできる場所」を決めると、開けるようにできます',btn('場所を決める')):s==='open'?band('is-ok','many',`ほかの PC から開けます・${URL_}`,came,btn('URL をコピー')+' '+close):band('is-open','warn',`Windows が止めています・${URL_}`,'許可を足すと、ほかの PC から開けます',btn('Windows の許可を足す')))+`<table class="sv-table"><thead><tr><th>名前</th><th>できること</th><th>最後のログイン</th><th></th></tr></thead><tbody>${[['青木','管理する人'],['石川','編集する人'],['上田','見る人']].map(([n,r],i)=>`<tr><td><div class="sv-name"><span class="sv-av">${n[0]}</span><span>${n}</span></div></td><td>${r}</td><td><small>${s==='open'&&i<2?'2026/12/25 09:12':'まだ'}</small></td><td>›</td></tr>`).join('')}</tbody></table>`,
G:s=>top(T,'使う人に、下の案内を渡すと使えます')+`<div class="nt-mail">DataRelay を、ブラウザーで開けます。
${s==='start'?'<span style="color:#8a99a1">（開けるようにすると、ここに URL が入ります）</span>':`<b>${URL_}</b>`}
お渡しした名前とパスワードで、ログインしてください。
${warnNet}。</div>`+(s==='start'?`<div class="nt-foot"><p>押すと、読み書きできる場所を、いま使っている 4 か所に絞り、Windows の許可を足して、開けるようにします</p>${btn('開けるようにする')}</div>`:s==='open'?`<div class="nt-foot"><p>${came}</p>${close}${btn('案内をコピー')}</div>`:`${band('is-open','warn','まだ 1 台も届いていません','Windows が、ほかの PC からの通信を止めています',btn('Windows の許可を足す'))}<div class="nt-foot"><p></p>${close}${btn('案内をコピー','secondary')}</div>`),
};
function use(k,s){
 if(!document.getElementById('nt-css')){let c=document.createElement('style');c.id='nt-css';c.textContent=css;document.head.append(c)}
 let from=c=>document.querySelector(`.settings-pane[data-cat="${c}"]`),nav=c=>document.querySelector(`.settings-navbtn[data-cat="${c}"]`),at=k==='F'?'people':'network';
 if(!from('network')){let p=from('people').cloneNode(false);p.dataset.cat='network';from('people').after(p);let b=nav('people').cloneNode(true);b.dataset.cat='network';b.querySelector('b').textContent=T;b.querySelector('small').textContent='社内のほかの PC・URL';b.querySelector('path').setAttribute('d',I.many);nav('people').after(b)}
 nav('network').hidden=k==='F';nav('network').style.display=k==='F'?'none':'';
 document.querySelectorAll('.settings-pane,.settings-navbtn').forEach(x=>{x.classList.toggle('on',x.dataset.cat===at);if(x.matches('button'))x.setAttribute('aria-selected',String(x.dataset.cat===at))});
 from(at).innerHTML='<div class="nt">'+V[k](s)+'</div>';from(at).scrollTop=0;
}
return {use,add:(k,f)=>{V[k]=f},parts:{ic,top,band,row,btn,url,close,came,warnNet,T,N}};
})();
