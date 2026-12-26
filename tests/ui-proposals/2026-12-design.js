/* 色彩とデザインの一新（2.263.0）の案。画面は対象ファイルの一覧・共通設定・カレンダー・対象の編集・ログ・診断。
   いまの画面の色を共通の名前（--n/a/g/w/r/p の 25〜950）へ置き換えた土台に、案ごとの配色（THEMES）と作り（css・js）を重ねて撮った。
   1 回目 = A〜G、2 回目 = 組み合わせた H〜K と、1 回目の上位 C・A・E。採点は 2026-12-design.json。選んだのは H */
const THEMES={
"old": ":root{--f-1:11px;--f-2:12px;--f-3:13px;--f-4:14px;--f-5:16px;--f-6:18px;--f-7:22px;--f-8:26px;--rad-s:4px;--rad-m:8px;--rad-l:12px;--n0:#fff;--n25:#fafbfb;--n50:#f3f5f7;--n100:#eaedef;--n150:#dee4e7;--n200:#d1d9dd;--n300:#b4c0c6;--n400:#91a2aa;--n500:#6b818c;--n600:#4f646e;--n700:#3c4d55;--n800:#2c393f;--n900:#1d272c;--n950:#121a1d;--a25:#f8fcfd;--a50:#eef7f9;--a100:#e1f0f4;--a150:#d2e7ed;--a200:#c0dee5;--a300:#98c7d3;--a400:#64abbc;--a500:#158ca2;--a600:#026c7f;--a700:#005463;--a800:#003e4a;--a900:#002b34;--a950:#001d23;--g25:#f8fcf9;--g50:#eff8f1;--g100:#e2f1e7;--g150:#d3eada;--g200:#c2e0cb;--g300:#9bcbab;--g400:#6ab184;--g500:#28935a;--g600:#037441;--g700:#005a31;--g800:#014323;--g900:#002e16;--g950:#001f0d;--w25:#fdfaf7;--w50:#faf4ed;--w100:#f6ebde;--w150:#f0e0ce;--w200:#e9d4ba;--w300:#d9b890;--w400:#c3955a;--w500:#aa6f05;--w600:#845500;--w700:#674101;--w800:#4d2f00;--w900:#362000;--w950:#261400;--r25:#fff9f8;--r50:#fef2f0;--r100:#fee7e4;--r150:#ffd9d4;--r200:#fec9c3;--r300:#f6a59d;--r400:#e87970;--r500:#d5413e;--r600:#b21920;--r700:#8c1016;--r800:#6a080d;--r900:#4c0306;--r950:#360103;--p25:#fbfaff;--p50:#f6f3fe;--p100:#efe9fb;--p150:#e6def8;--p200:#dcd1f4;--p300:#c5b3e9;--p400:#a98eda;--p500:#8c65c8;--p600:#6f47a7;--p700:#563683;--p800:#402663;--p900:#2c1947;--p950:#1e0f32;}",
"A": ":root{--f-1:11px;--f-2:12px;--f-3:13px;--f-4:14px;--f-5:16px;--f-6:18px;--f-7:22px;--f-8:26px;--rad-s:4px;--rad-m:8px;--rad-l:12px;--n0:#fff;--n25:#fafbfb;--n50:#f4f5f6;--n100:#ecedef;--n150:#e1e3e6;--n200:#d6d7db;--n300:#bbbec4;--n400:#9b9ea7;--n500:#797d88;--n600:#5c606b;--n700:#474a53;--n800:#34373d;--n900:#23252a;--n950:#17181c;--a25:#f9fbfe;--a50:#f0f5ff;--a100:#e4edfe;--a150:#d6e3ff;--a200:#c5d8fe;--a300:#9dbdff;--a400:#709bf7;--a500:#4174ec;--a600:#2554ca;--a700:#1b419f;--a800:#112f79;--a900:#091f58;--a950:#04133f;--g25:#f8fcf9;--g50:#eff8f1;--g100:#e2f1e7;--g150:#d3eada;--g200:#c2e0cb;--g300:#9bcbab;--g400:#6ab184;--g500:#28935a;--g600:#037441;--g700:#005a31;--g800:#014323;--g900:#002e16;--g950:#001f0d;--w25:#fdfaf7;--w50:#faf4ed;--w100:#f6ebde;--w150:#f0e0ce;--w200:#e9d4ba;--w300:#d9b890;--w400:#c3955a;--w500:#aa6f05;--w600:#845500;--w700:#674101;--w800:#4d2f00;--w900:#362000;--w950:#261400;--r25:#fff9f8;--r50:#fef2f0;--r100:#fee7e4;--r150:#ffd9d4;--r200:#fec9c3;--r300:#f6a59d;--r400:#e87970;--r500:#d5413e;--r600:#b21920;--r700:#8c1016;--r800:#6a080d;--r900:#4c0306;--r950:#360103;--p25:#fbfaff;--p50:#f6f3fe;--p100:#efe9fb;--p150:#e6def8;--p200:#dcd1f4;--p300:#c5b3e9;--p400:#a98eda;--p500:#8c65c8;--p600:#6f47a7;--p700:#563683;--p800:#402663;--p900:#2c1947;--p950:#1e0f32;}",
"B": ":root{--f-1:11px;--f-2:12px;--f-3:13px;--f-4:14px;--f-5:16px;--f-6:18px;--f-7:22px;--f-8:26px;--rad-s:4px;--rad-m:8px;--rad-l:12px;--n0:#fff;--n25:#fafbfb;--n50:#f4f5f6;--n100:#ebedef;--n150:#e1e3e6;--n200:#d5d8dc;--n300:#babec5;--n400:#999fa9;--n500:#767e8b;--n600:#5a616d;--n700:#454b55;--n800:#32373f;--n900:#22252b;--n950:#16181d;--a25:#f8fbfe;--a50:#eef6fe;--a100:#e0effe;--a150:#cfe6fc;--a200:#bddbf9;--a300:#93c3f2;--a400:#5da4e6;--a500:#0381d5;--a600:#0064a7;--a700:#004d83;--a800:#003963;--a900:#002747;--a950:#001932;--g25:#f8fcf9;--g50:#eff8f1;--g100:#e2f1e7;--g150:#d3eada;--g200:#c2e0cb;--g300:#9bcbab;--g400:#6ab184;--g500:#28935a;--g600:#037441;--g700:#005a31;--g800:#014323;--g900:#002e16;--g950:#001f0d;--w25:#fdfaf7;--w50:#faf4ed;--w100:#f6ebde;--w150:#f0e0ce;--w200:#e9d4ba;--w300:#d9b890;--w400:#c3955a;--w500:#aa6f05;--w600:#845500;--w700:#674101;--w800:#4d2f00;--w900:#362000;--w950:#261400;--r25:#fff9f8;--r50:#fef2f0;--r100:#fee7e4;--r150:#ffd9d4;--r200:#fec9c3;--r300:#f6a59d;--r400:#e87970;--r500:#d5413e;--r600:#b21920;--r700:#8c1016;--r800:#6a080d;--r900:#4c0306;--r950:#360103;--p25:#fbfaff;--p50:#f6f3fe;--p100:#efe9fb;--p150:#e6def8;--p200:#dcd1f4;--p300:#c5b3e9;--p400:#a98eda;--p500:#8c65c8;--p600:#6f47a7;--p700:#563683;--p800:#402663;--p900:#2c1947;--p950:#1e0f32;}",
"C": ":root{--f-1:11px;--f-2:12px;--f-3:13px;--f-4:14px;--f-5:16px;--f-6:18px;--f-7:22px;--f-8:26px;--rad-s:4px;--rad-m:8px;--rad-l:12px;--n0:#fff;--n25:#fafbfb;--n50:#f4f5f5;--n100:#ebeded;--n150:#e1e3e4;--n200:#d5d8d8;--n300:#b9bfbf;--n400:#98a0a0;--n500:#758080;--n600:#596363;--n700:#444c4c;--n800:#323838;--n900:#222626;--n950:#161919;--a25:#f8fcfb;--a50:#eef7f7;--a100:#e1f1ef;--a150:#d2e8e7;--a200:#c0dfdd;--a300:#97c9c6;--a400:#62aeaa;--a500:#08908c;--a600:#016f6d;--a700:#005654;--a800:#00403e;--a900:#002c2b;--a950:#001e1d;--g25:#f8fcf9;--g50:#eff8f1;--g100:#e2f1e7;--g150:#d3eada;--g200:#c2e0cb;--g300:#9bcbab;--g400:#6ab184;--g500:#28935a;--g600:#037441;--g700:#005a31;--g800:#014323;--g900:#002e16;--g950:#001f0d;--w25:#fdfaf7;--w50:#faf4ed;--w100:#f6ebde;--w150:#f0e0ce;--w200:#e9d4ba;--w300:#d9b890;--w400:#c3955a;--w500:#aa6f05;--w600:#845500;--w700:#674101;--w800:#4d2f00;--w900:#362000;--w950:#261400;--r25:#fff9f8;--r50:#fef2f0;--r100:#fee7e4;--r150:#ffd9d4;--r200:#fec9c3;--r300:#f6a59d;--r400:#e87970;--r500:#d5413e;--r600:#b21920;--r700:#8c1016;--r800:#6a080d;--r900:#4c0306;--r950:#360103;--p25:#fbfaff;--p50:#f6f3fe;--p100:#efe9fb;--p150:#e6def8;--p200:#dcd1f4;--p300:#c5b3e9;--p400:#a98eda;--p500:#8c65c8;--p600:#6f47a7;--p700:#563683;--p800:#402663;--p900:#2c1947;--p950:#1e0f32;}",
"D": ":root{--f-1:11px;--f-2:12px;--f-3:13px;--f-4:14px;--f-5:16px;--f-6:18px;--f-7:22px;--f-8:26px;--rad-s:4px;--rad-m:8px;--rad-l:12px;--n0:#fff;--n25:#fbfbfb;--n50:#f5f5f5;--n100:#eceded;--n150:#e2e3e4;--n200:#d7d7d9;--n300:#bcbec0;--n400:#9d9ea1;--n500:#7b7d81;--n600:#5e6064;--n700:#494a4d;--n800:#353739;--n900:#242527;--n950:#18181a;--a25:#f8fbff;--a50:#eff6ff;--a100:#e2eeff;--a150:#d2e4ff;--a200:#c1d9fd;--a300:#9ac0f7;--a400:#6b9fed;--a500:#347ae0;--a600:#105bbe;--a700:#094696;--a800:#043372;--a900:#012352;--a950:#00163a;--g25:#f8fcf9;--g50:#eff8f1;--g100:#e2f1e7;--g150:#d3eada;--g200:#c2e0cb;--g300:#9bcbab;--g400:#6ab184;--g500:#28935a;--g600:#037441;--g700:#005a31;--g800:#014323;--g900:#002e16;--g950:#001f0d;--w25:#fdfaf7;--w50:#faf4ed;--w100:#f6ebde;--w150:#f0e0ce;--w200:#e9d4ba;--w300:#d9b890;--w400:#c3955a;--w500:#aa6f05;--w600:#845500;--w700:#674101;--w800:#4d2f00;--w900:#362000;--w950:#261400;--r25:#fff9f8;--r50:#fef2f0;--r100:#fee7e4;--r150:#ffd9d4;--r200:#fec9c3;--r300:#f6a59d;--r400:#e87970;--r500:#d5413e;--r600:#b21920;--r700:#8c1016;--r800:#6a080d;--r900:#4c0306;--r950:#360103;--p25:#fbfaff;--p50:#f6f3fe;--p100:#efe9fb;--p150:#e6def8;--p200:#dcd1f4;--p300:#c5b3e9;--p400:#a98eda;--p500:#8c65c8;--p600:#6f47a7;--p700:#563683;--p800:#402663;--p900:#2c1947;--p950:#1e0f32;}",
"E": ":root{--f-1:11px;--f-2:12px;--f-3:13px;--f-4:14px;--f-5:16px;--f-6:18px;--f-7:22px;--f-8:26px;--rad-s:4px;--rad-m:8px;--rad-l:12px;--n0:#fff;--n25:#fbfbfa;--n50:#f5f5f4;--n100:#ededeb;--n150:#e4e3e0;--n200:#d9d7d4;--n300:#c0bdb8;--n400:#a29e97;--n500:#827c74;--n600:#656058;--n700:#4e4a43;--n800:#393631;--n900:#272521;--n950:#1a1815;--a25:#f9fbfe;--a50:#f1f5fe;--a100:#e6edfe;--a150:#d8e3fc;--a200:#c9d7f9;--a300:#a8bdf1;--a400:#809be5;--a500:#5776d6;--a600:#3c58b4;--a700:#2d438e;--a800:#20316c;--a900:#14214d;--a950:#0b1537;--g25:#f8fcf9;--g50:#eff8f1;--g100:#e2f1e7;--g150:#d3eada;--g200:#c2e0cb;--g300:#9bcbab;--g400:#6ab184;--g500:#28935a;--g600:#037441;--g700:#005a31;--g800:#014323;--g900:#002e16;--g950:#001f0d;--w25:#fdfaf7;--w50:#faf4ed;--w100:#f6ebde;--w150:#f0e0ce;--w200:#e9d4ba;--w300:#d9b890;--w400:#c3955a;--w500:#aa6f05;--w600:#845500;--w700:#674101;--w800:#4d2f00;--w900:#362000;--w950:#261400;--r25:#fff9f8;--r50:#fef2f0;--r100:#fee7e4;--r150:#ffd9d4;--r200:#fec9c3;--r300:#f6a59d;--r400:#e87970;--r500:#d5413e;--r600:#b21920;--r700:#8c1016;--r800:#6a080d;--r900:#4c0306;--r950:#360103;--p25:#fbfaff;--p50:#f6f3fe;--p100:#efe9fb;--p150:#e6def8;--p200:#dcd1f4;--p300:#c5b3e9;--p400:#a98eda;--p500:#8c65c8;--p600:#6f47a7;--p700:#563683;--p800:#402663;--p900:#2c1947;--p950:#1e0f32;}",
"F": ":root{--f-1:11px;--f-2:12px;--f-3:13px;--f-4:14px;--f-5:16px;--f-6:18px;--f-7:22px;--f-8:26px;--rad-s:4px;--rad-m:8px;--rad-l:12px;--n0:#fff;--n25:#fafbfb;--n50:#f4f5f6;--n100:#ecedee;--n150:#e1e3e5;--n200:#d5d8da;--n300:#babec2;--n400:#9a9fa5;--n500:#777e85;--n600:#5b6168;--n700:#464b51;--n800:#33373c;--n900:#222629;--n950:#16191b;--a25:#f7fbff;--a50:#edf7fe;--a100:#dff0fc;--a150:#cee7f9;--a200:#bbddf5;--a300:#8fc5ec;--a400:#55a7de;--a500:#0586c4;--a600:#016799;--a700:#005078;--a800:#013b5a;--a900:#002840;--a950:#001b2c;--g25:#f8fcf9;--g50:#eff8f1;--g100:#e2f1e7;--g150:#d3eada;--g200:#c2e0cb;--g300:#9bcbab;--g400:#6ab184;--g500:#28935a;--g600:#037441;--g700:#005a31;--g800:#014323;--g900:#002e16;--g950:#001f0d;--w25:#fdfaf7;--w50:#faf4ed;--w100:#f6ebde;--w150:#f0e0ce;--w200:#e9d4ba;--w300:#d9b890;--w400:#c3955a;--w500:#aa6f05;--w600:#845500;--w700:#674101;--w800:#4d2f00;--w900:#362000;--w950:#261400;--r25:#fff9f8;--r50:#fef2f0;--r100:#fee7e4;--r150:#ffd9d4;--r200:#fec9c3;--r300:#f6a59d;--r400:#e87970;--r500:#d5413e;--r600:#b21920;--r700:#8c1016;--r800:#6a080d;--r900:#4c0306;--r950:#360103;--p25:#fbfaff;--p50:#f6f3fe;--p100:#efe9fb;--p150:#e6def8;--p200:#dcd1f4;--p300:#c5b3e9;--p400:#a98eda;--p500:#8c65c8;--p600:#6f47a7;--p700:#563683;--p800:#402663;--p900:#2c1947;--p950:#1e0f32;}",
"G": ":root{--f-1:11px;--f-2:12px;--f-3:13px;--f-4:14px;--f-5:16px;--f-6:18px;--f-7:22px;--f-8:26px;--rad-s:4px;--rad-m:8px;--rad-l:12px;--n0:#fff;--n25:#fafbfb;--n50:#f5f5f6;--n100:#ecedef;--n150:#e2e3e6;--n200:#d6d7dc;--n300:#bbbdc5;--n400:#9b9ea8;--n500:#797d8a;--n600:#5d606c;--n700:#474a54;--n800:#34363e;--n900:#23252b;--n950:#17181d;--a25:#fafafe;--a50:#f3f4ff;--a100:#e8ecfe;--a150:#dce1fe;--a200:#ced4ff;--a300:#aeb8fe;--a400:#8a94f6;--a500:#676aea;--a600:#4d4ac8;--a700:#3b389e;--a800:#2b2878;--a900:#1c1a57;--a950:#12103e;--g25:#f8fcf9;--g50:#eff8f1;--g100:#e2f1e7;--g150:#d3eada;--g200:#c2e0cb;--g300:#9bcbab;--g400:#6ab184;--g500:#28935a;--g600:#037441;--g700:#005a31;--g800:#014323;--g900:#002e16;--g950:#001f0d;--w25:#fdfaf7;--w50:#faf4ed;--w100:#f6ebde;--w150:#f0e0ce;--w200:#e9d4ba;--w300:#d9b890;--w400:#c3955a;--w500:#aa6f05;--w600:#845500;--w700:#674101;--w800:#4d2f00;--w900:#362000;--w950:#261400;--r25:#fff9f8;--r50:#fef2f0;--r100:#fee7e4;--r150:#ffd9d4;--r200:#fec9c3;--r300:#f6a59d;--r400:#e87970;--r500:#d5413e;--r600:#b21920;--r700:#8c1016;--r800:#6a080d;--r900:#4c0306;--r950:#360103;--p25:#fbfaff;--p50:#f6f3fe;--p100:#efe9fb;--p150:#e6def8;--p200:#dcd1f4;--p300:#c5b3e9;--p400:#a98eda;--p500:#8c65c8;--p600:#6f47a7;--p700:#563683;--p800:#402663;--p900:#2c1947;--p950:#1e0f32;}"
};
/* ---- 1 回目 */
exports.round1=(()=>{const exports={},T=THEMES;
/* ---- 使い回す部品 */
// 明るい帯
const LIGHT=`
.appbar{background:var(--n0)!important;color:var(--n800);border-bottom:1px solid var(--n150);box-shadow:none;--ctl-face:var(--n0);--ctl-face-on:var(--n50);--ctl-edge:var(--n200)}
.appbar .brand h1{color:var(--n900)}.appbar .version-badge{color:var(--n600);background:var(--n50);border-color:var(--n150)}
.appbar>nav{border-left-color:var(--n150)}.appbar>nav button{color:var(--n600)}.appbar>nav button:hover{color:var(--n900);background:var(--n50)}
.appbar>nav button.on{color:var(--a600);background:transparent;border-bottom-color:var(--a600)}
.appbar .ctl{color:var(--n800);background:var(--n0);border:1px solid var(--n200);box-shadow:none}.appbar .ctl:hover{background:var(--n50)}
.appbar .runtime.ctl{border-color:transparent;background:transparent}.appbar .rt-text b{color:var(--n800)}.appbar .rt-text span{color:var(--n600)}
.appbar .alert-badge.ctl{color:var(--r600);background:var(--r50);border-color:var(--r200)}.appbar .alert-badge .ab-ic{background:var(--r600);color:#fff}.appbar .alert-badge *{color:inherit}.appbar .alert-badge .ab-ic{color:#fff}
.appbar .ctl-primary.ctl{color:#fff;background:var(--a600);border-color:var(--a600)}.appbar .ctl-primary.ctl:hover{background:var(--a700)}
.sv-exit>.ctl:hover,.sv-exit>[aria-expanded=true]{background:var(--n50)}`;
// ふだんどおりの物を静かに、押せる物だけ色を持つ
const CALM=`
.jobs-table .state.on{background:transparent;border-color:transparent;color:var(--n600);font-weight:600;padding:0;white-space:nowrap}.jobs-table .state.on::before{content:"";display:inline-block;width:6px;height:6px;margin-right:5px;border-radius:50%;background:var(--g500);vertical-align:1px}
.jobs-table .src-tag{background:var(--n100);color:var(--n700);font-weight:600}
.jobs-table .rp-age.ok{color:var(--n800)}.jobs-table .rp-when.ok{color:var(--n600);font-weight:500}.jobs-table .primarytext{color:var(--n900)}
.grp-name{color:var(--n900)}`;
const GHOST=`
.rowactions button{border-color:transparent!important;background:transparent!important;box-shadow:none!important}
.rowactions .tk-btn,.rowactions .run-one{color:var(--a600)}.rowactions .edit{color:var(--n700)}
.jobs-table tr[data-id]:hover .rowactions button{border-color:var(--n200)!important;background:var(--n0)!important}.rowactions button:hover{background:var(--a50)!important;border-color:var(--a300)!important}
.grp-run{border-color:transparent!important;background:transparent!important;color:var(--a600)}.grp-head:hover .grp-run{background:var(--n0)!important;border-color:var(--n200)!important}`;
// 左の帯（置き場所がいつも同じ）
const RAIL=(w)=>`
body{grid-template-columns:${w}px minmax(0,1fr);grid-template-rows:auto minmax(0,1fr) auto}
.appbar{display:contents!important}
body>.appbar>.brand{grid-column:1;grid-row:1;padding:0 18px;height:52px;display:flex;align-items:center;background:var(--rail)}
body>.appbar>.brand{gap:8px}body>.appbar>.brand h1{overflow:visible;font-size:16px}body>.appbar .version-badge{white-space:nowrap;padding:0;border:0!important;background:none!important;font-size:11px}
body>.appbar>nav{grid-column:1;grid-row:2/4;display:flex;flex-direction:column;align-items:stretch;gap:2px;margin:0!important;padding:10px 10px!important;border:0!important;background:var(--rail)}
body>.appbar>nav button{height:38px!important;display:flex;align-items:center;gap:10px;padding:0 12px!important;border:0!important;border-radius:var(--rad-m)!important;text-align:left;justify-content:flex-start}
body>.appbar>nav button svg{flex:none}
body>.appbar>.appbar-tools{grid-column:2;grid-row:1;margin:0;height:52px;padding:0 16px;background:var(--n0);border-bottom:1px solid var(--n150);--ctl-h:32px;--ctl-r:8px;display:flex;align-items:center;gap:8px}
body>.appbar .ctl{font-size:12px}body>.appbar .page-name{margin-right:auto;font-size:var(--f-6);font-weight:700;color:var(--n900)}
body>.appbar .runtime{min-width:0;padding:0 8px;gap:7px}body>.appbar .rt-text{display:flex;gap:7px;align-items:baseline}
body>main{grid-column:2;justify-self:stretch!important;width:auto!important;max-width:none!important;margin:0 16px!important}
footer{grid-column:2;padding:0 16px!important}`;
const NAVI={jobs:'M4 6h16M4 12h16M4 18h10',calendar:'M4 6.5h16V20H4zM4 10.5h16M8 4v4M16 4v4',viewer:'M4 5h16v14H4zM4 10h16M10 10v9',paths:'M4 7h10M18 7h2M4 17h2M10 17h10M14 5v4M6 15v4',logs:'M5 4h10l4 4v12H5zM8.5 12h7M8.5 16h5'};
const railJs=`(NAVI)=>{document.querySelectorAll('.appbar>nav button').forEach(b=>{b.insertAdjacentHTML('afterbegin','<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="'+NAVI[b.dataset.p]+'"/></svg>');b.addEventListener('click',()=>n.textContent=b.textContent.trim())});let n=document.createElement('b');n.className='page-name';n.textContent=document.querySelector('.appbar>nav .on').textContent.trim();document.querySelector('.appbar-tools').prepend(n)}`;
// いちばん上に、いまの様子と次にすることを出す
const TILES=`
.ov{display:grid;grid-template-columns:1.5fr 1fr 1.4fr 1fr;gap:10px;margin:12px 0 2px}
.ov>div{display:grid;grid-template-columns:auto 1fr auto;align-items:center;gap:0 12px;padding:12px 14px;border:1px solid var(--n150);border-radius:var(--rad-l);background:var(--n0)}
.ov svg{grid-row:1/3;color:var(--n500)}.ov small{grid-column:2;font-size:var(--f-2);color:var(--n600)}.ov b{grid-column:2;font-size:var(--f-5);color:var(--n900);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.ov b em{font-style:normal;font-weight:500;font-size:var(--f-3);color:var(--n700)}
.ov button{grid-column:3;grid-row:1/3;min-height:30px;padding:0 12px;white-space:nowrap}
.ov .is-bad{background:var(--r50);border-color:var(--r200)}.ov .is-bad b,.ov .is-bad svg{color:var(--r600)}.ov .is-bad button{background:var(--r600);border-color:var(--r600);color:#fff}
.ov .is-ok svg{color:var(--g600)}`;
const tilesJs=`()=>{let s=d=>'<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="'+d+'"/></svg>',o=document.createElement('div');o.className='ov';
o.innerHTML='<div class="is-bad">'+s('M12 4l9 16H3zM12 10v4M12 17v.5')+'<small>直すもの</small><b>失敗 1件 <em>在庫（部品）</em></b><button type="button">入力の場所を直す</button></div><div>'+s('M8 5.5v13l10.5-6.5z')+'<small>いま動いているもの</small><b>ありません</b></div><div>'+s('M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2')+'<small>次の自動実行</small><b>21:00 <em>検査の結果</em></b><button type="button" class="secondary">1時間止める</button></div><div class="is-ok">'+s('M5 12.5l4.5 4.5L19 7.5')+'<small>今日の実行</small><b>完了 11件 <em>失敗 1</em></b></div>';
document.querySelector('#jobs .jobbar').before(o);document.querySelector('#pause-quick').hidden=true;document.querySelector('#alert-badge').hidden=true}`;
const cases=[
{id:'A',theme:'A',css:LIGHT+CALM+GHOST+`
:root{background:var(--n50)}.grp-bar{--grp-bg:var(--n0);border-radius:var(--rad-l) var(--rad-l) 0 0}`},
{id:'B',theme:'B',rail:1,css:LIGHT+RAIL(196)+CALM+`
:root{--rail:var(--n900);background:var(--n50)}
body>.appbar .brand h1{color:#fff}body>.appbar .version-badge{background:transparent;color:var(--n300);border-color:var(--n700)}
body>.appbar>nav button{color:var(--n300)}body>.appbar>nav button:hover{background:var(--n800);color:#fff}body>.appbar>nav button.on{background:var(--a600)!important;color:#fff!important}
.rowactions button{border-color:var(--n200)!important;color:var(--n800)}.rowactions .run-one{color:var(--a600)}`},
{id:'C',theme:'C',css:LIGHT+CALM+`
:root{background:var(--n25)}.appbar>nav{gap:4px}.appbar>nav button{height:30px!important;align-self:center;border:0!important;border-radius:99px!important}.appbar>nav button.on{background:var(--a600)!important;color:#fff!important}
.jobs-table{--grp-bg:transparent!important;--grp-line:var(--n150)}.jobs-table tr.grp-head .grp-bar{box-shadow:none;border-bottom:2px solid var(--a600);border-radius:0;background:transparent}
.rowactions .run-one{background:var(--a100)!important;border-color:transparent!important;color:var(--a700)}.rowactions .edit,.rowactions .tk-btn{border-color:transparent!important;color:var(--n700)}`},
{id:'D',theme:'D',css:LIGHT+CALM+GHOST+`
:root{background:var(--n0);--rad-m:4px;--rad-l:6px}.appbar .ctl-primary.ctl{background:var(--n900);border-color:var(--n900)}
.appbar>nav button.on{color:var(--n900);border-bottom-color:var(--n900)}
.jobs-table{--grp-bg:var(--n0)!important;--grp-line:transparent}.jobs-table .grp-bar{box-shadow:none;border-top:2px solid var(--n900);border-radius:0;height:38px}.jobs-table tr[data-id] td{box-shadow:inset 0 -1px 0 var(--n100)!important;border:0}
#jobs-head th{background:var(--n0)!important}.jobs-table .src-tag{background:transparent;border:1px solid var(--n200)}button:not(.ctl):not(.secondary):not(.textbtn){--act:var(--n900)}`},
{id:'E',theme:'E',rail:1,css:LIGHT+RAIL(188)+CALM+`
:root{--rail:var(--n100);background:var(--n25)}
body>.appbar>nav button{color:var(--n700)}body>.appbar>nav button:hover{background:var(--n150)}body>.appbar>nav button.on{background:var(--n0)!important;color:var(--a600)!important;box-shadow:0 1px 3px color-mix(in srgb,var(--n900) 14%,transparent)}
body>.appbar .version-badge{background:transparent;border-color:var(--n300)}body>.appbar>.appbar-tools{background:var(--n25)}footer{background:var(--n25)!important}
.jobs-table{--grp-bg:var(--n100)}.rowactions button{border-color:var(--n200)!important;color:var(--n800)}.rowactions .run-one{color:var(--a600)}`},
{id:'F',theme:'F',css:LIGHT+CALM+GHOST+`
:root{background:var(--n25)}.jobs-table{--grp-bg:var(--n50)}
.jobs-table tr[data-id] td{height:36px!important;padding-top:4px!important;padding-bottom:4px!important}
.jobs-table tr[data-id]:not(:hover) :is(.col-name .subtext,.col-source .subtext,.col-file .out-place){display:none}
.jobs-table tr[data-id]:not(:hover) .rp-metrics{display:none}.jobs-table tr[data-id] .rp-when{display:none}
.jobs-table tr[data-id]:not(:hover) .rowactions button{opacity:0}.jobs-table tr[data-id]:not(:hover) .col-action::after{content:""}`},
{id:'G',theme:'G',rail:1,tiles:1,css:LIGHT+RAIL(188)+CALM+GHOST+TILES+`
:root{--rail:var(--n0);background:var(--n50)}body>.appbar>nav,body>.appbar>.brand{border-right:1px solid var(--n150)!important}
body>.appbar>nav button{color:var(--n600)}body>.appbar>nav button:hover{background:var(--n50)}body>.appbar>nav button.on{background:var(--a50)!important;color:var(--a600)!important}
.jobs-table{--grp-bg:var(--n0)}`}];
exports.cases=cases;exports.css=c=>T[c.theme]+c.css;
exports.js=c=>{};exports.railJs=railJs;exports.tilesJs=tilesJs;exports.NAVI=NAVI;
return exports})();

