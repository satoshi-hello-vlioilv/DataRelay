// 2.209.0 起動画面の作り直し（段 10。CLAUDE.md の 3）。
// いま: 起動は「超早く」なったのに、画面は 4 つの駅（配る版にそろえる・実行環境を探す・中身を読み込む・画面を開く）を線で繋いだ大きなカード。
// 一瞬しか出ないのに文字が多く、背景が本物の画面（#f3f6f8）と違う色なので切り替わりでちらつく。「実行環境を探す」は Python が居ない形では意味が無い。
// 失敗のとき、原因と次にすることが同じ文の中に混ざる。
// 使い方: const V = require('./2026-12-splash.js'); V.html('A') で、窓が呼ぶ splash.step(id, state, detail) と splash.fail(title, detail, next) を受ける 1 枚の HTML が得られる。
// id は update・python・backend・open、state は now・ok・bad・wait・skip。
// 撮り方: 作業用の道具（CLAUDE.md の 3「まだ無いもの」）で Playwright から開き、splash.step / splash.fail を呼んで状態を作る。

const ICON = size => `<svg width="${size}" height="${size}" viewBox="0 0 256 256" aria-hidden="true"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#143349"/><stop offset="1" stop-color="#0a87a0"/></linearGradient><linearGradient id="hl" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".16"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient></defs><rect x="8" y="8" width="240" height="240" rx="56" fill="url(#g)"/><rect x="8" y="8" width="240" height="240" rx="56" fill="url(#hl)"/><rect x="44" y="60" width="124" height="136" rx="16" fill="#fff"/><path d="M60 60h92a16 16 0 0 1 16 16v16H44V76a16 16 0 0 1 16-16z" fill="#0f6a84"/><path d="M60 120h92M60 146h92M60 172h64" stroke="#b7d3dc" stroke-width="10" stroke-linecap="round"/><path d="M162 90L208 128L162 166" stroke="#0f3a52" stroke-width="40" fill="none" stroke-linecap="round" stroke-linejoin="round"/><path d="M162 90L208 128L162 166" stroke="#5fe3d8" stroke-width="22" fill="none" stroke-linecap="round" stroke-linejoin="round"/></svg>`;

// 全案で共通の土台（工程の持ち方・止まったときの面・窓からの呼び口）。案ごとに違うのは、見た目と render だけ。
const BASE_CSS = `:root{--navy:#17384e;--blue:#087c98;--blue2:#075f78;--teal:#20b5aa;--ok:#087a57;--bad:#b93b32;--muted:#5d6f7a;--line:#d7e0e5;--bg:#f3f6f8}
*{box-sizing:border-box}html,body{height:100%}
body{margin:0;background:var(--bg);color:var(--navy);font-family:"Yu Gothic UI",Meiryo,"Noto Sans CJK JP",sans-serif;overflow:hidden}
h1{margin:0}
.stage{height:100%;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:0 24px}
@keyframes rv{from{opacity:0;transform:translateY(6px)}to{opacity:1;transform:none}}
.fail{display:none;width:min(560px,88vw);text-align:left;margin-top:28px}.fail.on{display:block}
.fail h2{margin:0 0 6px;font-size:20px;line-height:1.4;color:var(--bad)}
.fail .why{margin:0 0 14px;font-size:13px;line-height:1.75;color:#5c2a25;white-space:pre-wrap;overflow-wrap:anywhere;line-break:strict;word-break:auto-phrase;text-wrap:pretty}
.fail .next{display:flex;gap:12px;align-items:baseline;background:#fff;border:1px solid #efc4bf;border-left:4px solid var(--bad);border-radius:10px;padding:13px 16px;font-size:14px;font-weight:700;line-height:1.6;color:var(--navy);word-break:auto-phrase;text-wrap:balance}
.fail .next b{flex:none;color:var(--bad);font-size:12px}
.fail .more{margin-top:12px}.fail summary{cursor:pointer;font-size:12px;color:var(--muted);display:flex;align-items:center;gap:10px;list-style:none}
.fail summary::-webkit-details-marker{display:none}.fail summary:before{content:'▸';font-size:11px}.fail details[open] summary:before{content:'▾'}
.fail pre{margin:8px 0 0;padding:11px 13px;max-height:150px;overflow:auto;background:#fff;border:1px solid var(--line);border-radius:8px;white-space:pre-wrap;word-break:break-all;font:12px/1.6 Consolas,"Yu Gothic UI","Noto Sans CJK JP",monospace;color:#3b4b55}
.copy{margin-left:auto;font:inherit;font-size:12px;font-weight:700;border:1px solid #e3b5b0;background:#fff;color:var(--bad);border-radius:7px;padding:5px 12px;cursor:pointer}.copy:hover{background:#fff1ef}`;

