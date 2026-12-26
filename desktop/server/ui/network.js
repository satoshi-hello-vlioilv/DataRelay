/* 共通設定の「ほかの PC から開く」: 社内のほかの PC のブラウザーから使えるようにする（network.rs）。
   上から、いまの状態と次にすること → どこまで届いているかの図 → 使う人に伝える URL の順に並べる。
   開けるまでに要ること（読み書きできる場所を決める・Windows の許可を足す）は、1 つのボタンでまとめて済ませる。
   一覧の画面の上にも、同じ様子から「ほかの PC から開くアドレス」の帯を出す（guideBand）。畳むと、一覧の道具の並びの小さなボタンになる。
   VPN の PC から開けないとき（名前が引けない・番号が通す範囲に無い・VPN の側で止まる）の直し方は、アドレスのすぐ下に畳んで置く。
   PC を起動し直したあとも開けるか（startup.rs）は、図の先頭と、そのすぐ下の 1 行に出す。 */
if(SV.manage)(() => {
'use strict';
const ic=SV.ic;
let pane,now,places,wait;
const load=async p=>{pane=p;await show(async()=>{places=await SV.ask('GET','places');return SV.ask('GET','network')})};
async function show(get,quiet){
 clearTimeout(wait);
 if(!quiet)pane.querySelectorAll('button').forEach(b=>b.disabled=true);
 try{now=await get();draw();SV.flag('network',!!trouble());return true}
 catch(x){
  if(quiet)return again();
  if(!pane.querySelector('.sv-bad'))pane.innerHTML='<p class="sv-bad" role="alert"></p>';
  pane.querySelectorAll('button').forEach(b=>b.disabled=false);pane.querySelector('.sv-bad').textContent=x.message;return false;
 }
}
/* 開けているあいだは、届いたかどうかを見に行く。確かめの途中（.sv-ask）の画面は描き直さない */
function again(){clearTimeout(wait);if(now.open)wait=setTimeout(()=>{if(!pane.isConnected||!pane.offsetParent)return;pane.querySelector('.sv-ask')||document.hidden||pane.querySelector('.sv-vpn[open]')?again():show(()=>SV.ask('GET','network'),true)},4000)}
const base=host=>`http://${host}${now.port===80?'':':'+now.port}/`;
const urls=()=>[now.name,...now.ips].filter(Boolean).map(base);
const time=t=>t.slice(5,16).replace('-','/');
const guide=()=>`DataRelay を、ブラウザーで開けます。\n${urls()[0]}${urls()[1]?`\n（VPN につないだ PC や、開けないときは ${urls()[1]}）`:''}\n\nお渡しした名前とパスワードで、ログインしてください。\n通信は暗号化していません。ほかで使っているパスワードは、使わないでください。`;
const request=()=>`DataRelay のサーバー（${now.name||''}）を、社内のほかの PC から開けるようにしたいです。\nWindows のファイアウォールで、次の受信を許可してください。\n・プロトコル: TCP\n・ポート: ${now.port}\n・相手: 社内のネットワーク（VPN の PC を含みます）`;
/* VPN の側へ頼む文。番号のアドレスでも開けないときは、VPN かプロキシが通していない */
const vpnRequest=()=>`VPN につないだ PC から、社内の DataRelay のサーバー（${[now.name,now.ips[0]].filter(Boolean).join('、')}）をブラウザーで開けるようにしたいです。\n次の 2 つを確かめてください。\n・VPN の PC から ${now.ips[0]||now.name} の TCP ${now.port} 番への通信が通ること\n・ブラウザーのプロキシで、このアドレスを直接つなぐ相手（プロキシの対象外）にすること`;
/* Windows が止めているか。届いていれば、許可の様子によらず、通っている */
const held=()=>now.open&&!now.came&&['needed','public','managed'].includes(now.firewall);
const trouble=()=>now.failed||held();

function band(){
 let need=!now.places,used=places.outside.length,go=(k,t)=>now.here?`<button type="button" data-${k}>${t}</button>`:'',far=now.here||asks()?'':'。切り替えは、サーバーの PC の画面で行ってください';
 if(now.failed)return ['is-bad','warn','開けるようにしてありますが、うまく始められませんでした',`いまは、サーバーの PC からだけ開けます。ほかのプログラムが、同じ番号（ポート ${now.port}）を使っているかもしれません<br>PC を起動し直してから、もう一度押してください`,go('open','もう一度、開けるようにする')];
 if(now.open&&now.came)return ['is-ok','many','社内のほかの PC から開けます',`最後に開かれた: ${time(now.came.at)}（${E(now.came.ip)}）${far}`,''];
 if(now.open&&!held())return ['','many','開けるようにしてあります。ほかの PC で確かめてください','サーバーを起動してから、まだ 1 台からも開かれていません。ほかの PC で下のアドレスを開くと、ここが「開けます」に変わります',''];
 if(now.open)return {
  needed:['is-open','warn','まだ、ほかの PC から開けません','Windows が、ほかの PC からの通信を止めています<br>押すと、Windows が 1 度だけ確かめるので、「はい」を選んでください',go('permit','Windows の許可を足す')],
  public:['is-open','warn','まだ、ほかの PC から開けません','サーバーの PC のネットワークが「パブリック」（外出先用）になっています<br>設定を開き、つながっているネットワークの「プロパティ」で「プライベート ネットワーク」を選ぶと、ここも変わります',go('settings','Windows の設定を開く')],
  managed:['is-open','warn','まだ、1 台からも開かれていません','まず、ほかの PC で下のアドレスを開いてみてください<br>開けなければ、Windows の許可が会社の決まりで止められています。情報システムの担当に、許可を頼んでください',go('request','頼む文をコピー')],
 }[now.firewall];
 let once=now.firewall==='needed'?'<br>押すと、Windows が 1 度だけ確かめるので、「はい」を選んでください':'';
 if(need&&!used)return ['','lock','いまは、サーバーの PC からだけ開けます','先に、対象が読み書きできる場所を決めてください',go('places','読み書きできる場所を決める')];
 return ['','lock','いまは、サーバーの PC からだけ開けます',(need?`読み書きできる場所を、いまの対象が使っている ${used} か所に絞ってから開けます。いまの対象は、そのまま動きます`:'開けるようにすると、社内のほかの PC のブラウザーから使えます')+once,go('open',need?`${used} か所に絞って、開けるようにする`:'開けるようにする')];
}
function map(){
 let stop=held(),on=now.open,came=on&&now.came,node=(k,i,b,s)=>`<li class="${k}"><span>${ic(i,26)}</span><b>${b}</b><small>${s}</small></li>`,line=y=>`<li class="line ${y?'is-on':''}" aria-hidden="true"></li>`;
 let boot=!wakes()?'':node(woken()?'is-on':asks()&&came?'is-warn':'','power','自動で起動',woken()?'します':now.startup.on?'止められています':held()?'このあと決めます':'しません')+line(woken());
 return `<ol class="sv-map">${boot}${node(now.failed?'is-bad':'is-on','pc','サーバーの PC',now.failed?'始められませんでした':E(now.name||''))}${line(on)}${node(stop||on&&now.narrow?'is-warn':came||now.firewall==='ready'?'is-on':'','wall','Windows の許可',{ready:on&&now.narrow?'VPN はまだです':'あります',needed:'まだありません',public:'いまは効きません',managed:'会社の決まりが優先'}[now.firewall]||'分かりません')}${line(came)}${node(came?'is-on':'','many','ほかの PC',came?'開けました':'まだ開かれていません')}</ol>`;
}
/* サインインしたとき、自動で起動するか。図には、開けるようにしたときと、もう登録してあるときに出す。
   すぐ下の 1 行は、いま開けないあいだは出さない（先にそちらを直してもらう）。まだ開かれていないあいだは、目立たせない */
const woken=()=>now.startup.on&&!now.startup.stopped,wakes=()=>now.startup.able&&(now.open||now.startup.on),asks=()=>wakes()&&!woken()&&now.open&&!held();
/* 濃いボタンは 1 つだけ: 止まっていれば帯のボタン → まだ開かれていなければ URL → 自動で起動しないなら、その 1 行 → URL */
const first=()=>held()?'':now.came&&now.here&&asks()?'wake':'url',weight=k=>first()===k?'':' class="secondary"';
function wake(){
 let act=(on,t)=>now.here?`<button type="button"${weight('wake')} data-wake="${on}">${t}</button>`:'',then=now.here?t=>t:()=>'設定は、サーバーの PC の画面で変えられます',kind=now.came?'is-out':'is-soft';
 if(wakes()&&woken())return alone('サーバーの PC にサインインすると、DataRelay が自動で起動します','PC を起動し直しても、サインインすれば、ほかの PC から開けます。サインインするまでと、スリープのあいだは開けません',act('','自動の起動をやめる'),'ok','is-ok');
 if(!asks())return '';
 return now.startup.on?alone('サーバーの PC を起動し直すと、開けなくなります','DataRelay の自動の起動が、Windows の設定（スタートアップ アプリ）で止められています。'+then('解除すると、次にサインインしたときから、自動で起動します'),act('1','止めているのを解除する'),'warn',kind)
 :alone('サーバーの PC を起動し直すと、開けなくなります',then('DataRelay が自動で起動するようにすると、サインインしたあと、また開けるようになります。サインインするまでは開けません'),act('1','自動で起動するようにする'),'power',kind);
}
/* VPN の PC で開けないとき。試す順に 3 段。足した範囲は、ここで外せる */
const wide=r=>r.endsWith('.0/24')?r.slice(0,-4)+' で始まる PC':r.endsWith('.0.0/16')?r.slice(0,-6)+' で始まる PC':r+' の PC';
let vpnOpen=false;
function vpn(ip){
 let here=now.here,list=now.also.map(r=>`<li><span>${E(wide(r))}</span>${here?`<button type="button" class="sv-text" data-drop="${E(r)}">通すのをやめる</button>`:''}</li>`).join('');
 return `<details class="sv-vpn"${vpnOpen?' open':''}><summary>VPN の PC で開けないとき</summary><ol>
 <li><div><b>数字のアドレスで開いてみる</b><small>VPN の PC では、名前のアドレス（${E(urls()[0])}）が使えないことがよくあります</small></div>${ip?`<code>${E(ip)}</code><button type="button" class="secondary" data-vpnurl>コピー</button>`:''}</li>
 <li><div><b>VPN の PC の番号（IP アドレス）を調べる</b><small>番号は、その PC の VPN のソフトの画面に出ています。DataRelay がその PC を通すかが分かります</small></div><form><input name="at" placeholder="例: 133.10.20.30" autocomplete="off" spellcheck="false" aria-label="VPN の PC の番号"><button class="secondary">調べる</button></form><p class="sv-vpn-say" role="status"></p>${list?`<div class="sv-vpn-also"><b>追加で通している PC</b><ul>${list}</ul></div>`:''}</li>
 <li><div><b>それでも開けなければ、会社の VPN の設定で止められていることが多いです</b><small>情報システムの担当に、この文で頼んでください</small></div><button type="button" class="secondary" data-vpnask>頼む文をコピー</button></li></ol></details>`;
}
const alone=(b,s,act='',icon='warn',kind='is-out')=>`<ul class="sv-places"><li class="${kind}">${ic(icon,22)}<div><b>${b}</b><small>${s}</small></div>${act}</li></ul>`;
function draw(){
 let [kind,icon,head,text,go]=band(),[url,other]=urls(),narrow=!now.open&&!now.places&&places.outside;
 let lone=now.people?'':alone('利用者が、まだ登録されていません','ほかの PC から入るには、名前とパスワードが要ります','<button type="button" class="secondary" data-people>利用者を追加する</button>');
 pane.innerHTML=`<div class="sv-top"><h2>ほかの PC から開く</h2><p>社内のほかの PC のブラウザーから、DataRelay を使えるようにします</p></div>
 <div class="sv-mode ${kind}">${ic(icon,22)}<div><b>${head}</b><span>${text}</span>${narrow?.length?`<details class="sv-more"><summary>絞る ${narrow.length} か所を見る</summary><ul>${narrow.map(o=>`<li>${ic('dir',16)}${E(o.path)}</li>`).join('')}</ul></details>`:''}</div>${go}</div><p class="sv-bad" role="alert"></p>
 ${lone}${map()}${wake()}
 ${now.turned_away?alone(`${E(now.turned_away.ip)} からの通信を断りました`,`社内の番号ではないため・${time(now.turned_away.at)}。VPN など、心当たりのある PC なら、通すようにできます${now.here?'':'（サーバーの PC の画面で）'}`,now.here?`<button type="button" class="secondary" data-let>${E(wide(now.turned_away.ip.replace(/\d+$/,'0/24')))} を通す</button>`:''):''}
 ${now.open&&!held()&&now.narrow?alone('Windows の許可に、VPN の PC がまだ入っていません','VPN の PC で開けないときは、広げてください。Windows の確認の画面が 1 回出るので、「はい」を選びます'+(now.here?'':'（サーバーの PC の画面で広げられます）'),now.here?'<button type="button" class="secondary" data-widen>VPN の PC も許可する</button>':''):''}
 ${now.open||url?`<div class="sv-part"><h3>利用者に伝えるアドレス</h3><small>${now.open?'ブラウザー（Edge・Chrome）に入れると開きます。「利用者」に登録した名前とパスワードで入ります':'開けるようにすると、このアドレスで使えます'}</small></div>
 <div class="sv-url${now.open?'':' is-off'}"><div><b>${E(url||'')}</b>${other?`<small>VPN の PC や、開けない PC では <b>${E(other)}</b>${now.open?'<button type="button" class="sv-text" data-other>コピー</button>':''}</small>`:''}</div>${now.open?`<button type="button" class="secondary" data-guide>案内の文をコピー</button><button type="button"${weight('url')} data-url>アドレスをコピー</button>`:''}</div>`:''}${now.open?vpn(now.ips[0]&&base(now.ips[0])):''}
 <div class="sv-foot"><p class="sv-care">${ic('open',16)}<span><b>通信は、まだ暗号化していません。</b>社内だけで使い、ほかで使っているパスワードは使わないでください。</span></p>${now.open&&now.here?'<button type="button" class="sv-stop" data-shut>開けないようにする</button>':''}</div>`;
 let on=(k,f)=>{let b=pane.querySelector(`[data-${k}]`);if(b)b.onclick=()=>f(b)},copy=text=>async b=>{let t=b.textContent;b.textContent=await toClipboard(text())?'コピーしました':'コピーできませんでした';setTimeout(()=>{b.textContent=t},2000)};
 let to=cat=>()=>$(`#settings-nav [data-cat="${cat}"]`).click();
 on('open',()=>open(now.firewall==='needed'));on('permit',()=>open(true));
 on('settings',()=>SV.ask('POST','network-settings').then(again,x=>{pane.querySelector('.sv-bad').textContent=x.message}));
 on('wake',b=>show(()=>SV.ask('PUT','startup',{on:!!b.dataset.wake})));
 on('places',to('places'));on('people',to('people'));
 on('url',copy(()=>url));on('other',copy(()=>other));on('guide',copy(guide));on('request',copy(request));
 on('shut',b=>SV.confirm(b.closest('.sv-foot'),'ほかの PC から開けないようにしますか','ほかの PC で使っている人は、すぐに使えなくなります。実行中の対象と自動実行は、そのまま続きます。','開けないようにする',()=>show(()=>SV.ask('PUT','network',{open:false}))));
 let v=pane.querySelector('.sv-vpn');
 if(v){
  // 入れている途中の番号を、描き直しで消さない（again）
  v.ontoggle=()=>{vpnOpen=v.open};on('vpnurl',copy(()=>base(now.ips[0])));on('vpnask',copy(vpnRequest));
  v.querySelectorAll('[data-drop]').forEach(b=>b.onclick=()=>letIn(b.dataset.drop,false));
  v.querySelector('form').onsubmit=async e=>{e.preventDefault();let say=v.querySelector('.sv-vpn-say'),at=e.target.elements.at.value;
   try{let d=await SV.ask('POST','network-look',{at});
    say.innerHTML=d.passes?`${ic('ok',17)}<b>${E(at.trim())} の PC は通します</b><span>それでも開けなければ、下の 3 へ</span>`:`${ic('warn',17)}<b>${E(at.trim())} の PC は、いまは断ります</b><span>${now.here?'':'サーバーの PC の画面で、通すようにできます'}</span>${now.here?`<button type="button">${E(wide(d.range))} を通す</button>`:''}`;say.className='sv-vpn-say '+(d.passes?'is-ok':'is-warn');
    let b=say.querySelector('button');if(b)b.onclick=()=>letIn(d.range,true)}catch(x){say.className='sv-vpn-say is-warn';say.textContent=x.message}};
 }
 on('let',()=>letIn(now.turned_away.ip,true));on('widen',()=>show(()=>SV.ask('PUT','network',{open:true,firewall:true})));
 again();
}
const letIn=(at,on)=>{vpnOpen=true;return show(()=>SV.ask('PUT','network-range',{at,on}))};
/* 場所を絞る → 許可を足す → 開ける。許可を足せなかったら、足さずに進む道も出す（会社で許可を済ませてある PC がある） */
async function open(permit){
 let done=await show(async()=>{
  if(!now.places)await SV.ask('PUT','places',{folders:places.outside.map(o=>o.path)});
  return SV.ask('PUT','network',{open:true,firewall:permit});
 });
 if(!done&&permit&&!now.open)SV.confirm(pane.querySelector('.sv-bad'),'Windows の許可を足さずに、開けるようにしますか','会社で許可を済ませてある PC なら、このまま使えます。そうでなければ、許可を足すまで、ほかの PC からは開けません。','許可を足さずに進む',()=>open(false));
}
SV.addPane('network','ほかの PC から開く','使えるようにする・アドレス',load,'actions');
// 開けてあるのに届かないときは、ほかの欄を見ているあいだも気づけるようにする
const peek=()=>SV.ask('GET','network').then(j=>{now=j;SV.flag('network',!!trouble());guideBand()}).catch(()=>{});
peek();
/* 一覧の画面の上の帯（サーバーの PC だけ。ほかの PC の人は、もうアドレスを知っている）。
   状態を言い切り、次にすることを 1 つだけ濃いボタンにする。伝え終わったら × で畳め、道具の並びのボタンでまた開く */
const FOLD='svGuideFold';
function guideBand(){
 if(SV.far)return;
 let at=$('#jobs .jobbar'),z=$('#sv-guide'),chip=$('#sv-guide-chip');if(!at)return;
 if(!z){
  z=document.createElement('section');z.id='sv-guide';z.className='sv-guide';z.setAttribute('aria-label','ほかの PC から開く');at.before(z);
  chip=document.createElement('button');chip.type='button';chip.id='sv-guide-chip';chip.className='tbtn sv-chip';chip.title='ほかの PC から開くアドレスを出します';chip.innerHTML=ic('many',16)+'<span>ほかの PC から開く</span>';
  chip.onclick=()=>{delete localStorage[FOLD];peek()};
  $('#jobs .jobbar .jb-sp').after(chip);
  // 開けるようにした・利用者を足したあとで一覧へ戻ると、帯も変わる
  $('.appbar nav [data-p="jobs"]').addEventListener('click',peek);
 }
 let fold=localStorage[FOLD]==='1',[url,other]=urls(),stop=now.failed||held(),need=!now.people;
 z.hidden=fold;chip.hidden=!fold;
 if(fold){chip.lastChild.innerHTML='ほかの PC から開く '+(stop&&now.open?'<small class="is-bad">止まっています</small>':now.open&&!need?`<small>${E(url.replace(/^https?:\/\/|\/$/g,''))}</small>`:'<small>まだ開けません</small>');return}
 let step=(n,t,on,ok)=>`<li class="${ok?'is-done':on?'is-now':''}"><i>${ok?ic('ok',13):n}</i>${t}</li>`,steps=`<ol>${step(1,'開けるようにする',!now.open||stop,now.open&&!stop)}${step(2,'利用者を登録する',now.open&&!stop&&need,!need)}${step(3,'アドレスを伝える',now.open&&!stop&&!need,now.came)}</ol>`;
 let go=(cat,t,sub)=>`<button type="button"${sub?' class="secondary"':''} data-to="${cat}">${t}</button>`,ready=now.open&&!stop&&!need;
 z.className='sv-guide'+(now.open&&stop?' is-warn':'');
 z.innerHTML=`${ic(now.open&&stop?'warn':'many',22)}<div class="sv-guide-main">`+(ready
  ?`<b>ほかの PC では、このアドレスをブラウザーで開きます</b><div class="sv-guide-url"><code>${E(url||'')}</code><button type="button" data-copy="url">アドレスをコピー</button><button type="button" class="secondary" data-copy="guide">案内の文をコピー</button></div><small>「利用者」に登録した名前とパスワードで入ります${other?`・VPN の PC や、開けない PC では <span>${E(other)}</span>`:''}</small>`
  :now.open&&stop?`<b>まだ、ほかの PC から開けません</b><small>${now.failed?`サーバーが、番号（ポート ${now.port}）を使えていません`:now.firewall==='public'?'サーバーの PC のネットワークが「パブリック」（外出先用）になっています':'Windows の許可で止まっています'}</small>`
  :now.open?`<b>あとは、利用者を登録すると、ほかの PC から使えます</b><small>アドレスは <code>${E(url||'')}</code> です。登録した名前とパスワードで入ります</small>`
  :`<b>いまは、この PC からだけ開けます</b><small>開けるようにすると、社内のほかの PC のブラウザーから <code>${E(url||'')}</code> で使えます</small>`)
  +`</div>${ready?'':steps}${ready?'':now.open&&!stop?go('people','利用者を登録する'):go('network',stop?'直し方を見る':'開けるようにする')}<button type="button" class="sv-guide-x" aria-label="この案内を畳む" title="畳みます。下の「ほかの PC から開く」で、また出せます">×</button>`;
 z.querySelector('.sv-guide-x').onclick=()=>{localStorage[FOLD]='1';guideBand()};
 z.querySelectorAll('[data-to]').forEach(b=>b.onclick=()=>{$('.appbar nav [data-p="paths"]').click();$(`#settings-nav [data-cat="${b.dataset.to}"]`).click()});
 z.querySelectorAll('[data-copy]').forEach(b=>b.onclick=async()=>{let t=b.textContent;b.textContent=await toClipboard(b.dataset.copy==='url'?url:guide())?'コピーしました':'コピーできませんでした';setTimeout(()=>{b.textContent=t},2000)});
}
})();
