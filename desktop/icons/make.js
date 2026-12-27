// アイコンの元の絵と、書き出し。使い方: node desktop/icons/make.js（Playwright の Chromium で描く。出来た物はコミットする）
//   絵の意味: D の形の走路を、だいだいのバトンが走る（リレー）。内側の行が、運ぶデータ。起動画面（desktop/server/ui/splash.html）も同じ絵
//   40px 以上は big（行と光の当たり方まで描く）。36px 以下は small（行を省き、線の端を画素の境目にそろえて、にじませない）
//   出す物: icon.ico（exe・ショートカット）・icon.png・px/N.png（通知領域と題名の帯。倍率ごとの原寸）・static/favicon.ico・static/favicon.svg
const { chromium } = require('playwright'), fs = require('fs'), path = require('path');
const n = v => +v.toFixed(2);
const at = (c, r, a) => `${n(c + r * Math.cos(a * Math.PI / 180))} ${n(r * Math.sin(a * Math.PI / 180) + at.y)}`;
const arc = (c, r, a, b) => `M${at(c, r, a)}A${n(r)} ${n(r)} 0 0 1 ${at(c, r, b)}`;
const lane = (x, c, r) => `M${n(x)} ${n(at.y - r)}H${n(c)}A${n(r)} ${n(r)} 0 0 1 ${n(c)} ${n(at.y + r)}H${n(x)}Z`;
const cut = (size, d, w) => `<mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="${size}" height="${size}"><path d="M0 0H${size}V${size}H0Z" fill="#fff"/><path d="${d}" fill="none" stroke="#000" stroke-width="${n(w)}" stroke-linecap="round"/></mask>`;
const svg = (size, inner) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}">${inner}</svg>`;

function big() {
  at.y = 256;
  const run = arc(262, 142, -66, 14), ramp = (id, a, b, to = 'x2="1" y2="1"') => `<linearGradient id="${id}" ${to}><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>`;
  return svg(512, `<defs>${ramp('g', '#4a69cb', '#1a2a63', 'x1=".15" y1="0" x2=".85" y2="1"')}${ramp('w', '#fff', '#d8e3fc')}${ramp('i', '#c9d7f9', '#809be5')}${ramp('o', '#ffb066', '#f06a17')}<radialGradient id="l" cx=".22" cy=".06" r=".85"><stop stop-color="#fff" stop-opacity=".2"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient><linearGradient id="e" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".42"/><stop offset=".35" stop-color="#fff" stop-opacity=".05"/><stop offset="1" stop-color="#fff" stop-opacity=".08"/></linearGradient>${cut(512, run, 76)}</defs>`
    + `<rect x="16" y="16" width="480" height="480" rx="112" fill="url(#g)"/><rect x="16" y="16" width="480" height="480" rx="112" fill="url(#l)"/><rect x="18" y="18" width="476" height="476" rx="110" fill="none" stroke="url(#e)" stroke-width="4"/>`
    + `<path d="M128 88H262A168 168 0 0 1 262 424H128A26 26 0 0 1 102 398V114A26 26 0 0 1 128 88ZM166 140A12 12 0 0 0 154 152V360A12 12 0 0 0 166 372H262A116 116 0 0 0 262 140Z" fill="url(#w)" mask="url(#m)"/><path d="M209 211h72a11 11 0 0 1 0 22h-72a11 11 0 0 1 0-22zM209 245h96a11 11 0 0 1 0 22h-96a11 11 0 0 1 0-22zM209 279h72a11 11 0 0 1 0 22h-72a11 11 0 0 1 0-22z" fill="url(#i)"/><path d="${run}" fill="none" stroke="url(#o)" stroke-width="52" stroke-linecap="round"/>`);
}