const CORE_JS = `
const STEPS = [
  { id: 'update', label: '配る版にそろえる', phase: '版を確かめています' },
  { id: 'python', label: '実行環境を探す', phase: '準備しています' },
  { id: 'backend', label: '中身を読み込む', phase: '中身を読み込んでいます' },
  { id: 'open', label: '画面を開く', phase: '画面を開いています' },
];
const S = {};
STEPS.forEach((s) => { S[s.id] = { state: 'wait', detail: '', at: 0 }; });
S.update = { state: 'now', detail: '', at: Date.now() };
let FAIL = null;
const $ = (id) => document.getElementById(id);
function model() {
  const list = STEPS.map((s, i) => ({ ...s, ...S[s.id], n: i + 1 }));
  const bad = list.find((s) => s.state === 'bad');
  const cur = bad || list.find((s) => s.state === 'now') || list.find((s) => s.state === 'wait') || list[list.length - 1];
  const done = list.filter((s) => s.state === 'ok' || s.state === 'skip').length;
  const running = list.filter((s) => s.state === 'now').length;
  const secs = cur.state === 'now' ? Math.floor((Date.now() - cur.at) / 1000) : 0;
  return { list, bad, cur, done, frac: Math.min(1, (done + running * 0.5) / list.length), secs, slow: secs >= 3, fail: FAIL };
}
// いま何をしているかの 1 行。速いうちは決まった言葉、3 秒を過ぎたら窓が送る詳しい中身と経過の秒を出す
function say(m) {
  if (m.fail) return '';
  if (m.slow) return (m.cur.detail || m.cur.phase) + '（' + m.secs + ' 秒）';
  return m.cur.phase;
}
function paintFail(m) {
  const f = $('fail');
  f.classList.toggle('on', !!m.fail);
  if (!m.fail) return;
  const parts = m.fail.detail.split(/\\n\\s*\\n/);
  f.querySelector('h2').textContent = m.fail.title;
  f.querySelector('.why').textContent = parts[0];
  f.querySelector('.next span').textContent = m.fail.next;
  f.querySelector('pre').textContent = parts.slice(1).join('\\n\\n') || m.fail.detail;
}
function view() { const m = model(); document.documentElement.dataset.mode = m.fail ? 'fail' : 'run'; render(m); paintFail(m); }
document.addEventListener('click', (e) => {
  if (!e.target.classList.contains('copy')) return;
  const b = e.target;
  Promise.resolve().then(() => navigator.clipboard.writeText(FAIL.title + '\\n' + FAIL.detail))
    .then(() => { b.textContent = '写しました'; }, () => { b.textContent = '写せませんでした'; });
});
window.splash = {
  step(id, state, detail) {
    if (!S[id]) return;
    if (S[id].state !== state) S[id].at = Date.now();
    S[id].state = state;
    if (detail !== undefined) S[id].detail = detail;
    view();
  },
  fail(title, detail, next) {
    FAIL = { title, detail, next: next || '直したら、アプリを開き直してください。' };
    view();
  },
};
setInterval(view, 1000);
view();
`;

const FAIL_HTML = `<section class="fail" id="fail"><h2></h2><p class="why"></p><div class="next"><b>次にすること</b><span></span></div><div class="more"><details><summary>くわしい内容<button class="copy" type="button">内容を写す</button></summary><pre></pre></details></div></section>`;

const page = (css, body, render) => `<!doctype html>
<html lang="ja"><head><meta charset="utf-8"><title>DataRelay</title>
<style>${BASE_CSS}
${css}</style></head><body>${body}
<script>${render}
${CORE_JS}</script></body></html>`;

