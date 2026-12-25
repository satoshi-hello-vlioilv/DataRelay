/* サーバー版で、管理する人が「サーバーの PC にサインインしたとき、自動で起こす」ようにする画面の案。共通設定の右の欄に描いて撮る。
   use(案, 場面): 場面は 'off'（ほかの PC から開けるようにしてあるが、自動で起こすようにはしていない）・'on'（自動で起こす）・
   'stopped'（登録してあるが、Windows の設定で止められている）。PC の名前と番号は見本。
   1 回目 = A〜G（A〜D は置き場所と見せ方の違い。E は画面に出さず通知領域のメニューに置く、F は「いつ使えるか」の表から始める、G は既定で入れて例外だけ見せる） */
window.STARTUP=(()=>{
const I={pc:'M3 5h18v11H3zM8 20h8M12 16v4',many:'M2.5 6h11v8h-11zM6 18h4M8 14v4M16 9h5.5v9H16zM17.5 21h2.5',wall:'M3 5h18v14H3zM3 9.7h18M3 14.3h18M9 5v4.7M15 9.7v4.6M9 14.3V19',power:'M12 3v9M6.5 6.8a8 8 0 1 0 11 0',ok:'M5 12.5l4.5 4.5L19 7.5',warn:'M12 4l9 16H3zM12 10v4M12 17v.5',open:'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 6.8-1',sleep:'M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z',user:'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4.5 20c.6-3.6 3.7-5.5 7.5-5.5s6.9 1.9 7.5 5.5'};
const ic=(n,s=19)=>`<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${I[n]}"/></svg>`;
const css=`
.st>h3{display:flex;align-items:baseline;gap:10px;margin:22px 0 9px;font-size:13.5px;color:#17232d}.st>h3 small{font-size:12px;font-weight:400;color:#566973}
.st-row{display:flex;align-items:center;gap:13px;min-height:56px;margin-top:12px;padding:9px 14px 9px 18px;border:1px solid #d7e0e5;border-radius:11px;background:#fff}.st-row>svg{flex:none;color:#5a7783}.st-row>div{flex:1;min-width:0}.st-row b{display:block;font-size:13.5px}.st-row small{display:block;margin-top:1px;font-size:12px;color:#566973}
.st-row.is-warn{border-color:#e6c98a;background:#fffaf0}.st-row.is-warn>svg{color:#a86a00}.st-row.is-ok>svg{color:#12694a}
.st-sw{width:46px;height:26px;border-radius:13px;background:#c3cfd5;position:relative;flex:none}.st-sw:after{content:"";position:absolute;left:3px;top:3px;width:20px;height:20px;border-radius:50%;background:#fff}.st-sw.on{background:#0b6577}.st-sw.on:after{left:23px}
.st-when{width:100%;border-collapse:collapse;font-size:13px}.st-when th{height:52px;padding:0 14px;text-align:left;font-weight:700;color:#17232d}.st-when td{padding:0 14px}.st-when tr{border-bottom:1px solid #e8eef1}.st-when td:nth-child(2){width:190px}.st-when td:last-child{text-align:right;width:300px}.st-when small{display:block;font-weight:400;font-size:12px;color:#566973}
.st-tag{display:inline-flex;align-items:center;gap:6px;padding:4px 10px;border-radius:99px;background:#e2f2ea;color:#12694a;font-weight:700;font-size:12.5px}.st-tag.no{background:#fdecc8;color:#7a4b00}
.st-menu{position:fixed;right:20px;bottom:44px;z-index:50;width:290px;padding:6px;border:1px solid #cfd8dc;border-radius:8px;background:#f9fafb;box-shadow:0 10px 30px #0d253033;font-size:13px}.st-menu p{display:flex;gap:10px;align-items:center;margin:0;padding:8px 10px;border-radius:5px}.st-menu p:nth-child(2){background:#e9f1f4}.st-menu i{width:16px;display:inline-grid}
.st-bar{position:fixed;left:0;right:0;bottom:0;z-index:50;display:flex;justify-content:flex-end;gap:14px;padding:9px 24px;background:#dfe6ea;font-size:12px;color:#33454e}`;
const btn=(t,k='')=>`<button type="button"${k?` class="${k}"`:''}>${t}</button>`;
const row=(k,i,b,s,a='')=>`<div class="st-row ${k}">${ic(i,20)}<div><b>${b}</b><small>${s}</small></div>${a}</div>`;
const top=(t,p)=>`<div class="sv-top"><h2>${t}</h2><p>${p}</p></div>`;
const band=(k,i,b,s,go='')=>`<div class="sv-mode ${k}">${ic(i,22)}<div><b>${b}</b><span>${s}</span></div>${go}</div>`;
const node=(k,i,b,s)=>`<li class="${k}"><span>${ic(i,26)}</span><b>${b}</b><small>${s}</small></li>`,line=y=>`<li class="line ${y?'is-on':''}" aria-hidden="true"></li>`;
const map=(extra='')=>`<ol class="sv-map">${extra}${node('is-on','pc','サーバーの PC','pc-01')}${line(1)}${node('is-on','wall','Windows の許可','あります')}${line(1)}${node('is-on','many','ほかの PC','開けました')}</ol>`;
const url=`<div class="sv-part"><h3>利用者に伝える URL</h3><small>「利用者」に登録した名前とパスワードで入ります</small></div><div class="sv-url"><div><b>http://pc-01:5031/</b><small>開けない PC では http://192.168.1.20:5031/</small></div>${btn('案内の文をコピー','secondary')}${btn('URL をコピー')}</div>`;
const foot=`<div class="sv-foot"><p class="sv-care">${ic('open',16)}<span><b>通信は、まだ暗号化していません。</b>社内だけで使い、ほかで使っているパスワードは使わないでください。</span></p>${btn('開けないようにする','sv-stop')}</div>`;
const T='ほかの PC から開く',N='社内のほかの PC のブラウザーから、DataRelay を使えるようにします';
const ok=band('is-ok','many','社内のほかの PC から開けます','最後に開かれた: 今日 9:12（192.168.1.34）');
const NOTE='PC を起動し直したあと、Windows にサインインすると使えるようになります';
const V={
// 欄の下に 1 行のスイッチ
A:s=>top(T,N)+ok+map()+url+`<div class="st-row"><i class="st-sw ${s==='off'?'':'on'}"></i><div><b>サインインしたとき、自動で起こす</b><small>${s==='stopped'?'Windows の設定で止められています':NOTE}</small></div></div>`+foot,
// 帯で知らせて、ボタンで済ませる。済んだら 1 行に下げる
B:s=>top(T,N)+ok+map()+(s==='on'?'':row('is-warn','power',s==='off'?'PC を起動し直すと、使えなくなります':'自動の起動が、Windows の設定で止められています',s==='off'?'だれかが、このアプリをもう一度起こすまで、ほかの PC から開けません':'PC を起動し直すと、だれかが起こすまで使えません',btn(s==='off'?'自動で起こすようにする':'もう一度、自動で起こすようにする')))+url+(s==='on'?row('is-ok','power','サインインすると、自動で起きます',NOTE,btn('やめる','secondary')):'')+foot,
// 図の先頭に「起動」を足す
C:s=>top(T,N)+ok+map(node(s==='on'?'is-on':'is-warn','power','PC の起動のあと',s==='on'?'自動で起きます':s==='off'?'手で起こします':'止められています')+line(s==='on'))+`<div class="st-row ${s==='on'?'':'is-warn'}">${ic('power',20)}<div><b>${s==='on'?'サインインすると、自動で起きます':s==='off'?'PC を起動し直したら、手で起こす必要があります':'自動の起動が、Windows の設定で止められています'}</b><small>${s==='on'?NOTE:'自動で起こすようにすると、Windows にサインインするだけで使えるようになります'}</small></div>${s==='on'?btn('やめる','secondary'):btn('自動で起こすようにする')}</div>`+url+foot,
// 左に、起動だけの欄を足す
D:s=>top('起動','サーバーの PC を起動し直したあと、DataRelay をどう始めるか')+(s==='on'?band('is-ok','power','サインインすると、自動で起きます','窓は出さず、画面右下の通知領域だけで始まります',btn('やめる','secondary')):s==='off'?band('is-open','power','いまは、手で起こす必要があります','PC を起動し直したあと、DataRelayServer.exe をダブルクリックするまで、ほかの PC から開けません',btn('自動で起こすようにする')):band('is-open','warn','Windows の設定で止められています','登録はしてありますが、サインインしても起きません',btn('もう一度、自動で起こすようにする')))+`<h3>知っておくこと</h3>${row('','user','サインインが要ります','PC を起動し直しただけでは始まりません。この PC の、いまの利用者でサインインしてください')}${row('','sleep','スリープのあいだは使えません','Windows の「電源」の設定で、スリープしないようにしてください')}`,
// 画面には出さず、通知領域のメニューに置く
E:s=>top(T,N)+ok+map()+url+foot+`<div class="st-menu"><p><i></i>画面を開く</p><p><i>${s==='on'?ic('ok',15):''}</i>サインインしたとき、自動で起こす${s==='stopped'?'（停止中）':''}</p><p><i></i>サーバーを終える</p></div><div class="st-bar"><span>∧</span><span>DataRelay サーバー</span><span>9:12</span></div>`,
// 「いつ使えるか」の表。使えない時だけ、直すボタンを出す
F:s=>top('いつ使えるか','ほかの PC から DataRelay を開ける時と、開けない時')+`<table class="st-when"><tbody>${[
 ['サーバーの PC が動いていて、サインインしている','いまの状態です',1,''],
 ['PC を起動し直して、サインインしたあと',s==='on'?'自動で起きます':s==='off'?'DataRelayServer.exe を、手で起こすまで開けません':'Windows の設定で、自動の起動が止められています',s==='on',s==='on'?btn('自動で起こすのをやめる','secondary'):btn('自動で起こすようにする')],
 ['PC を起動し直して、サインインする前','Windows にサインインすると開けるようになります',0,''],
 ['サーバーの PC が、スリープしている','スリープしない設定にすると開けます',0,btn('Windows の設定を開く','secondary')]].map(([a,b,y,g])=>`<tr><th>${a}<small>${b}</small></th><td><span class="st-tag ${y?'':'no'}">${ic(y?'ok':'warn',14)}${y?'開けます':'開けません'}</span></td><td>${g}</td></tr>`).join('')}</tbody></table>`,
// ほかの PC から開けるようにしたとき、自動の起動も一緒に入れる。画面には帯の 1 文だけ
G:s=>top(T,N)+(s==='on'?band('is-ok','many','社内のほかの PC から開けます','最後に開かれた: 今日 9:12（192.168.1.34）<br>PC を起動し直しても、Windows にサインインすれば自動で起きます',btn('自動で起こすのをやめる','sv-text')):s==='off'?band('is-ok','many','社内のほかの PC から開けます','最後に開かれた: 今日 9:12（192.168.1.34）<br>PC を起動し直したら、手で起こす必要があります',btn('自動で起こすようにする','secondary')):band('is-open','warn','いまは開けますが、PC を起動し直すと使えなくなります','自動の起動が、Windows の設定で止められています',btn('もう一度、自動で起こすようにする')))+map()+url+foot,
};
function use(k,s){
 if(!document.getElementById('st-css')){let c=document.createElement('style');c.id='st-css';c.textContent=css;document.head.append(c)}
 let from=c=>document.querySelector(`.settings-pane[data-cat="${c}"]`),nav=c=>document.querySelector(`.settings-navbtn[data-cat="${c}"]`),own=k==='D'||k==='F',at=own?'startup':'network';
 if(!from('startup')){let p=from('network').cloneNode(false);p.dataset.cat='startup';from('network').after(p);let b=nav('network').cloneNode(true);b.dataset.cat='startup';b.querySelector('path').setAttribute('d',I.power);nav('network').after(b)}
 nav('startup').style.display=own?'':'none';nav('startup').querySelector('b').textContent=k==='F'?'いつ使えるか':'起動';nav('startup').querySelector('small').textContent=k==='F'?'起動・サインイン・スリープ':'サインインしたとき';
 document.querySelectorAll('.settings-pane,.settings-navbtn').forEach(x=>{x.classList.toggle('on',x.dataset.cat===at);if(x.matches('button'))x.setAttribute('aria-selected',String(x.dataset.cat===at))});
 from(at).innerHTML='<div class="st">'+V[k](s)+'</div>';from(at).scrollTop=0;
}
return {use,add:(k,f)=>{V[k]=f},parts:{ic,top,band,row,btn,map,node,line,url,foot,ok,T,N,NOTE}};
})();
