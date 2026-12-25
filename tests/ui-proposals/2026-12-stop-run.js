/* 実行を止める操作と、いつもより長い問い合わせの知らせ方の案（2.250.0）。
   一覧（list）と進捗の窓（dialog）の上に、部品を足して撮る。use(案, 場面)。
   見本: 7 件のうち 3 件が実行中（「生産実績（12か月）」は、前回 2 分 45 秒の物が 12 分）・2 件が順番待ち・2 件が完了。
   1 回目 = A〜G（A〜E は置き場所と出し方の違い、F・G は解き方の違い） */
window.STOP=(()=>{
const css=`
.st-ic{width:12px;height:12px;flex:none;fill:currentColor}
.st-b{display:inline-flex;align-items:center;justify-content:center;gap:6px;height:30px;min-height:0;padding:0 12px;border:1px solid #e2b4ae;border-radius:8px;background:#fff;color:#a4463d;font-size:12px;font-weight:700;white-space:nowrap}
.st-b.fill{background:#a4463d;border-color:#a4463d;color:#fff}.st-b.lg{height:36px;padding:0 16px;font-size:13px}.st-b.sq{width:28px;height:28px;padding:0}
.rowprogress.is-slow .rp-state,.pline.is-slow header span{background:#fbe9c9!important;color:#84500a!important}.rowprogress.is-slow .rp-bar,.pline.is-slow .lane-progress i{background:#d99a2b!important}
.rowprogress.is-slow .rp-detail,.rowprogress.is-slow .rp-elapsed,.pline.is-slow footer small,.pline.is-slow footer time{color:#84500a!important;font-weight:700}
.fixed-lanes .pline.is-slow{border-left-color:#d99a2b!important;background:#fffaf0!important}
.st-card{position:fixed;z-index:70;right:18px;bottom:46px;width:430px;background:#fff;border:1px solid #ecd9b3;border-left:5px solid #d99a2b;border-radius:12px;box-shadow:0 18px 50px #0d253045;padding:15px 18px;color:#17232d}
.st-card b{display:block;font-size:14.5px;margin-bottom:4px}.st-card p{margin:0 0 12px;font-size:12.5px;line-height:1.6;color:#4d626c}.st-row{display:flex;gap:8px;justify-content:flex-end;align-items:center}
.st-draw{position:fixed;z-index:70;top:46px;right:0;bottom:30px;width:440px;background:#fff;border-left:1px solid #cfdde3;box-shadow:-18px 0 50px #0d253030;display:flex;flex-direction:column;color:#17232d}
.st-draw h3{margin:0;padding:18px 20px 12px;font-size:17px;display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid #e3ebef}.st-draw .in{flex:1;overflow:auto;padding:6px 12px}
.st-it{display:grid;grid-template-columns:1fr auto;gap:4px 12px;padding:12px 8px;border-bottom:1px solid #edf2f4;align-items:center}.st-it b{font-size:13.5px}.st-it small{font-size:12px;color:#566973}.st-it.slow small{color:#84500a;font-weight:700}.st-it .st-b{grid-row:1/3;grid-column:2}
.st-pop{position:fixed;z-index:70;background:#fff;border:1px solid #cfdde3;border-radius:11px;box-shadow:0 18px 50px #0d253045;padding:6px;min-width:250px;color:#17232d;font-size:13px}.st-pop div{padding:9px 12px;border-radius:7px}.st-pop .h{font-weight:800;font-size:12px;color:#566973;border-bottom:1px solid #edf2f4;border-radius:0}.st-pop .d{color:#a4463d;font-weight:700}.st-pop .hot{background:#fdf1ef}`;
const sq='<svg class="st-ic" viewBox="0 0 24 24"><rect x="5" y="5" width="14" height="14" rx="2.5"/></svg>';
const $=(s,p=document)=>p.querySelector(s),$$=(s,p=document)=>[...p.querySelectorAll(s)],row=id=>$(`#jobs-body tr[data-id="${id}"]`),RUN=['j3','j4','j5'],WAIT=['j6','j7'];
const btn=(t='止める',c='')=>`<button class="st-b ${c}">${sq}${t}</button>`;
const add=(c,h,p=document.body)=>{let e=document.createElement('div');e.className=c;e.innerHTML=h;p.append(e);return e};
const freeze=()=>{window.paintRowProgress=()=>{};window.updateProgress=()=>{};window.loadCommandQueue=()=>{}};
// いつもより長いことの見せ方（行と札）
const slowRow=(txt='いつもより長い',detail='サーバーの返事を待っています・前回は 2分45秒')=>{let r=row('j3').querySelector('.rowprogress');r.classList.add('is-slow');$('.rp-state',r).textContent=txt;$('.rp-elapsed',r).textContent='12分04秒';$('.rp-detail',r).textContent=detail};
const slowLane=(txt='いつもより長い',detail='サーバーの返事を待っています・前回は 2分45秒')=>{let l=$$('.pline')[0];l.classList.add('is-slow');$('header span',l).textContent=txt;$('footer small',l).textContent=detail;$('footer time',l).textContent='12分04秒'};
const usual=()=>{[['j4','1,820件を受信・前回は 1分15秒'],['j5','サーバーの返事を待っています・前回は 1分32秒']].forEach(([k,t])=>$('.rp-detail',row(k)).textContent=t);['52秒','38秒'].forEach((t,i)=>{$('.rp-elapsed',row(['j4','j5'][i])).textContent=t;let l=$$('.pline')[i+1];if(l)$('footer time',l).textContent=t});['j3'].forEach(k=>$('.rp-elapsed',row(k)).textContent='12分04秒');let l0=$$('.pline')[0];if(l0)$('footer time',l0).textContent='12分04秒';
 [[1,'1,820件を受信・前回は 1分15秒'],[2,'サーバーの返事を待っています・前回は 1分32秒']].forEach(([i,t])=>{let l=$$('.pline')[i];if(l)$('footer small',l).textContent=t})};
const swapRun=(ids,html)=>ids.forEach(k=>{let b=$('.run-one',row(k));b.outerHTML=html});
const queueAll=(h=btn('すべて止める'))=>{let b=[...document.querySelectorAll('button')].find(x=>x.textContent.trim()==='一覧'&&x.offsetParent);b&&b.insertAdjacentHTML('beforebegin',h)};
const footAll=(h=btn('すべて止める','lg'))=>$('#p-background').insertAdjacentHTML('beforebegin',h);
const laneFoot=(f)=>$$('.pline.is-running').forEach((l,i)=>f(l,i));
const oneBar=()=>{$('#progress-dialog .overall').style.display='none'};
const at=(e,r,x,y)=>{e.style.left=r.left+x+'px';e.style.top=r.top+y+'px'};
const D={
// A 「実行」の場所が、動いている間だけ「止める」になる（グループの見出しと同じ決まり）。窓は札ごと＋足元に「すべて止める」
A(s){slowRow();usual();slowLane();swapRun([...RUN,...WAIT],btn());queueAll();
 if(s==='dialog'){oneBar();laneFoot(l=>$('header',l).insertAdjacentHTML('beforeend',`<button class="st-b" style="height:26px;margin-left:auto;order:3">${sq}止める</button>`));$('#queue-summary').style.marginBottom='12px';laneFoot(l=>$('header',l).style.justifyContent='flex-start');footAll()}},
// B 進み具合の欄の中に、小さな ■ だけを置く
B(s){usual();RUN.concat(WAIT).forEach(k=>{let c=row(k).querySelector('.rowprogress'),t=c.parentElement;t.style.position='relative';c.style.marginRight='36px';t.insertAdjacentHTML('beforeend',`<button class="st-b sq" style="position:absolute;right:8px;top:50%;transform:translateY(-50%)" title="止める">${sq}</button>`)});
 let r=row('j3').querySelector('.rp-elapsed');r.style.color='#b0402f';r.style.fontWeight='800';
 if(s==='dialog')laneFoot(l=>$('footer',l).insertAdjacentHTML('beforeend',`<button class="st-b sq" style="width:24px;height:24px">${sq}</button>`))},
// C 止めるのは全体だけ。実行キューの帯と窓の足元に大きく出す
C(s){usual();queueAll(btn('実行を止める','fill'));slowRow('問い合わせ実行','サーバーへ問い合わせ中（前回は 2分45秒）');if(s==='dialog')footAll(btn('実行を止める','lg fill'))},
// D ふだんは出さず、触れた行の右クリック・窓の札を押したときに出す
D(s){usual();slowRow();let r=row('j3').getBoundingClientRect();if(s==='list'){let p=add('st-pop',`<div class="h">生産実績（12か月）</div><div>進み具合を開く</div><div class="d hot">この対象を止める</div><div class="d">いまの実行をすべて止める</div>`);at(p,r,1040,40)}
 else{slowLane();let l=$$('.pline')[0].getBoundingClientRect(),p=add('st-pop',`<div class="h">生産実績（12か月）</div><div class="d hot">この対象を止める</div><div class="d">いまの実行をすべて止める</div>`,$('#progress-dialog'));p.style.position='fixed';at(p,l,150,70)}},
// E 長いときだけ、その行・札の中に理由と「止める」「待つ」を出す
E(s){usual();slowRow('前回の 4 倍かかっています','サーバーから返事がありません。止めて流し直すと進むことがあります');let r=row('j3').querySelector('.rp-detail');r.style.whiteSpace='normal';r.insertAdjacentHTML('afterend',`<div class="st-row" style="justify-content:flex-start;margin:6px 0 3px">${btn('止める')}<button class="st-b" style="border-color:#c9d6dc;color:#37505b">このまま待つ</button></div>`);
 if(s==='dialog'){slowLane('前回の 4 倍','返事がありません');$$('.pline')[0].insertAdjacentHTML('beforeend',`<div style="display:flex;gap:8px;background:none;height:auto;overflow:visible">${btn('止める')}<button class="st-b" style="border-color:#c9d6dc;color:#37505b">このまま待つ</button></div>`)}},
// F （解き方が違う）動いている物だけを集めた引き出し。止めるのはそこで
F(s){usual();$('#progress-dialog').open&&$('#progress-dialog').close();let it=(n,t,c='')=>`<div class="st-it ${c}"><b>${n}</b><small>${t}</small>${btn()}</div>`;
 add('st-draw',`<h3>いま動いている物 5<span>${btn('すべて止める')}</span></h3><div class="in">${it('生産実績（12か月）','12分04秒・前回は 2分45秒（4 倍）','slow')}${it('在庫（製品）','受信 1,820件・52秒・前回は 1分15秒')}${it('在庫（部品）','返事待ち・38秒・前回は 1分32秒')}${it('検査の結果','順番待ち 1 番目')}${it('工程別の実績','順番待ち 2 番目')}</div>`);if(s==='dialog')$('.st-it.slow').style.background='#fffaf0'},
// G （解き方が違う）アプリが気づいて知らせる。知らせの中で次の手を選ぶ
G(s){usual();slowRow();let h=`<b>「生産実績（12か月）」が、いつもより長くかかっています</b><p>サーバーの返事を 12分04秒 待っています（前回は 2分45秒）。サーバーが混んでいるか、通信が切れているかもしれません。前に作ったファイルは残っています。</p><div class="st-row">${btn('この対象を止める')}<button class="st-b fill" style="background:#0b6478;border-color:#0b6478">止めて流し直す</button></div>`;
 if(s==='dialog'){slowLane();let c=add('st-card',h,$('#progress-dialog'));c.style.cssText='position:static;width:auto;margin:0 20px 14px;box-shadow:none';$('.progress-foot').before(c)}else add('st-card',h)}
};
return {use(k,s){document.head.insertAdjacentHTML('beforeend',`<style>${css}</style>`);freeze();D[k](s)}};
})();