const VARIANTS = {
 // A: 標準形。名前とアイコンを中央に、細い進み具合の線と 1 行。速い起動では 0.35 秒たつまで何も描かない
 A: {
  name: '中央のロゴ ＋ 細い進み線 ＋ 1 行',
  idea: '背景は本物の画面と同じ色。アイコンと名前、200px の細い線、いま何をしているかの 1 行。0.35 秒は何も描かず、そのあと 0.3 秒でふわっと出す',
  html: () => page(`.rv{opacity:0;animation:rv .3s ease-out .35s forwards}
.brand{display:flex;flex-direction:column;align-items:center;gap:14px}.brand h1{font-size:26px;letter-spacing:.02em}
.prog{width:200px;height:3px;border-radius:3px;background:#dbe5ea;overflow:hidden;margin:26px 0 14px}.prog i{display:block;height:100%;width:0;background:linear-gradient(90deg,#0c839e,#20b5aa);transition:width .35s}
.msg{margin:0;min-height:20px;font-size:13px;color:var(--muted);text-align:center}
[data-mode=fail] .prog,[data-mode=fail] .msg{display:none}[data-mode=fail] .brand svg{width:48px;height:48px}[data-mode=fail] .brand{flex-direction:row}[data-mode=fail] .brand h1{font-size:20px}`,
   `<main class="stage"><div class="brand rv">${ICON(76)}<h1>DataRelay</h1></div><div class="prog rv"><i id="bar"></i></div><p class="msg rv" id="msg"></p>${FAIL_HTML}</main>`,
   `function render(m){$('bar').style.width=(m.frac*100)+'%';$('msg').textContent=say(m);}`),
 },
 // B: 呼吸するロゴだけ。文字は 3 秒たってはじめて出す
 B: {
  name: '呼吸するロゴだけ（文字は遅いときだけ）',
  idea: '大きなアイコンが静かに息をするだけ。進み具合も文字も、3 秒かかったときにはじめて 1 行出る',
  html: () => page(`.rv{opacity:0;animation:rv .3s ease-out .35s forwards}
.orb{position:relative;width:104px;height:104px;display:grid;place-items:center}.orb svg{position:relative;animation:br 2.4s ease-in-out infinite}
.orb:before,.orb:after{content:'';position:absolute;inset:0;border-radius:30px;border:2px solid #20b5aa;opacity:0;animation:rg 2.4s ease-out infinite}.orb:after{animation-delay:1.2s}
@keyframes br{50%{transform:scale(1.05)}}@keyframes rg{0%{transform:scale(1);opacity:.5}100%{transform:scale(1.55);opacity:0}}
h1{margin-top:26px;font-size:22px;letter-spacing:.04em}
.msg{margin:12px 0 0;min-height:20px;font-size:13px;color:var(--muted);opacity:0;transition:opacity .4s}.msg.on{opacity:1}
[data-mode=fail] .orb:before,[data-mode=fail] .orb:after{display:none}[data-mode=fail] .orb svg{animation:none;width:56px;height:56px}[data-mode=fail] .orb{width:56px;height:56px}[data-mode=fail] h1{margin-top:12px;font-size:18px}[data-mode=fail] .msg{display:none}`,
   `<main class="stage"><div class="orb rv">${ICON(104)}</div><h1 class="rv">DataRelay</h1><p class="msg" id="msg"></p>${FAIL_HTML}</main>`,
   `function render(m){const t=$('msg');t.textContent=m.slow?say(m):'';t.classList.toggle('on',m.slow);}`),
 },
 // C: 文字だけ。名前と働きの一言、左右に流れる細い線
 C: {
  name: '文字だけ ＋ 流れる線',
  idea: 'アイコンを出さず、名前を大きく、働きの一言を添える。細い線が左右に流れて動いていることだけを示す',
  html: () => page(`.rv{opacity:0;animation:rv .3s ease-out .35s forwards}
.word{font-size:46px;font-weight:700;letter-spacing:.06em;color:var(--navy)}.tag{margin:10px 0 0;font-size:13px;color:var(--muted)}
.sweep{width:160px;height:2px;margin:34px 0 14px;background:#dbe5ea;border-radius:2px;overflow:hidden;position:relative}.sweep i{position:absolute;top:0;bottom:0;width:40%;background:linear-gradient(90deg,transparent,#20b5aa,transparent);animation:sw 1.3s ease-in-out infinite}
@keyframes sw{from{left:-40%}to{left:100%}}
.msg{margin:0;min-height:20px;font-size:13px;color:var(--muted)}
[data-mode=fail] .sweep,[data-mode=fail] .msg,[data-mode=fail] .tag{display:none}[data-mode=fail] .word{font-size:22px}`,
   `<main class="stage"><h1 class="word rv">DataRelay</h1><p class="tag rv">Navigator のデータを、決めた時刻に、決めた形で届けます</p><div class="sweep rv"><i></i></div><p class="msg rv" id="msg"></p>${FAIL_HTML}</main>`,
   `function render(m){$('msg').textContent=m.slow?say(m):'';}`),
 },
 // D: 4 つの点（従来の駅を、小さな点に縮める）
 D: {
  name: '4 つの点 ＋ 何番目かを 1 行',
  idea: 'いまの駅の絵を縮めた形。4 つの小さな点を線でつなぎ、済んだ点を青緑に。下に「2 / 4　準備しています」',
  html: () => page(`.rv{opacity:0;animation:rv .3s ease-out .35s forwards}
.brand{display:flex;flex-direction:column;align-items:center;gap:12px}.brand h1{font-size:24px;letter-spacing:.02em}
.dots{display:flex;align-items:center;list-style:none;margin:28px 0 14px;padding:0}.dots li{width:12px;height:12px;border-radius:50%;background:#fff;border:2px solid #c3d2d9;position:relative}
.dots li+li{margin-left:34px}.dots li+li:before{content:'';position:absolute;right:100%;top:3px;width:34px;height:2px;background:#d3dfe5}
.dots li.ok,.dots li.skip{background:var(--teal);border-color:var(--teal)}.dots li.ok+li:before,.dots li.skip+li:before,.dots li.now:before{background:var(--teal)}
.dots li.now{border-color:var(--blue);background:#fff;box-shadow:0 0 0 0 #20b5aa66;animation:pl 1.4s ease-out infinite}
.dots li.bad{background:var(--bad);border-color:var(--bad)}
@keyframes pl{to{box-shadow:0 0 0 10px #20b5aa00}}
.msg{margin:0;min-height:20px;font-size:13px;color:var(--muted)}.msg b{color:var(--blue2);margin-right:8px}
[data-mode=fail] .msg{display:none}[data-mode=fail] .brand svg{width:44px;height:44px}[data-mode=fail] .brand{flex-direction:row}[data-mode=fail] .brand h1{font-size:20px}`,
   `<main class="stage"><div class="brand rv">${ICON(60)}<h1>DataRelay</h1></div><ol class="dots rv" id="dots"></ol><p class="msg rv" id="msg"></p>${FAIL_HTML}</main>`,
   `function render(m){$('dots').innerHTML=m.list.map(s=>'<li class="'+s.state+'"></li>').join('');$('msg').innerHTML='<b>'+Math.min(m.done+1,m.list.length)+' / '+m.list.length+'</b>'+say(m).replace(/</g,'&lt;');}`),
 },
 // E: 紺の全面（アプリの帯の色）
 E: {
  name: '紺の全面 ＋ 下端の進み線',
  idea: 'アプリ上部の帯と同じ紺〜青緑の全面。白いアイコンと名前、窓の下端いっぱいに 4px の進み線。止まったときは白い札',
  html: () => page(`body{background:linear-gradient(115deg,#153247,#1e6079);color:#fff}
.rv{opacity:0;animation:rv .3s ease-out .2s forwards}
.brand{display:flex;flex-direction:column;align-items:center;gap:16px}.brand h1{font-size:28px;letter-spacing:.04em}
.msg{margin:18px 0 0;min-height:20px;font-size:13px;color:#b7d3dc}
.edge{position:fixed;left:0;right:0;bottom:0;height:4px;background:#ffffff1f}.edge i{display:block;height:100%;width:0;background:#5fe3d8;transition:width .35s}
[data-mode=fail] .msg,[data-mode=fail] .edge{display:none}[data-mode=fail] .brand svg{width:52px;height:52px}[data-mode=fail] .brand h1{font-size:18px}
[data-mode=fail] .fail{background:#fff;border-radius:14px;padding:22px 24px;color:var(--navy)}`,
   `<main class="stage"><div class="brand rv">${ICON(84)}<h1>DataRelay</h1></div><p class="msg rv" id="msg"></p>${FAIL_HTML}</main><div class="edge"><i id="bar"></i></div>`,
   `function render(m){$('bar').style.width=(m.frac*100)+'%';$('msg').textContent=say(m);}`),
 },
 // F: 方向の違う案「既定で済ませて例外だけ出す」。速ければ何も出さない
 F: {
  name: '速ければ何も出さない（0.7 秒まで空）',
  idea: '0.7 秒たつまで背景だけ。それより長いと窓の最上端に細い進み線とアイコンが出て、3 秒を過ぎてはじめて文字が出る。ふだんは「待たせたことに気づかせない」',
  html: () => page(`.rv{opacity:0;animation:rv .4s ease-out .7s forwards}
.top{position:fixed;left:0;right:0;top:0;height:3px}.top i{display:block;height:100%;width:0;background:linear-gradient(90deg,#0c839e,#20b5aa);transition:width .35s}
.brand{display:flex;flex-direction:column;align-items:center;gap:12px}.brand h1{font-size:18px;letter-spacing:.06em;font-weight:600;color:#3d5868}
.msg{margin:18px 0 0;min-height:20px;font-size:13px;color:var(--muted);opacity:0;transition:opacity .4s}.msg.on{opacity:1}
[data-mode=fail] .msg,[data-mode=fail] .top{display:none}[data-mode=fail] .brand svg{width:44px;height:44px}[data-mode=fail] .brand{flex-direction:row}[data-mode=fail] .brand h1{font-size:20px;color:var(--navy)}`,
   `<div class="top rv"><i id="bar"></i></div><main class="stage"><div class="brand rv">${ICON(56)}<h1>DataRelay</h1></div><p class="msg" id="msg"></p>${FAIL_HTML}</main>`,
   `function render(m){$('bar').style.width=(m.frac*100)+'%';const t=$('msg');t.textContent=m.slow?say(m):'';t.classList.toggle('on',m.slow);}`),
 },
 // G: 方向の違う案「一文だけ」。ロゴも線も無く、いまの状態を大きな 1 文で言う
 G: {
  name: '一文だけ（状態を大きく言い切る）',
  idea: '絵も線も無い。「起動しています」とだけ大きく、その下に小さく何番目か。止まったときは「起動を止めました」に変わり、次にすることが続く',
  html: () => page(`.rv{opacity:0;animation:rv .3s ease-out .35s forwards}
.say{font-size:34px;font-weight:700;letter-spacing:.03em}.say span{display:inline-block;animation:bl 1.4s infinite}.say span:nth-child(2){animation-delay:.2s}.say span:nth-child(3){animation-delay:.4s}
@keyframes bl{0%,100%{opacity:.2}40%{opacity:1}}
.sub{margin:14px 0 0;min-height:20px;font-size:14px;color:var(--muted)}.sub b{color:var(--blue2);margin-right:10px}
.fail h2{font-size:30px;margin-bottom:12px}
[data-mode=fail] .sub{display:none}[data-mode=fail] .say{display:none}[data-mode=fail] .fail{margin-top:0}`,
   `<main class="stage"><h1 class="say rv" id="say">起動しています<span>.</span><span>.</span><span>.</span></h1><p class="sub rv" id="msg"></p>${FAIL_HTML}</main>`,
   `function render(m){$('msg').innerHTML='<b>'+Math.min(m.done+1,m.list.length)+' / '+m.list.length+'</b>'+say(m).replace(/</g,'&lt;');}`),
 },
};