/** px の原寸。線の太さ t と上下の余り m は整数の画素にする。 */
function small(px) {
  const t = Math.round(px / 7.5), m = Math.round(px * .19), left = Math.round(px * .22), r = (px - 2 * m - t) / 2, c = px - Math.round(px * .17) - t / 2 - r;
  at.y = px / 2;
  const run = arc(c, r, -56, px > 20 ? 18 : 4); // ごく小さいときは、下の白い弧を長く残して D と読ませる
  return svg(px, `<defs>${cut(px, run, t * 1.55 + 1)}</defs><rect width="${px}" height="${px}" rx="${n(px * .22)}" fill="#3c58b4"/><path d="${lane(left + t / 2, c, r)}" fill="none" stroke="#fff" stroke-width="${t}" stroke-linejoin="round" mask="url(#m)"/><path d="${run}" fill="none" stroke="#ff8a35" stroke-width="${n(t * 1.15)}" stroke-linecap="round"/>`);
}
const master = px => px > 36 ? big() : small(px);

/** ICO。96px 以上は PNG、それより小さい物は、古い道具も読める BMP（下の行から・BGRA・抜き型は全部 0）で入れる。 */
function ico(frames) {
  const body = frames.map(({ px, rgba, png }) => {
    if (px >= 96) return png;
    const b = Buffer.alloc(40 + px * px * 4 + Math.ceil(px / 32) * 4 * px);
    b.writeUInt32LE(40, 0); b.writeInt32LE(px, 4); b.writeInt32LE(px * 2, 8); b.writeUInt16LE(1, 12); b.writeUInt16LE(32, 14);
    for (let y = 0; y < px; y++) for (let x = 0; x < px; x++) {
      const s = (y * px + x) * 4, d = 40 + ((px - 1 - y) * px + x) * 4;
      b[d] = rgba[s + 2]; b[d + 1] = rgba[s + 1]; b[d + 2] = rgba[s]; b[d + 3] = rgba[s + 3];
    }
    return b;
  });
  const head = Buffer.alloc(6 + 16 * frames.length); head.writeUInt16LE(1, 2); head.writeUInt16LE(frames.length, 4);
  let pos = head.length;
  frames.forEach(({ px }, i) => { const o = 6 + 16 * i; head[o] = head[o + 1] = px % 256; head.writeUInt16LE(1, o + 4); head.writeUInt16LE(32, o + 6); head.writeUInt32LE(body[i].length, o + 8); head.writeUInt32LE(pos, o + 12); pos += body[i].length; });
  return Buffer.concat([head, ...body]);
}

const EXE = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256], SHELL = [16, 20, 24, 28, 32, 40, 48], TAB = [16, 20, 24, 32, 48];
(async () => {
  const root = path.join(__dirname, '..', '..'), browser = await chromium.launch(), page = await browser.newPage(), made = {};
  for (const px of new Set([...EXE, ...SHELL, 512])) {
    const [rgba, png] = await page.evaluate(async ([src, px]) => {
      const im = new Image(); im.src = 'data:image/svg+xml,' + encodeURIComponent(src.replace('<svg ', `<svg width="${px}" height="${px}" `)); await im.decode();
      const c = document.createElement('canvas'); c.width = c.height = px; const g = c.getContext('2d'); g.drawImage(im, 0, 0, px, px);
      return [[...g.getImageData(0, 0, px, px).data], c.toDataURL('image/png').split(',')[1]];
    }, [master(px), px]);
    made[px] = { px, rgba, png: Buffer.from(png, 'base64') };
  }
  await browser.close();
  const put = (to, b) => { fs.mkdirSync(path.dirname(path.join(root, to)), { recursive: true }); fs.writeFileSync(path.join(root, to), b); };
  put('desktop/icons/icon.svg', big() + '\n');
  put('desktop/icons/icon.png', made[512].png);
  put('desktop/icons/icon.ico', ico(EXE.map(p => made[p])));
  for (const p of SHELL) put(`desktop/icons/px/${p}.png`, made[p].png);
  put('static/favicon.svg', small(32) + '\n');
  put('static/favicon.ico', ico(TAB.map(p => made[p])));
})();
