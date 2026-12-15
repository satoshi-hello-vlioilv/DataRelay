//! DataRelay の中身（業務の処理）のうち、Rust へ移したもの。窓（Tauri）に依らない。
//!
//! Rust を主にする移行（2.15.0〜。migration/FEASIBILITY.md §14）は、画面の問い合わせ（ルート）を1本ずつここへ移す:
//!   - 窓（desktop/src/router.rs）は、まず `Core::handle` に聞く。答えられれば Rust が返し、答えられなければ Python へ回す
//!   - 移したルートの Python の受け口は、最後の段まで「振る舞いの基準」として残す。tests/test_rust_parity.py が
//!     同じ問い合わせを両方へ送って、答えが同じかを確かめる（`datarelay-core answer` がこの答え口）
//!   - 全部を移し終えたら、Python（サイドカー・pip・Python の検出）を外す
//!
//! 画面の JS は fetch('/api/...') のまま変えない。答えの形（JSON の鍵と値）も Python と同じにする。

pub mod accdb;
pub mod applog;
pub mod axisblock;
pub mod axisnow;
pub mod axisplan;
pub mod board;
pub mod book;
mod bundle;
pub mod casefold;
mod casefold_tables;
mod cleanup;
pub mod commands;
pub mod config;
mod cp932_diff;
mod defaults;
mod defaultsapply;
mod defaultswrite;
pub mod diag;
mod diagworker;
pub mod edits;
pub mod export;
pub mod extract;
mod favicon;
pub mod finish;
pub mod finishvariants;
mod folderquery;
pub mod gates;
pub mod http;
pub mod inspect;
pub mod inspectroutes;
pub mod inspectrun;
pub mod inspecttask;
mod instance;
pub mod jikki;
mod jikkicmp;
pub mod jobrun;
pub mod jobsplit;
pub mod joinplan;
pub mod joinrun;
pub mod lane;
pub mod localcopy;
pub mod localrun;
mod login;
pub mod masters;
pub mod mlang;
pub mod mpreview;
pub mod mqueries;
pub mod naming;
pub mod navi;
mod navidiag;
pub mod naviscan;
pub mod navistatus;
pub mod paths;
pub mod period;
pub mod periodrun;
mod places;
pub mod post;
mod postpreview;
pub mod postrun;
mod poststeps;
pub mod probe;
pub mod publish;
pub mod pychar;
mod pychar_tables;
mod pyish;
mod queryinputs;
pub mod queryrun;
pub mod racers;
pub mod release;
mod releasepub;
mod releaseset;
mod releasestatus;
pub mod releasewatch;
mod residency;
mod restart;
pub mod rnelayout;
mod rnemaster;
pub mod routes;
pub mod rowaxis;
pub mod rowplan;
pub mod runner;
pub mod runs;
mod runsplit;
pub mod schedule;
pub mod scheduler;
pub mod secret;
mod serve;
pub mod settings;
pub mod settings_init;
pub mod shadow;
pub mod shortcut;
#[cfg(windows)]
mod shortcut_win;
pub mod splitbatch;
pub mod splitdata;
pub mod splitfiles;
pub mod splitmerge;
pub mod splitmodel;
pub mod splitpart;
pub mod splitrun;
mod splittrial;
pub mod splittrialrun;
pub mod textread;
mod usersroot;
mod validate;
pub mod variantcond;
pub mod variantfile;
pub mod variants;
pub mod variantscount;
pub mod variantsplit;
pub mod variantsroutes;
pub mod variantsrun;
pub mod version;
pub mod viewer;
pub mod worker;
pub mod writer;

pub use http::{Ask, Reply};
pub use routes::{Core, Peer, ROUTES};