// 第 2 回（組合せ 4 案 H〜K ＋ 第 1 回の上位 3 案 F・D・A）。第 1 回の減点の元: 速い起動で半透明の途中が見える（F だけ無し）・止まったときの説明の 2 文字だけの折り返し（BASE_CSS の .why を balance に直した。全案に効く）・進みの見せ方が細い線 1 本だと位置が分からない・点が小さい
const DELAY = '.rv{opacity:0;animation:rv .3s ease-out .7s forwards}';
VARIANTS.H = {
 name: '速ければ何も出さない ＋ 4 つの点',
 idea: 'F の「0.7 秒は空」と上端の細い進み線に、D の 4 つの点と「3 / 4」の 1 行を足す。出るときは点で位置が分かる',
 html: () => page(`${DELAY}
.top{position:fixed;left:0;right:0;top:0;height:3px}.top i{display:block;height:100%;width:0;background:linear-gradient(90deg,#0c839e,#20b5aa);transition:width .35s}
.brand{display:flex;flex-direction:column;align-items:center;gap:12px}.brand h1{font-size:22px;letter-spacing:.04em}
.dots{display:flex;align-items:center;list-style:none;margin:26px 0 14px;padding:0}.dots li{width:16px;height:16px;border-radius:50%;background:#fff;border:2px solid #c3d2d9;position:relative}
.dots li+li{margin-left:36px}.dots li+li:before{content:'';position:absolute;right:100%;top:5px;width:36px;height:2px;background:#d3dfe5}
.dots li.ok,.dots li.skip{background:var(--teal);border-color:var(--teal)}.dots li.ok+li:before,.dots li.skip+li:before,.dots li.now:before{background:var(--teal)}
.dots li.now{border-color:var(--blue);box-shadow:0 0 0 0 #20b5aa66;animation:pl 1.4s ease-out infinite}.dots li.bad{background:var(--bad);border-color:var(--bad)}
@keyframes pl{to{box-shadow:0 0 0 10px #20b5aa00}}
.msg{margin:0;min-height:20px;font-size:13px;color:var(--muted)}.msg b{color:var(--blue2);margin-right:8px}
[data-mode=fail] .msg,[data-mode=fail] .top,[data-mode=fail] .dots{display:none}[data-mode=fail] .brand svg{width:44px;height:44px}[data-mode=fail] .brand{flex-direction:row}[data-mode=fail] .brand h1{font-size:20px}`,
  `<div class="top rv"><i id="bar"></i></div><main class="stage"><div class="brand rv">${ICON(60)}<h1>DataRelay</h1></div><ol class="dots rv" id="dots"></ol><p class="msg rv" id="msg"></p>${FAIL_HTML}</main>`,
  `function render(m){$('bar').style.width=(m.frac*100)+'%';$('dots').innerHTML=m.list.map(s=>'<li class="'+s.state+'"></li>').join('');$('msg').innerHTML='<b>'+Math.min(m.done+1,m.list.length)+' / '+m.list.length+'</b>'+say(m).replace(/</g,'&lt;');}`),
};
VARIANTS.I = {
 name: '速ければ何も出さない ＋ 中央の線と 1 行',
 idea: 'F の「0.7 秒は空」に、A の 200px の線と「いま何をしているか」の 1 行を足す。出るときは線と文で分かる',
 html: () => page(`${DELAY}
.brand{display:flex;flex-direction:column;align-items:center;gap:14px}.brand h1{font-size:24px;letter-spacing:.04em}
.prog{width:220px;height:4px;border-radius:4px;background:#dbe5ea;overflow:hidden;margin:26px 0 14px}.prog i{display:block;height:100%;width:0;background:linear-gradient(90deg,#0c839e,#20b5aa);transition:width .35s}
.msg{margin:0;min-height:20px;font-size:13px;color:var(--muted)}
[data-mode=fail] .prog,[data-mode=fail] .msg{display:none}[data-mode=fail] .brand svg{width:44px;height:44px}[data-mode=fail] .brand{flex-direction:row}[data-mode=fail] .brand h1{font-size:20px}`,
  `<main class="stage"><div class="brand rv">${ICON(72)}<h1>DataRelay</h1></div><div class="prog rv"><i id="bar"></i></div><p class="msg rv" id="msg"></p>${FAIL_HTML}</main>`,
  `function render(m){$('bar').style.width=(m.frac*100)+'%';$('msg').textContent=say(m);}`),
};
VARIANTS.J = {
 name: '3 つの工程だけ ＋ 点の下に短い名前',
 idea: '意味の無い「実行環境を探す」を数えず、版の確認・読み込み・画面を開く、の 3 工程だけを点で見せ、点の下に短い名前。0.6 秒は空',
 html: () => page(`.rv{opacity:0;animation:rv .25s ease-out .6s forwards}
.brand{display:flex;flex-direction:column;align-items:center;gap:12px}.brand h1{font-size:24px;letter-spacing:.04em}
.track{display:flex;list-style:none;margin:30px 0 10px;padding:0}.track li{width:112px;text-align:center;font-size:12px;color:var(--muted);position:relative;padding-top:24px}
.track li:before{content:'';position:absolute;left:50%;top:0;width:16px;height:16px;margin-left:-8px;border-radius:50%;background:#fff;border:2px solid #c3d2d9}
.track li+li:after{content:'';position:absolute;right:50%;top:7px;width:112px;height:2px;background:#d3dfe5}
.track li.ok:before,.track li.skip:before{background:var(--teal);border-color:var(--teal)}.track li.ok+li:after,.track li.skip+li:after,.track li.now:after{background:var(--teal)}
.track li.now{color:var(--blue2);font-weight:700}.track li.now:before{border-color:var(--blue);animation:pl 1.4s ease-out infinite}
.track li.bad{color:var(--bad);font-weight:700}.track li.bad:before{background:var(--bad);border-color:var(--bad)}
@keyframes pl{0%{box-shadow:0 0 0 0 #20b5aa66}100%{box-shadow:0 0 0 10px #20b5aa00}}
.msg{margin:0;min-height:20px;font-size:13px;color:var(--muted)}
[data-mode=fail] .msg,[data-mode=fail] .track{display:none}[data-mode=fail] .brand svg{width:44px;height:44px}[data-mode=fail] .brand{flex-direction:row}[data-mode=fail] .brand h1{font-size:20px}`,
  `<main class="stage"><div class="brand rv">${ICON(64)}<h1>DataRelay</h1></div><ol class="track rv" id="track"></ol><p class="msg rv" id="msg"></p>${FAIL_HTML}</main>`,
  `const SHORT={update:'版の確認',backend:'読み込み',open:'画面を開く'};
function render(m){const v=m.list.filter(s=>s.id!=='python');
$('track').innerHTML=v.map(s=>'<li class="'+s.state+'">'+SHORT[s.id]+'</li>').join('');
$('msg').textContent=say(m);}`),
};
VARIANTS.K = {
 name: 'アイコンが色づいて進む ＋ 1 行',
 idea: 'アイコンが灰色から本来の色へ左から塗られていき、塗りが進み具合そのもの。線も点も無く、下に 1 行。0.7 秒は空',
 html: () => page(`${DELAY}
.fillico{position:relative;width:96px;height:96px}.fillico span{position:absolute;inset:0}.fillico svg{width:96px;height:96px;display:block}
.fillico .base{filter:grayscale(1);opacity:.28}.fillico .col{clip-path:inset(0 100% 0 0);transition:clip-path .45s ease}
h1{margin-top:20px;font-size:24px;letter-spacing:.04em}
.msg{margin:14px 0 0;min-height:20px;font-size:13px;color:var(--muted)}
[data-mode=fail] .msg,[data-mode=fail] h1{display:none}[data-mode=fail] .fillico{width:48px;height:48px}[data-mode=fail] .fillico svg{width:48px;height:48px}[data-mode=fail] .fillico .col{clip-path:none!important}`,
  `<main class="stage"><div class="fillico rv"><span class="base">${ICON(96)}</span><span class="col" id="col">${ICON(96)}</span></div><h1 class="rv">DataRelay</h1><p class="msg rv" id="msg"></p>${FAIL_HTML}</main>`,
  `function render(m){const c=$('col');c.style.clipPath='inset(0 '+(100-m.frac*100)+'% 0 0)';$('msg').textContent=say(m);}`),
};