/* ---- 2 回目 */
exports.round2=(()=>{const exports={},T=THEMES;
/* ---- 使い回す部品 */
// 明るい帯
const LIGHT=`
.appbar{background:var(--n0)!important;color:var(--n800);border-bottom:1px solid var(--n150);box-shadow:none;--ctl-face:var(--n0);--ctl-face-on:var(--n50);--ctl-edge:var(--n200)}
.appbar .brand h1{color:var(--n900)}.appbar .version-badge{color:var(--n600);background:var(--n50);border-color:var(--n150)}
.appbar>nav{border-left-color:var(--n150)}.appbar>nav button{color:var(--n600)}.appbar>nav button:hover{color:var(--n900);background:var(--n50)}
.appbar>nav button.on{color:var(--a600);background:transparent;border-bottom-color:var(--a600)}
.appbar .ctl{color:var(--n800);background:var(--n0);border:1px solid var(--n200);box-shadow:none}.appbar .ctl:hover{background:var(--n50)}
.appbar .runtime.ctl{border-color:transparent;background:transparent}.appbar .rt-text b{color:var(--n800)}.appbar .rt-text span{color:var(--n600)}
.appbar .alert-badge.ctl{color:var(--r600);background:var(--r50);border-color:var(--r200)}.appbar .alert-badge .ab-ic{background:var(--r600);color:#fff}.appbar .alert-badge *{color:inherit}.appbar .alert-badge .ab-ic{color:#fff}
.appbar .ctl-primary.ctl{color:#fff;background:var(--a600);border-color:var(--a600)}.appbar .ctl-primary.ctl:hover{background:var(--a700)}
.sv-exit>.ctl:hover,.sv-exit>[aria-expanded=true]{background:var(--n50)}`;
// ふだんどおりの物を静かに、押せる物だけ色を持つ
const CALM=`
.jobs-table .state.on{background:transparent;border-color:transparent;color:var(--n600);font-weight:600;padding:0;white-space:nowrap}.jobs-table .state.on::before{content:"";display:inline-block;width:6px;height:6px;margin-right:5px;border-radius:50%;background:var(--g500);vertical-align:1px}
.jobs-table .src-tag{background:var(--n100);color:var(--n700);font-weight:600}
.jobs-table .rp-age.ok{color:var(--n800)}.jobs-table .rp-when.ok{color:var(--n600);font-weight:500}.jobs-table .primarytext{color:var(--n900)}
.grp-name{color:var(--n900)}`;
const GHOST=`
.rowactions button{border-color:transparent!important;background:transparent!important;box-shadow:none!important}
.rowactions .tk-btn,.rowactions .run-one{color:var(--a600)}.rowactions .edit{color:var(--n700)}
.jobs-table tr[data-id]:hover .rowactions button{border-color:var(--n200)!important;background:var(--n0)!important}.rowactions button:hover{background:var(--a50)!important;border-color:var(--a300)!important}
.grp-run{border-color:transparent!important;background:transparent!important;color:var(--a600)}.grp-head:hover .grp-run{background:var(--n0)!important;border-color:var(--n200)!important}`;
// 左の帯（置き場所がいつも同じ）
const RAIL=(w)=>`
body{grid-template-columns:${w}px minmax(0,1fr);grid-template-rows:auto minmax(0,1fr) auto}
.appbar{display:contents!important}
body>.appbar>.brand{grid-column:1;grid-row:1;padding:0 18px;height:52px;display:flex;align-items:center;background:var(--rail)}
body>.appbar>.brand{gap:8px}body>.appbar>.brand h1{overflow:visible;font-size:16px}body>.appbar .version-badge{white-space:nowrap;padding:0;border:0!important;background:none!important;font-size:11px}
body>.appbar>nav{grid-column:1;grid-row:2/4;display:flex;flex-direction:column;align-items:stretch;gap:2px;margin:0!important;padding:10px 10px!important;border:0!important;background:var(--rail)}
body>.appbar>nav button{height:38px!important;display:flex;align-items:center;gap:10px;padding:0 12px!important;border:0!important;border-radius:var(--rad-m)!important;text-align:left;justify-content:flex-start}
body>.appbar>nav button svg{flex:none}
body>.appbar>.appbar-tools{grid-column:2;grid-row:1;margin:0;height:52px;padding:0 16px;background:var(--n0);border-bottom:1px solid var(--n150);--ctl-h:32px;--ctl-r:8px;display:flex;align-items:center;gap:8px}
body>.appbar .ctl{font-size:12px}body>.appbar .page-name{margin-right:auto;font-size:var(--f-6);font-weight:700;color:var(--n900)}
body>.appbar .runtime{min-width:0;padding:0 8px;gap:7px}body>.appbar .rt-text{display:flex;gap:7px;align-items:baseline}
body>main{grid-column:2;justify-self:stretch!important;width:auto!important;max-width:none!important;margin:0 16px!important}
footer{grid-column:2;padding:0 16px!important}`;
const NAVI={jobs:'M4 6h16M4 12h16M4 18h10',calendar:'M4 6.5h16V20H4zM4 10.5h16M8 4v4M16 4v4',viewer:'M4 5h16v14H4zM4 10h16M10 10v9',paths:'M4 7h10M18 7h2M4 17h2M10 17h10M14 5v4M6 15v4',logs:'M5 4h10l4 4v12H5zM8.5 12h7M8.5 16h5'};
const railJs=`(NAVI)=>{document.querySelectorAll('.appbar>nav button').forEach(b=>{b.insertAdjacentHTML('afterbegin','<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="'+NAVI[b.dataset.p]+'"/></svg>');b.addEventListener('click',()=>n.textContent=b.textContent.trim())});let n=document.createElement('b');n.className='page-name';n.textContent=document.querySelector('.appbar>nav .on').textContent.trim();document.querySelector('.appbar-tools').prepend(n)}`;
// いちばん上に、いまの様子と次にすることを出す
const TILES=`
.ov{display:grid;grid-template-columns:1.5fr 1fr 1.4fr 1fr;gap:10px;margin:12px 0 2px}
.ov>div{display:grid;grid-template-columns:auto 1fr auto;align-items:center;gap:0 12px;padding:12px 14px;border:1px solid var(--n150);border-radius:var(--rad-l);background:var(--n0)}
.ov svg{grid-row:1/3;color:var(--n500)}.ov small{grid-column:2;font-size:var(--f-2);color:var(--n600)}.ov b{grid-column:2;font-size:var(--f-5);color:var(--n900);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.ov b em{font-style:normal;font-weight:500;font-size:var(--f-3);color:var(--n700)}
.ov button{grid-column:3;grid-row:1/3;min-height:30px;padding:0 12px;white-space:nowrap}
.ov .is-bad{background:var(--r50);border-color:var(--r200)}.ov .is-bad b,.ov .is-bad svg{color:var(--r600)}.ov .is-bad button{background:var(--r600);border-color:var(--r600);color:#fff}
.ov .is-ok svg{color:var(--g600)}`;
const tilesJs=`()=>{let s=d=>'<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="'+d+'"/></svg>',o=document.createElement('div');o.className='ov';
o.innerHTML='<div class="is-bad">'+s('M12 4l9 16H3zM12 10v4M12 17v.5')+'<small>直すもの</small><b>失敗 1件 <em>在庫（部品）</em></b><button type="button">入力の場所を直す</button></div><div>'+s('M8 5.5v13l10.5-6.5z')+'<small>いま動いているもの</small><b>ありません</b></div><div>'+s('M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2')+'<small>次の自動実行</small><b>21:00 <em>検査の結果</em></b><button type="button" class="secondary">1時間止める</button></div><div class="is-ok">'+s('M5 12.5l4.5 4.5L19 7.5')+'<small>今日の実行</small><b>完了 11件 <em>失敗 1</em></b></div>';
document.querySelector('#jobs .jobbar').before(o);document.querySelector('#pause-quick').hidden=true;document.querySelector('#alert-badge').hidden=true}`;

/* ---- 1 回目で全案に共通した欠点の直し */
const FIX=`
.leg-sched::before{background:var(--a500)!important}.cal-ev.ev-sched{background:var(--a100)!important;color:var(--a700)!important}.cal-ev.ev-sched:hover{background:var(--a150)!important}
.leg-interval::before{background:var(--p500)!important}.cal-ev.ev-interval{background:var(--p100)!important;color:var(--p700)!important}
.leg-ok::before{background:var(--g500)!important}.cal-ev.ev-exec.ok{background:var(--g100)!important;color:var(--g700)!important}
.leg-ng::before{background:var(--r500)!important}.cal-ev.ev-exec.ng{background:var(--r100)!important;color:var(--r700)!important}
.cal-summary b{color:var(--n900)!important}.cal-summary b:last-child{color:var(--r600)!important}.cal-toolbar h2,.cal-title{color:var(--n900)!important}
@media(max-height:900px){.cal-ev{line-height:1.3!important;padding:1px 6px!important}.cal-events{gap:2px!important}.cal-shell{gap:7px!important}.cal-cell{padding:4px 5px!important;gap:2px!important}}
.rp-age.never{color:var(--p700)!important}.jt.new,.sec-head.new,.grp-chip.new{--st:var(--p700)!important;--st-bg:var(--p50)!important;--st-line:var(--p200)!important;--dot:var(--p400)!important}
.jobs-table .rp-when.ok{color:var(--g600)!important;font-weight:600!important}
.lg-band .healthy{background:var(--g100)!important;color:var(--g700)!important}
#editor .fieldgrid+.fieldgrid{margin-top:10px}@media(min-height:900px){#editor .modalbody{height:min(78vh,800px)}}`;
/* ---- 組み合わせの部品 */
// 行の操作の 3 段の強弱（1 回目の C）: 実行だけ薄い塗り、受け取るは枠、詳細は文字
const STEP3=`
.rowactions .run-one{background:var(--a100)!important;border-color:transparent!important;color:var(--a700)!important}.rowactions .run-one:hover{background:var(--a200)!important}
.rowactions .tk-btn{background:var(--n0)!important;border:1px solid var(--n200)!important;color:var(--n800)!important}.rowactions .edit{background:transparent!important;border-color:transparent!important;color:var(--n700)!important}.rowactions .edit:hover{background:var(--n100)!important}
.grp-run{background:var(--n0)!important;border:1px solid var(--n200)!important;color:var(--a700)!important}`;
// グループは、軽い見出しと角の丸い囲み
const CARD=`.jobs-table{--grp-bg:var(--n50)!important;--grp-line:var(--n150)!important}#jobs-head th{background:var(--page)!important}:root{background:var(--page)}`;
// 左の帯は、狭い画面では絵と名前を縦に積んで 88px にする（一覧の幅を減らさない）
const RAIL2=RAIL(188)+`
body>.appbar>.appbar-tools,footer{background:var(--page)!important}
@media(max-width:1600px){body{grid-template-columns:88px minmax(0,1fr)}
body>.appbar>.brand{padding:0;justify-content:center}body>.appbar>.brand .brand-title{flex-direction:column;align-items:center;gap:0}body>.appbar>.brand h1{font-size:14px;margin:0}body>.appbar .version-badge{font-size:10px;line-height:1.3}
body>.appbar>nav{padding:8px 6px!important;gap:4px}body>.appbar>nav button{height:52px!important;flex-direction:column;justify-content:center;gap:4px;padding:0!important;font-size:11px;line-height:1.2;white-space:nowrap}}`;
const LIGHTRAIL=`:root{--rail:var(--n100)}
body>.appbar>nav button{color:var(--n700)}body>.appbar>nav button:hover{background:var(--n150)}body>.appbar>nav button.on{background:var(--n0)!important;color:var(--a600)!important;box-shadow:0 1px 3px color-mix(in srgb,var(--n900) 14%,transparent)}`;
const DARKRAIL=`:root{--rail:var(--a900)}
body>.appbar .brand h1{color:#fff}body>.appbar .version-badge{color:var(--a300)}
body>.appbar>nav button{color:var(--a200)}body>.appbar>nav button:hover{background:var(--a800);color:#fff}body>.appbar>nav button.on{background:var(--n0)!important;color:var(--a700)!important}`;
// 帯の「待機中」の横に、次に動く物を出す（どの画面でも見える）
const nextJs=`()=>{let L=[...document.querySelectorAll('#jobs-body tr[data-id]')].map(r=>{let m=r.textContent.match(/次は (本日|明日) (\\d\\d:\\d\\d)/);return m&&[m[1]==='本日'?0:1,m[2],m[1],r.querySelector('.primarytext')?.textContent.trim()]}).filter(Boolean).sort((a,b)=>a[0]-b[0]||a[1].localeCompare(b[1]))[0],s=document.querySelector('.appbar .rt-text span');if(L&&s){let n=document.createElement('span');n.className='rt-next';n.innerHTML='次は <b>'+L[2]+' '+L[1]+'</b> <em>'+L[3]+'</em>';s.parentElement.append(n)}}`;
const NEXT=`.appbar .rt-text span:not(.rt-next){display:none!important}.appbar .rt-text .rt-next{display:inline!important}.rt-next b{color:var(--n900);font-weight:700}.rt-next em{font-style:normal}`;
// 一覧の上の細い帯: いま・次・今日
const STRIP=`.ov{display:flex;gap:0;margin:10px 0 0;border:1px solid var(--n150);border-radius:var(--rad-l);background:var(--n0);height:44px;align-items:center}.ov>div{flex:1;display:flex;align-items:center;gap:8px;padding:0 16px;font-size:var(--f-3);color:var(--n800);white-space:nowrap}.ov>div+div{border-left:1px solid var(--n150)}.ov small{font-size:var(--f-2);color:var(--n600);margin-right:4px}.ov b{color:var(--n900);font-size:var(--f-4)}.ov .g{color:var(--g700)}.ov .r{color:var(--r600)}.ov svg{color:var(--n500);flex:none}`;
const stripJs=nextJs.replace("s=document.querySelector('.appbar .rt-text span');if(L&&s){","o=document.createElement('div'),i=d=>'<svg viewBox=\"0 0 24 24\" width=\"18\" height=\"18\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"'+d+'\"/></svg>';o.className='ov';o.innerHTML='<div>'+i('M8 5.5v13l10.5-6.5z')+'<small>いま</small>動いているものはありません</div><div>'+i('M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2')+'<small>次の自動実行</small><b>'+L[2]+' '+L[1]+'</b>'+L[3]+'</div><div>'+i('M5 12.5l4.5 4.5L19 7.5')+'<small>今日の実行</small><b class=\"g\">完了 11件</b><b class=\"r\">失敗 1件</b></div>';document.querySelector('#jobs .jobbar').before(o);let s=null;if(s){");
const cases=[
{id:'H',theme:'E',rail:1,js:nextJs,css:LIGHT+RAIL2+CALM+CARD+STEP3+NEXT+LIGHTRAIL+`:root{--page:var(--n25)}`},
{id:'I',theme:'B',rail:1,js:nextJs,css:LIGHT+RAIL2+CALM+CARD+STEP3+NEXT+DARKRAIL+`:root{--page:var(--n25)}`},
{id:'J',theme:'E',rail:1,js:stripJs,css:LIGHT+RAIL2+CALM+CARD+STEP3+STRIP+LIGHTRAIL+`:root{--page:var(--n25)}`},
{id:'K',theme:'E',js:nextJs,css:LIGHT+CALM+CARD+STEP3+NEXT+`@media(max-width:1600px){.rt-next em{display:none}}:root{--page:var(--n25)}.appbar{background:var(--n100)!important}.appbar>nav{gap:4px}.appbar>nav button{height:32px!important;align-self:center;border:0!important;border-radius:var(--rad-m)!important}.appbar>nav button:hover{background:var(--n150)}.appbar>nav button.on{background:var(--n0)!important;color:var(--a600)!important;box-shadow:0 1px 3px color-mix(in srgb,var(--n900) 14%,transparent)}`},
{id:'C',theme:'C',css:LIGHT+CALM+`
:root{background:var(--n25)}.appbar>nav{gap:4px}.appbar>nav button{height:30px!important;align-self:center;border:0!important;border-radius:99px!important}.appbar>nav button.on{background:var(--a600)!important;color:#fff!important}
.jobs-table{--grp-bg:transparent!important;--grp-line:var(--n150)}.jobs-table tr.grp-head .grp-bar{box-shadow:none;border-bottom:2px solid var(--a600);border-radius:0;background:transparent}
.rowactions .run-one{background:var(--a100)!important;border-color:transparent!important;color:var(--a700)}.rowactions .edit,.rowactions .tk-btn{border-color:transparent!important;color:var(--n700)}`},
{id:'A',theme:'A',css:LIGHT+CALM+GHOST+`
:root{background:var(--n50)}.grp-bar{--grp-bg:var(--n0);border-radius:var(--rad-l) var(--rad-l) 0 0}`},
{id:'E',theme:'E',rail:1,css:LIGHT+RAIL(188)+CALM+`
:root{--rail:var(--n100);background:var(--n25)}
body>.appbar>nav button{color:var(--n700)}body>.appbar>nav button:hover{background:var(--n150)}body>.appbar>nav button.on{background:var(--n0)!important;color:var(--a600)!important;box-shadow:0 1px 3px color-mix(in srgb,var(--n900) 14%,transparent)}
body>.appbar .version-badge{background:transparent;border-color:var(--n300)}body>.appbar>.appbar-tools{background:var(--n25)}footer{background:var(--n25)!important}
.jobs-table{--grp-bg:var(--n100)}.rowactions button{border-color:var(--n200)!important;color:var(--n800)}.rowactions .run-one{color:var(--a600)}`}];
exports.cases=cases;exports.css=c=>T[c.theme]+c.css+FIX;exports.js=c=>c.js;exports.railJs=railJs;exports.NAVI=NAVI;
return exports})();