// 第 2 回の結果（1 位 I 81・2 位 D 79。差 2 点は 11 点より近いので、視覚化＋考えさせないの合計で D 15 > I 14 → D を選んだ）。
// D の減点は「0.4 秒で半透明の途中が見える」−5 と、点が小さい（約 14px）こと。作る物 L は、D の 4 つの点と「3 / 4」の 1 行はそのままに、
// 出す前の空き時間を 0.7 秒にし（出て消えるちらつきを無くす）、点を 16px にした。止まったときも点（赤）を残す。
VARIANTS.L = {
 name: 'D を作った物（0.7 秒は空 ＋ 4 つの点 16px）',
 idea: 'D の 4 つの点と「3 / 4」の 1 行を、0.7 秒たつまで何も描かずに出す。点は 16px。止まったときは赤い点が残る',
 html: () => page(`${DELAY}
.brand{display:flex;flex-direction:column;align-items:center;gap:12px}.brand h1{font-size:24px;letter-spacing:.02em}
.dots{display:flex;align-items:center;list-style:none;margin:28px 0 14px;padding:0}.dots li{width:16px;height:16px;border-radius:50%;background:#fff;border:2px solid #c3d2d9;position:relative}
.dots li+li{margin-left:36px}.dots li+li:before{content:'';position:absolute;right:100%;top:5px;width:36px;height:2px;background:#d3dfe5}
.dots li.ok,.dots li.skip{background:var(--teal);border-color:var(--teal)}.dots li.ok+li:before,.dots li.skip+li:before,.dots li.now:before{background:var(--teal)}
.dots li.now{border-color:var(--blue);background:#fff;box-shadow:0 0 0 0 #20b5aa66;animation:pl 1.4s ease-out infinite}
.dots li.bad{background:var(--bad);border-color:var(--bad)}
@keyframes pl{to{box-shadow:0 0 0 10px #20b5aa00}}
@media (prefers-reduced-motion:reduce){.dots li.now{animation:none}.rv{animation-duration:.01s}}
.msg{margin:0;min-height:20px;font-size:13px;color:var(--muted)}.msg b{color:var(--blue2);margin-right:8px}
[data-mode=fail] .msg{display:none}[data-mode=fail] .brand svg{width:44px;height:44px}[data-mode=fail] .brand{flex-direction:row}[data-mode=fail] .brand h1{font-size:20px}[data-mode=fail] .dots{margin:22px 0 0}`,
  `<main class="stage"><div class="brand rv">${ICON(60)}<h1>DataRelay</h1></div><ol class="dots rv" id="dots"></ol><p class="msg rv" id="msg"></p>${FAIL_HTML}</main>`,
  `function render(m){$('dots').innerHTML=m.list.map(s=>'<li class="'+s.state+'"></li>').join('');$('msg').innerHTML='<b>'+Math.min(m.done+1,m.list.length)+' / '+m.list.length+'</b>'+say(m).replace(/</g,'&lt;');}`),
};

// 撮る状態。窓が実際に送る言葉に合わせた（desktop/src/main.rs）
const FRAMES = {
 start: { label: '起動の直後（版を確かめる）', run: s => { s('update', 'now', '配る版を確かめています…'); } },
 mid: { label: '途中（中身を読み込む）', run: s => { s('update', 'skip', '配布の置き場から写したアプリではないので、確かめません'); s('python', 'ok', '使いません（Python 無しの形）'); s('backend', 'now', 'アプリの中身を読み込んでいます…'); } },
 last: { label: '最後（画面を開く）', run: s => { s('update', 'skip', ''); s('python', 'ok', ''); s('backend', 'ok', '版 2.209.0 ・ 64 bit ・ 0.1 秒'); s('open', 'now', '画面を開いています…'); } },
 slow: { label: '遅いとき（配る版へそろえている 3 秒超）', run: s => { s('update', 'now', '配る版 2.209.0 へそろえています（共有から 38 / 120 ファイルを写しました）…'); }, age: 7000 },
 busy: {
  label: '止まった（もう1つ動いている）',
  run: (s, f) => {
    s('update', 'skip', ''); s('python', 'ok', ''); s('backend', 'bad', 'ほかの DataRelay が動いています');
    f('もう1つの DataRelay が動いています', 'pid 4120 の DataRelay が、すでにこのフォルダーを使っています（12:04 から）。\n\n古い版のブラウザ版（start.vbs で起動するもの）なら、その画面右上の「終了」か、通知領域のアイコンの「終了」で終わらせてください。\n記録: C:\\Users\\（利用者）\\AppData\\Local\\DataRelay\\logs\\desktop.log', '動いている DataRelay を終わらせてから、このアプリを開き直してください。');
  },
 },
 net: {
  label: '止まった（配布の置き場に届かない・長い内容）',
  run: (s, f) => {
    s('update', 'bad', '配布の置き場に届きません');
    f('配布の置き場に届きません', '配布の置き場（\\\\fileserver\\share\\DataRelay）を開けませんでした: ネットワーク パスが見つかりません。\n\n詳しい原因: os error 53\n試した場所:\n  \\\\fileserver\\share\\DataRelay\\DataRelay.program.txt\n  \\\\fileserver\\share\\DataRelay\\release\\current.json\n記録: C:\\Users\\（利用者）\\AppData\\Local\\DataRelay\\logs\\desktop.log', 'BOX Drive が動いているか・ネットワークにつながっているかを確かめて、もう一度入口を開いてください。');
  },
 },
};

// 速い起動（0.5 秒ほど）で、時刻ごとに何が見えるか。時刻ごとに、そこまでの状態を一気に当てて、動きの途中を止めて撮る
const FAST_TIMELINE = [
 { t: 100, label: '0.1 秒', run: s => { s('update', 'skip', ''); } },
 { t: 250, label: '0.25 秒', run: s => { s('update', 'skip', ''); s('python', 'ok', ''); s('backend', 'now', ''); } },
 { t: 400, label: '0.4 秒', run: s => { s('update', 'skip', ''); s('python', 'ok', ''); s('backend', 'ok', ''); s('open', 'now', ''); } },
 { t: 600, label: '0.6 秒', run: s => { s('update', 'skip', ''); s('python', 'ok', ''); s('backend', 'ok', ''); s('open', 'ok', ''); } },
];

module.exports = { VARIANTS, FRAMES, FAST_TIMELINE, html: k => VARIANTS[k].html(), ICON, BASE_CSS, CORE_JS, FAIL_HTML, page };
