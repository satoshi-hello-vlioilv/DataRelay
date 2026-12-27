//! 問い合わせの振り分け。順番に確かめ、通った物だけを中身へ渡す:
//!   1. 通してよい相手か（network.rs。ほかの PC から開けるようにしてあり、社内の番号からか）・この画面からの問い合わせか（guard.rs）
//!   2. だれか（session.rs）。鍵つきの URL とログインの頁だけは、だれでも送れる
//!   3. その人の役割でできることか（roles.rs。表に無い物は通さない）
//!
//! 通ったあとの振り分けは、中身の web.rs の部品を使う。
//! 何かを変える操作は、だれがしたかを残す（audit.rs）。

use crate::accounts::{new_password, Account, Accounts, Change};
use crate::audit::Audit;
use crate::files;
use crate::firewall;
use crate::guard::{same, Guard};
use crate::network::{Network, Peer};
use crate::ntlm;
use crate::pages;
use crate::pcs::Pcs;
use crate::places;
use crate::releases::Releases;
use crate::roles::{self, Role, Stop, ROLES};
use crate::session::{Sessions, Who};
use crate::shell;
use crate::startup::Startup;
use crate::take::{self, Want};
use crate::update::{self, Versions};
use crate::words;
use crate::Wish;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, Response};
use datarelay_core::fence::{self, Fence};
use datarelay_core::web::{self, error_reply};
use datarelay_core::writer::moved_on;
use datarelay_core::{handover, paths, usedplaces, Ask, Core, Reply};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// 1 回に受け取る本文の大きさの上限。画面が送る物のうち一番大きいのは、見本のファイルと設定のひとまとめ。
const BODY_LIMIT: usize = 64 * 1024 * 1024;
/// サーバー版だけの画面の部品（利用者・操作の記録・自分の札・サーバーの中のファイルを選ぶ小窓・できたファイルを受け取るボタン・ほかの PC から開く・読み書きできる場所・版を替える）。exe に組み込み、画面を返すときに足す。
const UI_JS: &str = concat!(
    include_str!("../ui/server.js"),
    "\n",
    include_str!("../ui/files.js"),
    "\n",
    include_str!("../ui/take.js"),
    "\n",
    include_str!("../ui/network.js"),
    "\n",
    include_str!("../ui/places.js"),
    "\n",
    include_str!("../ui/handover.js"),
    "\n",
    include_str!("../ui/update.js")
);
const UI_CSS: &str = include_str!("../ui/server.css");
/// ログインの前の人から受け取る大きさの上限
const LOGIN_LIMIT: usize = 8 * 1024;

/// サーバーでそのまま行えない操作。はじめの 3 つ（選ぶ・開く）は、画面の部品（ui/files.js）が送る前に受け取るので、ふつうはここまで来ない。
/// 終わりは、サーバー本体で開いている人の頼みだけを、この手前で受ける。
const NOT_HERE: [&str; 4] = ["/api/pick-file", "/api/pick-folder", "/api/open-path", "/api/shutdown-app"];
const ONLY_THERE: &str = "切り替えは、サーバーの PC の画面で行ってください";
/// サーバーの PC の画面からだけ受け付ける操作と、断るときの文。
/// Navigator のパスワードは、暗号化していない通信に流さない。DLL は、サーバーと同じ権限で動く物なので、離れた所からは選ばせない。
const ONLY_HERE: [(&str, &str); 4] = [
    ("/api/login", "この登録は、サーバーの PC の画面で行ってください（パスワードを、暗号化していない通信に流さないため）。"),
    ("/api/navigator-api/select", DLL_HERE),
    ("/api/navigator-api/search-roots", DLL_HERE),
    ("/api/navigator-api/scan", DLL_HERE),
];
const DLL_HERE: &str = "Navigator API の DLL の場所は、サーバーの PC の画面で変えてください（サーバーと同じ権限で動く物のため）。";

pub struct Site {
    pub program: PathBuf,
    pub core: Arc<Core>,
    pub port: u16,
    pub guard: Guard,
    pub network: Network,
    pub startup: Startup,
    pub versions: Versions,
    /// 公開されている版
    pub releases: Releases,
    /// サーバー本体で開くための鍵（起動のたびに変わる）
    pub key: String,
    pub accounts: Accounts,
    /// サーバーの PC で動かしている人の、Windows のログイン名（サーバー本体で開いた人の名前にする）
    pub owner: String,
    /// 番号から調べた PC の名前
    pub pcs: Pcs,
    pub sessions: Sessions,
    pub audit: Audit,
    /// 窓を出しているか。出しているなら、サーバー本体で開いている人は、窓の前の人だけ（鍵つきの URL を、ほかに出さない）
    pub window: bool,
    /// サーバーを終える（窓なら、確かめてから）。頼めるのは、サーバー本体で開いている人だけ
    pub ask: crate::Window,
    /// 版を替えている途中か
    pub changing: std::sync::Mutex<()>,
    /// サーバー本体として、画面が開いた（自己診断が待つ）
    pub opened: AtomicBool,
    /// 名乗り（GET /api/desktop-status。画面の「アプリ監視」が読む）
    pub info: Value,
}

/// いま使っている人。
struct Person {
    /// 利用者の番号。サーバー本体で開いた人は None
    id: Option<String>,
    name: String,
    role: Role,
    token: String,
    /// どの PC から開いているか
    peer: Peer,
}

/// 通す問い合わせの中身。
struct Call {
    peer: Peer,
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Site {
    /// サーバー本体で開くときの URL（鍵つき）。記録（ログ）には書かない。
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?key={}", self.port, self.key)
    }

    /// クッキーの名前。クッキーはポートを区別しないので、名前にポートを入れて、別のポートで動く物と混ざらないようにする。
    fn cookie_name(&self) -> String {
        format!("datarelay_login_{}", self.port)
    }

    /// 画面の JS からは読めない・よその頁からは送られないクッキー。token が空なら消す。
    fn cookie(&self, token: &str) -> (String, String) {
        let end = if token.is_empty() { "; Max-Age=0" } else { "" };
        ("Set-Cookie".into(), format!("{}={token}; Path=/; HttpOnly; SameSite=Strict{end}", self.cookie_name()))
    }

    /// クッキーの印から、いま使っている人。止められた・消された利用者は None。
    fn person(&self, cookie: Option<&str>, peer: Peer) -> Option<Person> {
        let token = cookie_of(cookie, &self.cookie_name())?;
        match self.sessions.who(&token, Instant::now())? {
            Who::Local => Some(Person { id: None, name: self.owner.clone(), role: Role::Manage, token, peer }),
            Who::Account(id) => {
                let a = self.accounts.get(&id).filter(|a| a.active)?;
                Some(Person { id: Some(id), name: a.name, role: a.role, token, peer })
            }
        }
    }

    /// 許可を待っている人の印か。Some(None) は、断られた（一覧から消えた）人。
    fn waiting(&self, cookie: Option<&str>) -> Option<Option<Account>> {
        match self.sessions.who(&cookie_of(cookie, &self.cookie_name())?, Instant::now())? {
            Who::Local => None,
            Who::Account(id) => match self.accounts.get(&id) {
                Some(a) => a.waiting.then_some(Some(a)),
                None => Some(None),
            },
        }
    }

    fn note(&self, me: &Person, act: &str, target: &str, status: u16) {
        self.mark(&me.name, Some(me.peer), act, target, status);
    }

    /// 操作の記録に残す。どの PC からかは番号で残し、名前は見せるときに添える（いまのうちに調べ始めておく）。
    fn mark(&self, who: &str, from: Option<Peer>, act: &str, target: &str, status: u16) {
        let from = from.map(|p| self.from(p)).unwrap_or_default();
        self.pcs.say(&from);
        if !self.audit.add(&self.core.stamp(), who, &from, act, target, status) {
            self.core.log("ACTIONS_LOG_FAILED 操作の記録を書けませんでした");
        }
    }

    /// 残しておく番号。サーバーの PC の中からなら 127.0.0.1。
    fn from(&self, peer: Peer) -> String {
        if peer.here() {
            HERE.into()
        } else {
            peer.0.to_string()
        }
    }

    /// 残した番号を、PC の名前にして見せる（分からなければ番号）。
    fn pc(&self, from: &str) -> String {
        if from == HERE {
            paths::host_name().unwrap_or_default()
        } else {
            self.pcs.say(from)
        }
    }

    /// 利用者の一覧に、最後に開いた PC の名前を添える。
    fn shown(&self, a: &Account) -> Value {
        let mut v = a.public();
        v["pc"] = json!(self.pc(&a.last_from));
        v
    }

    /// はじめて開いた PC か（申し込みの頁から見せる）。前にここから入ったことが分かる印か番号があれば、ログインの頁から。
    /// 番号を残していなかった版で入った人が居るあいだは、見分けられないので、ログインの頁から。
    fn is_new(&self, peer: Peer, cookie: Option<&str>, query: &str) -> bool {
        let from = self.from(peer);
        let known = |a: &Account| a.last_from == from || a.active && a.last_from.is_empty() && a.has_been_in();
        !peer.here()
            && query != "login"
            && cookie_of(cookie, &self.name_cookie()).is_none()
            && cookie_of(cookie, &self.cookie_name()).is_none()
            && !self.accounts.all().iter().any(known)
    }

    /// 申し込みの頁（GET /first/name）。聞ける相手なら、先に Windows のログイン名を聞いて、入れておく。
    fn first(&self, peer: Peer, head: &HeaderMap) -> Reply {
        let read = |h| text(head, h).unwrap_or("");
        let told = match peer.here() {
            true => ntlm::Told { login: self.owner.clone(), pc: String::new() },
            false if !ntlm::may_ask(read(header::HOST), read(header::USER_AGENT)) => ntlm::Told::default(),
            false => match ntlm::step(text(head, header::AUTHORIZATION)) {
                ntlm::Step::Ask(how) => {
                    // 答えないブラウザーには、この頁の中身がそのまま出る
                    let mut r = pages::join(401, "", &self.pc(&self.from(peer)), "");
                    r.headers.push(("WWW-Authenticate".into(), how));
                    return r;
                }
                ntlm::Step::Told(t) => t,
                ntlm::Step::Unknown => ntlm::Told::default(),
            },
        };
        self.pcs.told(peer.0, &told.pc);
        pages::join(200, &told.login, &self.pc(&self.from(peer)), "")
    }

    /// 申し込む（POST /join）。印を渡しておき、許可されたら、そのまま画面が開く。
    fn join(&self, peer: Peer, form: &[u8]) -> Reply {
        let f = Form::read(form);
        let (name, from) = (f.get("name"), self.from(peer));
        let again = |status, why: &str| pages::join(status, &name, &self.pc(&from), why);
        if let Err(left) = self.sessions.attempt_from(peer.0, Instant::now()) {
            return again(429, &format!("続けて申し込んだため、{left} 秒待ってからもう一度試してください。"));
        }
        match self.accounts.apply(&name, &f.get("password"), &from, &self.core.stamp()) {
            Ok(a) => {
                self.mark(&a.name, Some(peer), "利用を申し込む", "", 200);
                (self.ask)(Wish::Applied(format!("{}（{}）", a.name, self.pc(&from))));
                self.enter(Who::Account(a.id), &a.name)
            }
            Err(why) => again(400, &format!("{why}。")),
        }
    }

    /// 申し込みをやめる（POST /join/cancel）。
    fn leave(&self, peer: Peer, cookie: Option<&str>) -> Reply {
        if let Some(Some(a)) = self.waiting(cookie) {
            if self.accounts.remove(&a.id).is_ok() {
                self.sessions.end_all(&a.id, None);
                self.mark(&a.name, Some(peer), "申し込みをやめる", "", 200);
            }
        }
        self.to_top("", vec![])
    }

    /// ログイン（POST /login。頁のフォームから）。
    fn log_in(&self, peer: Peer, form: &[u8]) -> Reply {
        let f = Form::read(form);
        let (name, password) = (f.get("name"), f.get("password"));
        // 先に送り元で数える。断った分は、パスワードの計算も、記録もしない（足止めと、記録の押し流しを防ぐ）
        let now = Instant::now();
        if let Err(left) = self.sessions.attempt_from(peer.0, now).and_then(|_| self.sessions.attempt(&name, now)) {
            return pages::login(429, &name, &format!("続けて間違えたため、{left} 秒待ってからもう一度試してください。"));
        }
        let found = self.accounts.verify(&name, &password);
        // 名前の欄にパスワードを打ってしまうことがあるので、登録の無い名前は、そのまま残さない
        let known = found.clone().or_else(|| self.accounts.find(&name)).map_or("（登録の無い名前）".to_string(), |a| a.name);
        match found {
            Some(a) => {
                self.sessions.passed(&name);
                self.sessions.passed_from(peer.0);
                self.mark(&known, Some(peer), "ログイン", "", 200);
                if a.active {
                    self.accounts.logged_in(&a.id, &self.from(peer), &self.core.stamp());
                }
                self.enter(Who::Account(a.id), &a.name)
            }
            None => {
                self.mark(&known, Some(peer), "ログイン", "", 401);
                pages::login(401, &name, "名前かパスワードが違います。")
            }
        }
    }

    /// 印を渡して、画面へ送る。
    /// 名前は、このブラウザーに覚えさせる（次のログインで、打たずに済む）。
    fn enter(&self, who: Who, name: &str) -> Reply {
        let token = self.sessions.start(who, Instant::now());
        let kept = format!("{}={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000", self.name_cookie(), web::percent_encode(name));
        self.to_top(&token, if name.is_empty() { vec![] } else { vec![("Set-Cookie".into(), kept)] })
    }

    fn name_cookie(&self) -> String {
        format!("datarelay_name_{}", self.port)
    }

    fn to(&self, at: &str) -> Reply {
        Reply { status: 303, headers: vec![("Location".into(), at.into()), ("Cache-Control".into(), "no-store".into())], body: vec![] }
    }

    /// 画面（/）へ送り直す。鍵やフォームを、履歴・画面の URL に残さない。
    fn to_top(&self, token: &str, more: Vec<(String, String)>) -> Reply {
        let mut headers = vec![("Location".into(), "/".into()), self.cookie(token), ("Cache-Control".into(), "no-store".into())];
        headers.extend(more);
        Reply { status: 303, headers, body: vec![] }
    }

    /// だれか分かったあとの答え（サーバー版の言い方で）。中身は待つ処理をするので、裏の糸で呼ぶ。
    fn answer(&self, me: &Person, c: &Call) -> Reply {
        words::ours(&c.path, self.plain_answer(me, c))
    }

    fn plain_answer(&self, me: &Person, c: &Call) -> Reply {
        let (method, path) = (c.method.as_str(), c.path.as_str());
        if let Some(rest) = path.strip_prefix("/api/server/") {
            return web::dress(self.own(me, c, rest), "server");
        }
        let here_only = |why: &str| web::dress(error_reply(403, "only_here", why), "server");
        if let Some((_, why)) = ONLY_HERE.iter().find(|(p, _)| !c.peer.here() && method == "POST" && *p == path) {
            return here_only(why);
        }
        if (method, path) == ("POST", "/api/shutdown-app") && me.id.is_none() {
            (self.ask)(Wish::Quit);
            return web::dress(Reply::json(200, &json!({"ok": true})), "server");
        }
        if method == "POST" && NOT_HERE.contains(&path) {
            return web::dress(error_reply(501, "not_here", "この操作は、ここからは使えません。"), "server");
        }
        if (method, path) == ("GET", "/api/desktop-status") {
            return web::dress(Reply::json(200, &self.info), "server");
        }
        if let (true, Some(text)) = (method == "GET", ui_part(path)) {
            return web::dress(text, "server");
        }
        if let Some(r) = web::screen(&self.program, method, path, &c.query) {
            if let (true, Some(id)) = (path == "/", me.id.as_deref()) {
                // 許可を待っていた画面が、そのまま始まった人（ログインの頁を通らない）
                if self.accounts.get(id).is_some_and(|a| !a.has_been_in()) {
                    self.accounts.logged_in(id, &self.from(c.peer), &self.core.stamp());
                }
            }
            let r = if path == "/" { with_ui(r, me.role, !c.peer.here(), &crate::splash::over(me.id.is_none())) } else { r };
            return web::dress(r, "server");
        }
        let rule = roles::rule(method, path);
        let role_stop = |why: String| Some(web::dress(error_reply(403, "role", &why), "server"));
        let now = || {
            let ask = Ask { method: "GET", path: "/api/config", query: "", headers: vec![], body: &[] };
            serde_json::from_slice(&self.core.answer(&ask).body).unwrap_or(Value::Null)
        };
        let stop = match &rule {
            None => return web::dress(error_reply(404, "not_found", "ありません。"), "server"),
            Some(r) if me.role < r.role => role_stop(format!("この操作は「{}」から使えます。", r.role.label())),
            Some(_) if me.role == Role::Edit => match roles::beyond_edit(method, path, &c.body, now) {
                Some(Stop::Common(what)) => role_stop(format!("共通設定（{what}）を変えられるのは「{}」だけです。", Role::Manage.label())),
                Some(Stop::Moved(now)) => Some(web::dress(moved_on(now), "server")),
                None => None,
            },
            Some(_) if !c.peer.here() && (method, path) == ("PUT", "/api/config") => roles::beyond_far(&c.body, now).map(|s| match s {
                Stop::Common(_) => here_only(DLL_HERE),
                Stop::Moved(now) => web::dress(moved_on(now), "server"),
            }),
            Some(_) => None,
        };
        let stop = stop.or_else(|| self.twice(method, path, &c.body).map(|why| web::dress(error_reply(409, "twice", &why), "server")));
        let stop =
            stop.or_else(|| self.outside(me, method, path, &c.body, now).map(|why| web::dress(error_reply(400, "place", &why), "server")));
        let act = rule.map_or("", |r| r.act);
        let mut reply = stop.unwrap_or_else(|| {
            let ask = Ask { method, path, query: &c.query, headers: c.headers.clone(), body: &c.body };
            web::dress(self.core.answer(&ask), "core")
        });
        // 画面が 1 秒おきに聞く状態に、設定の版を添える。変わっていたら、画面がほかの人の変更を取り込む（ui/server.js）
        if (method, path) == ("GET", "/api/status") {
            reply.headers.push(("X-DR-Config".into(), datarelay_core::config::current_revision().to_string()));
        }
        if (method, path, me.role) == ("GET", "/api/status", Role::Manage) {
            let waiting = self.accounts.all().iter().filter(|a| a.waiting).count();
            reply.headers.push(("X-DR-Waiting".into(), waiting.to_string()));
        }
        if !act.is_empty() {
            self.note(me, act, &target(path, &c.body), reply.status);
        }
        reply
    }

    /// 自動実行を始める（時刻を決めて、あとで始めるのも同じ）と、デスクトップ版と二重に動くなら、その理由。
    fn twice(&self, method: &str, path: &str, body: &[u8]) -> Option<String> {
        if (method, path) != ("POST", "/api/schedule-pause") {
            return None;
        }
        let sent = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
        let later = sent["paused"] == true;
        if later && sent["until"].as_str().is_none_or(|t| t.trim().is_empty()) {
            return None; // 手で再開するまで止める
        }
        let n = handover::clash(&self.core, later);
        (n > 0).then(|| format!("止めたままにしました。同じ {n} 件の予定が、サーバーの PC のデスクトップ版で動いています。先に、共通設定の「デスクトップ版から移す」を見て、デスクトップ版の自動実行を止めてください"))
    }

    /// サーバー版だけの問い合わせ（/api/server/…）: 自分のこと・利用者の一覧・操作の記録。
    fn own(&self, me: &Person, c: &Call, rest: &str) -> Reply {
        let (method, body) = (c.method.as_str(), c.body.as_slice());
        let sent: Value = if body.is_empty() { json!({}) } else { serde_json::from_slice(body).unwrap_or(Value::Null) };
        let done = |r: Result<Value, String>| match r {
            Ok(v) => Reply::json(200, &v),
            Err(e) => error_reply(400, "refused", &e),
        };
        match (method, rest) {
            ("GET", "me") => {
                if me.id.is_none() {
                    self.opened.store(true, Ordering::SeqCst);
                }
                let can = json!({"run": me.role >= Role::Run, "edit": me.role >= Role::Edit, "manage": me.role >= Role::Manage});
                return Reply::json(
                    200,
                    &json!({"ok": true, "name": me.name, "role": me.role.id(), "role_label": me.role.label(), "local": me.id.is_none(), "pc": self.pc(&self.from(c.peer)), "far": !c.peer.here(), "window": self.window, "can": can}),
                );
            }
            // 窓を通知領域へ隠す（右上の「タスクトレイへ」）。サーバーは動き続ける
            ("POST", "hide") if me.id.is_none() && self.window => {
                (self.ask)(Wish::Hide);
                return Reply::json(200, &json!({"ok": true}));
            }
            ("POST", "password") => return done(self.own_password(me, &sent)),
            ("GET", "outputs") => return done(take::list(&self.core)),
            // 受け取る前の用意（手元へ写す）。受け取れないときの理由を、画面で伝えられるように、受け取り（GET）と分ける
            ("POST", "take") => {
                let word = |k: &str| sent[k].as_str().map(str::to_string);
                let ready = Want::read(word).ok_or("対象を選んでください".to_string()).and_then(|w| take::ready(&self.core, &w));
                return done(ready.map(|r| json!({"ok": true, "name": r.name})));
            }
            ("POST", "files") if me.role >= Role::Edit => return done(self.files(me, &sent)),
            ("POST", "files") => return error_reply(403, "role", &format!("この操作は「{}」から使えます。", Role::Edit.label())),
            _ => {}
        }
        if me.role < Role::Manage {
            return error_reply(403, "role", &format!("この操作は「{}」から使えます。", Role::Manage.label()));
        }
        match (method, rest.split_once('/')) {
            ("GET", None) if rest == "accounts" => {
                let roles: Vec<Value> = ROLES.iter().map(|(_, id, label, note)| json!({"id": id, "label": label, "note": note})).collect();
                let list: Vec<Value> = self.accounts.all().iter().map(|a| self.shown(a)).collect();
                Reply::json(200, &json!({"ok": true, "accounts": list, "roles": roles, "me": me.id}))
            }
            ("GET", None) if rest == "actions" => {
                let mut list = self.audit.last(200);
                for a in &mut list {
                    a["pc"] = json!(self.pc(a["from"].as_str().unwrap_or("")));
                }
                Reply::json(200, &json!({"ok": true, "actions": list}))
            }
            ("GET", None) if rest == "places" => done(places::show(&self.core)),
            ("PUT", None) if rest == "places" => {
                // 開けているあいだに、どこでも読み書きできる形へは戻さない
                let bare = self.network.is_open() && sent["folders"].as_array().is_some_and(Vec::is_empty);
                let made = match bare {
                    true => Err("ほかの PC から開けるようにしているあいだは、場所を 1 つ以上決めておいてください".into()),
                    false => places::decide(&self.core, &sent),
                };
                let kept = made.as_ref().map_or(String::new(), |f| if f.is_empty() { "絞らない".into() } else { f.join("、") });
                self.note(me, "読み書きできる場所を決める", &kept, if made.is_ok() { 200 } else { 400 });
                done(made.and_then(|_| places::show(&self.core)))
            }
            ("GET", None) if rest == "handover" => done(handover::look(&self.core)),
            ("POST", None) if rest == "handover" => {
                let made = handover::bring(&self.core);
                let n = |k: &str| made.as_ref().map_or(0, |v| v[k].as_array().map_or(0, Vec::len));
                let what = format!("対象 追加 {}・置き換え {}", n("added"), n("replaced"));
                self.note(me, "デスクトップ版から持ってくる", &what, if made.is_ok() { 200 } else { 400 });
                done(made)
            }
            ("GET", None) if rest == "network" => Reply::json(200, &self.reach(c)),
            ("PUT", None) if rest == "network" => done(self.open_up(me, c, &sent)),
            ("POST", None) if rest == "network-settings" && c.peer.here() => {
                done(shell::show("ms-settings:network-status").map(|_| json!({"ok": true})))
            }
            // 通す番号の範囲（VPN など）を確かめる・足す・やめる
            ("POST", None) if rest == "network-look" => done(self.network.look(sent["at"].as_str().unwrap_or(""))),
            ("PUT", None) if rest == "network-range" => done(self.let_in(me, c, &sent)),
            ("PUT", None) if rest == "startup" => done(self.start_up(me, c, &sent)),
            ("GET", None) if rest == "update" => {
                let mut now = self.versions.show();
                now["here"] = json!(c.peer.here());
                Reply::json(200, &now)
            }
            ("POST", None) if rest == "update-page" && c.peer.here() => done(shell::show(update::PAGE).map(|_| json!({"ok": true}))),
            ("POST", None) if rest == "update-look" => done(self.look_at(c, &sent)),
            // 足りない仕様書を入れる（?仕様書の番号）
            ("POST", None) if rest == "doc" => {
                let made = datarelay_core::version::put_doc(&self.core, &c.query, body);
                self.note(me, "仕様書を登録する", made.as_deref().unwrap_or(&c.query), if made.is_ok() { 200 } else { 400 });
                done(made.map(|_| json!({"ok": true})))
            }
            ("GET", None) if rest == "update-releases" => done(self.releases.show(c.query == "again")),
            // ほかの PC から届いた物は、公開されている ZIP と同じと分かるまで、置きもしない
            ("POST", None) if rest == "update-drop" => {
                let known = if c.peer.here() { Ok(()) } else { self.releases.known(body) };
                if let Err(why) = &known {
                    self.note(me, "新しい版の ZIP を渡す", why, 400);
                }
                done(known.and_then(|_| self.versions.dropped(body)))
            }
            ("POST", None) if rest == "update" => done(self.change_version(me, c, &sent)),
            ("POST", None) if rest == "accounts" => done(self.add_account(me, &sent)),
            ("PUT", Some(("accounts", id))) => done(self.change_account(me, id, &sent)),
            ("DELETE", Some(("accounts", id))) => done(self.remove_account(me, id)),
            _ => error_reply(404, "not_found", "ありません。"),
        }
    }

    /// ほかの PC から開けるか（いまの様子と、開ける前に済ませること）。
    fn reach(&self, c: &Call) -> Value {
        let mut now = self.network.show();
        now["here"] = json!(c.peer.here());
        now["startup"] = self.startup.show();
        now["places"] = json!(fence::folders().map_or(0, |f| f.len()));
        now["people"] = json!(self.accounts.all().iter().filter(|a| a.active).count());
        now
    }

    /// ほかの PC から開けるようにする・やめる。サーバーの PC の画面からだけ（離れた所から閉じると、自分も戻せなくなる）。
    fn open_up(&self, me: &Person, c: &Call, sent: &Value) -> Result<Value, String> {
        let open = sent["open"].as_bool().ok_or("送られた形が正しくありません")?;
        if !c.peer.here() {
            return Err(ONLY_THERE.into());
        }
        if open && fence::folders().is_none_or(|f| f.is_empty()) {
            return Err("先に「読み書きできる場所」を決めてください".into());
        }
        // 許可を先に足す（あとにすると、Windows が別の確かめを出す）。会社で許可を済ませてあるときは、足さずに進める
        if open && sent["firewall"] == true {
            let made = firewall::allow(self.port, &self.network.ranges());
            self.note(me, "ファイアウォールの許可を足す", "", if made.is_ok() { 200 } else { 400 });
            made?;
        }
        let made = self.network.set(open);
        let act = if open { "ほかの PC から開けるようにする" } else { "ほかの PC から開けないようにする" };
        self.note(me, act, "", if made.is_ok() { 200 } else { 400 });
        made.map(|_| self.reach(c))
    }

    /// 通す番号の範囲を足す・やめる。足したら、Windows の許可の範囲もそろえる（許可がまだ無ければ、ここでは足さない）。
    fn let_in(&self, me: &Person, c: &Call, sent: &Value) -> Result<Value, String> {
        let (at, on) = (sent["at"].as_str().unwrap_or(""), sent["on"].as_bool().ok_or("送られた形が正しくありません")?);
        if !c.peer.here() {
            return Err(ONLY_THERE.into());
        }
        let r = self.network.widen(at, on)?;
        self.note(me, if on { "通す番号の範囲を足す" } else { "通す番号の範囲をやめる" }, &r, 200);
        if on && firewall::look(self.port, &self.network.ranges()).1 {
            let made = firewall::allow(self.port, &self.network.ranges());
            self.note(me, "ファイアウォールの許可を広げる", "", if made.is_ok() { 200 } else { 400 });
            made.map_err(|e| format!("範囲は足しましたが、Windows の許可を広げられませんでした。{e}"))?;
        }
        Ok(self.reach(c))
    }

    /// 自動で起動する・やめる。登録するのは、サーバーを動かしている Windows の利用者の物なので、サーバーの PC の画面からだけ。
    fn start_up(&self, me: &Person, c: &Call, sent: &Value) -> Result<Value, String> {
        let on = sent["on"].as_bool().ok_or("送られた形が正しくありません")?;
        if !c.peer.here() {
            return Err(ONLY_THERE.into());
        }
        let made = self.startup.set(on);
        let act = if on { "サインインしたとき、自動で起動するようにする" } else { "自動の起動をやめる" };
        self.note(me, act, "", if made.is_ok() { 200 } else { 400 });
        made.map(|_| self.reach(c))
    }

    /// 選んだ ZIP の中身のあらまし。
    fn look_at(&self, c: &Call, sent: &Value) -> Result<Value, String> {
        if !c.peer.here() {
            return Err(ONLY_THERE.into());
        }
        self.versions.look(std::path::Path::new(sent["file"].as_str().ok_or("ZIP を選んでください")?))
    }

    /// 新しい版へ替える（公開されている版 release・ZIP の場所 file）・前の版へ戻す（version）。
    /// 試しに起こして動いた物へだけ替え、答えを返してからこのサーバーは終わる。
    fn change_version(&self, me: &Person, c: &Call, sent: &Value) -> Result<Value, String> {
        const NEW: &str = "新しい版へ替える";
        match (sent["release"].as_str(), sent["file"].as_str(), sent["version"].as_str()) {
            (Some(v), None, None) => self.move_to(me, NEW, || self.releases.bring(v).and_then(|zip| self.versions.take_released(v, &zip))),
            (None, Some(zip), None) if c.peer.here() => self.move_to(me, NEW, || self.versions.take_zip(std::path::Path::new(zip))),
            // ほかの PC からは、画面へ落とした物だけ。置いたあとで替わっていないかを、もう一度確かめる
            (None, Some(zip), None) if std::path::Path::new(zip) == self.versions.drop_at() => self.move_to(me, NEW, || {
                let zip = std::fs::read(zip).map_err(|_| "ZIP を、もう一度落としてください")?;
                self.releases.known(&zip).and_then(|_| self.versions.take_zip(&self.versions.drop_at()))
            }),
            (None, Some(_), None) => Err(ONLY_THERE.into()),
            (None, None, Some(v)) => self.move_to(me, "前の版へ戻す", || self.versions.take_kept(v)),
            _ => Err("送られた形が正しくありません".into()),
        }
        .map(|v| json!({"ok": true, "version": v}))
    }

    /// サーバーの PC で起こされた、別のフォルダーの新しい版へ替える（窓が、確かめたあとで呼ぶ）。
    pub fn move_to_folder(&self, exe: &std::path::Path) -> Result<String, String> {
        self.move_to(&self.at_server(), "新しい版へ替える", || self.versions.take_folder(exe))
    }

    /// サーバーの PC の前の人。
    fn at_server(&self) -> Person {
        Person {
            id: None,
            name: self.owner.clone(),
            role: Role::Manage,
            token: String::new(),
            peer: Peer(std::net::Ipv4Addr::LOCALHOST.into()),
        }
    }

    fn move_to(
        &self,
        me: &Person,
        act: &str,
        take: impl FnOnce() -> Result<(String, std::path::PathBuf), String>,
    ) -> Result<String, String> {
        // 二重に押されても、広げている途中のフォルダーを取り合わない
        let _turn = self.changing.try_lock().map_err(|_| "いま、版を替えています。そのままお待ちください")?;
        self.idle()?;
        let made = take();
        // 試しているあいだに、実行が始まっていないか
        let made = made.and_then(|to| self.idle().map(|_| to)).and_then(|(v, exe)| self.versions.leave(&v, &exe).map(|_| v));
        self.note(me, act, made.as_deref().unwrap_or(""), if made.is_ok() { 200 } else { 400 });
        let v = made?;
        self.core.log(&format!("SERVER_SWITCH to={v}"));
        (self.ask)(Wish::Leave);
        Ok(v)
    }

    /// 実行中の対象が無いか（版を替えると、途中の実行が止まってしまう）。
    fn idle(&self) -> Result<(), String> {
        let ask = Ask { method: "GET", path: "/api/residency", query: "", headers: vec![], body: &[] };
        let now: Value = serde_json::from_slice(&self.core.answer(&ask).body).unwrap_or(Value::Null);
        match now["running"] == true || now["queued"].as_u64().unwrap_or(0) > 0 {
            true => Err("実行中の対象があります。終わってから、もう一度押してください".into()),
            false => Ok(()),
        }
    }

    /// できたファイルを渡す（GET /api/server/take?job=…&value=…&format=…）。だれが何を受け取ったかも残す。
    fn take(&self, me: &Person, query: &str) -> Response<Body> {
        let query = query.replace('+', " ");
        let word =
            |k: &str| query.split('&').filter_map(|kv| kv.split_once('=')).find(|(n, _)| *n == k).map(|(_, v)| web::percent_decode(v));
        let made = |r: take::Ready| r.pack().map_err(|_| "ファイルをまとめられませんでした。サーバーの空きを確かめてください".to_string());
        let ready = Want::read(word).ok_or("対象を選んでください".to_string()).and_then(|w| take::ready(&self.core, &w)).and_then(made);
        let name = ready.as_ref().map_or("", |r| r.name.as_str());
        self.note(me, "ファイルを受け取る", name, if ready.is_ok() { 200 } else { 404 });
        ready.map_or_else(|why| respond(refuse(404, &why, true)), |r| r.send())
    }

    /// 使ってよい場所の外を指していれば、その理由。中身へ渡す前に、分かる言葉で断る（読む・公開する直前には、中身がもう一度確かめる）。
    fn outside(&self, me: &Person, method: &str, path: &str, body: &[u8], now: impl Fn() -> Value) -> Option<String> {
        let sent = || serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
        match (method, path) {
            ("PUT", "/api/config") => {
                usedplaces::newly_refused(&self.core, &now(), &sent()).map(|(job, why)| format!("「{job}」を保存できません。{why}"))
            }
            // 書き方を直すついでに、在るかどうかも答える口。管理する人は、共通設定の場所にも使う
            ("POST", "/api/path-convert") if me.role < Role::Manage => {
                let (sent, bases) = (sent(), self.core.bases()?);
                let value = sent["value"].as_str().unwrap_or("").trim();
                let at = match sent["folder"].as_str() {
                    Some(folder) => bases.resolve_in(value, Some(folder)),
                    None => bases.resolve_path(Some(value), None),
                };
                (!value.is_empty()).then(|| fence::check(&at).err()).flatten()
            }
            _ => None,
        }
    }

    /// サーバーの中のフォルダーの中身（files.rs）。場所は、設定に書く形（相対・<PC>・%…%）のままで受け取る。
    /// 編集する人が開けるのは、対象が読み書きできる場所だけ。決めてあれば、その場所を roots で返す（画面の左に並べる）。
    fn files(&self, me: &Person, sent: &Value) -> Result<Value, String> {
        let bases = self.core.bases().ok_or("アプリの場所が分かりません")?;
        let own = Fence::new(&paths::local_root(), &[]);
        let may = |p: &std::path::Path| {
            let p = p.to_string_lossy();
            if me.role >= Role::Manage {
                own.check(&p)
            } else {
                fence::check(&p)
            }
        };
        let roots = fence::folders().unwrap_or_default();
        let at = sent["at"].as_str().unwrap_or("").trim().trim_matches('"');
        let first = roots.iter().find(|r| std::path::Path::new(r).is_dir()).filter(|_| at.is_empty());
        let at = first.cloned().unwrap_or_else(|| bases.resolve_path((!at.is_empty()).then_some(at), None));
        let exts: Vec<String> = sent["exts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect();
        let find = sent["find"].as_str().unwrap_or("").to_lowercase();
        let mut found = files::list(std::path::Path::new(&at), &files::Want { folders: sent["folder"] == true, exts, find }, &may)?;
        found["roots"] = json!(roots);
        // 画面の左に並べる「よく使う場所」。設定に書いた形を、サーバーの道に直して返す
        if let Some(raw) = sent["places"].as_array() {
            found["places"] = raw
                .iter()
                .map(|p| p.as_str().map(|p| bases.resolve_path(Some(p), None)).filter(|p| may(std::path::Path::new(p)).is_ok()))
                .collect();
        }
        Ok(found)
    }

    fn own_password(&self, me: &Person, sent: &Value) -> Result<Value, String> {
        let id = me.id.as_deref().ok_or("サーバー本体で開いているときは、利用者の一覧からパスワードを付け直してください")?;
        let (now, new) = (sent["current"].as_str().unwrap_or(""), sent["new"].as_str().unwrap_or(""));
        let slow = |left| format!("続けて間違えたため、{left} 秒待ってからもう一度試してください");
        self.sessions.attempt(&me.name, Instant::now()).map_err(slow)?;
        if !self.accounts.verify(&me.name, now).is_some_and(|a| a.id == id) {
            return Err("いまのパスワードが違います".into());
        }
        self.sessions.passed(&me.name);
        self.accounts.change(id, Change { password: Some(new.into()), ..Change::default() }, &self.core.stamp())?;
        self.sessions.end_all(id, Some(&me.token));
        self.note(me, "自分のパスワードを変える", "", 200);
        Ok(json!({"ok": true}))
    }

    fn add_account(&self, me: &Person, sent: &Value) -> Result<Value, String> {
        let role = sent["role"].as_str().and_then(Role::parse).ok_or("役割を選んでください")?;
        // パスワードを送ってこなければ、ここで作って、この 1 回だけ返す
        let made = sent["password"].is_null().then(new_password);
        let password = made.as_deref().or(sent["password"].as_str()).unwrap_or("");
        let a = self.accounts.add(sent["name"].as_str().unwrap_or(""), role, password, &self.core.stamp())?;
        self.note(me, "利用者を追加", &format!("{}（{}）", a.name, a.role.label()), 200);
        Ok(json!({"ok": true, "account": self.shown(&a), "password": made}))
    }

    fn change_account(&self, me: &Person, id: &str, sent: &Value) -> Result<Value, String> {
        let before = self.accounts.get(id).ok_or("この利用者は、もう登録されていません")?;
        let word = |k: &str| sent.get(k).filter(|v| !v.is_null()).map(|v| v.as_str().ok_or("送られた形が正しくありません"));
        let made = (sent["new_password"] == true).then(new_password);
        let c = Change {
            name: word("name").transpose()?.map(str::to_string),
            role: word("role").transpose()?.map(|r| Role::parse(r).ok_or("役割を選んでください")).transpose()?,
            active: sent.get("active").filter(|v| !v.is_null()).map(|v| v.as_bool().ok_or("送られた形が正しくありません")).transpose()?,
            password: made.clone().or(word("password").transpose()?.map(str::to_string)),
        };
        // 自分を締め出さない（最後の 1 人が自分の役割を下げると、だれも管理できなくなる）
        if me.id.as_deref() == Some(id) && (c.role.is_some_and(|r| r != before.role) || c.active == Some(false)) {
            return Err("自分の役割を下げる・自分を止めることはできません。ほかの管理する人か、サーバー本体で行ってください".into());
        }
        let new_password = c.password.is_some();
        let a = self.accounts.change(id, c, &self.core.stamp())?;
        if new_password || !a.active {
            self.sessions.end_all(id, Some(&me.token));
        }
        let mut what = vec![];
        if a.name != before.name {
            what.push(format!("名前 {} → {}", before.name, a.name));
        }
        if a.role != before.role {
            what.push(format!("役割 {} → {}", before.role.label(), a.role.label()));
        }
        if before.waiting && a.active {
            let who = if a.name == a.login { a.name.clone() } else { format!("{}（{}）", a.name, a.login) };
            self.note(me, "申し込みを許可", &format!("{who}: {}", a.role.label()), 200);
            return Ok(json!({"ok": true, "account": self.shown(&a)}));
        }
        if a.active != before.active {
            what.push(if a.active { "使えるように戻す".into() } else { "止める".into() });
        }
        if new_password {
            what.push("パスワードを付け直す".into());
        }
        if !what.is_empty() {
            self.note(me, "利用者を直す", &format!("{}: {}", a.name, what.join("・")), 200);
        }
        Ok(json!({"ok": true, "account": self.shown(&a), "password": made}))
    }

    fn remove_account(&self, me: &Person, id: &str) -> Result<Value, String> {
        if me.id.as_deref() == Some(id) {
            return Err("自分を消すことはできません。ほかの管理する人か、サーバー本体で行ってください".into());
        }
        let a = self.accounts.remove(id)?;
        // 断られた人の印は残す（次に開いたときに、断られたと伝える）
        if !a.waiting {
            self.sessions.end_all(id, None);
        }
        self.note(me, if a.waiting { "申し込みを断る" } else { "利用者を消す" }, &a.name, 200);
        Ok(json!({"ok": true}))
    }
}

/// サーバー版だけの画面の部品（/server/ui.js・/server/ui.css）。
fn ui_part(path: &str) -> Option<Reply> {
    let (kind, text) = match path {
        "/server/ui.js" => ("text/javascript; charset=utf-8", UI_JS),
        "/server/ui.css" => ("text/css; charset=utf-8", UI_CSS),
        _ => return None,
    };
    let headers = vec![("Content-Type".into(), kind.into()), ("Cache-Control".into(), "no-cache".into())];
    Some(Reply { status: 200, headers, body: text.as_bytes().to_vec() })
}

/// 画面に、サーバー版の部品と、この人の役割・ほかの PC から開いているかを足す。役割を先に書いておくので、使えない操作が一瞬見えることもない。
fn with_ui(mut r: Reply, role: Role, far: bool, splash: &str) -> Reply {
    if r.status == 200 {
        let html = String::from_utf8_lossy(&r.body)
            .replacen("</head>", "<link rel=\"stylesheet\" href=\"/server/ui.css\"></head>", 1)
            .replacen("<body", &format!("<body data-sv-role=\"{}\"{}", role.id(), if far { " data-sv-far" } else { "" }), 1);
        // 起動画面は、本画面の中身より先に置く（読み込みの途中の画面を見せない）
        let html = match html.find("<body").and_then(|i| Some(i + html[i..].find('>')? + 1)) {
            Some(i) => format!("{}{splash}{}", &html[..i], &html[i..]),
            None => html,
        };
        let html = match html.rfind("</body>") {
            Some(i) => format!("{}<script src=\"/server/ui.js\"></script>{}", &html[..i], &html[i..]),
            None => html,
        };
        r.body = html.into_bytes();
        r.headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-length") && !k.eq_ignore_ascii_case("etag"));
    }
    r
}

/// 記録に残す相手。まとめて行う操作は本文で相手を選ぶので、その番号を足す（ほかの中身は残さない）。
fn target(path: &str, body: &[u8]) -> String {
    let sent: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let ids: Vec<&str> = sent["job_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let more = if ids.len() > 20 { format!(" ほか {} 件", ids.len() - 20) } else { String::new() };
    [path.to_string(), ids.iter().take(20).copied().collect::<Vec<_>>().join(",") + &more].join(" ").trim_end().to_string()
}

/// サーバーの PC の中から、を表す番号
const HERE: &str = "127.0.0.1";

/// サーバーの PC で動かしている人の、Windows のログイン名。
pub fn owner() -> String {
    Some(paths::logon_name(&paths::real_env)).filter(|n| !n.is_empty()).unwrap_or_else(|| "サーバー本体".into())
}

fn cookie_of(cookie: Option<&str>, name: &str) -> Option<String> {
    cookie?.split(';').filter_map(|kv| kv.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
}

/// 頁のフォームから届いた欄。
struct Form(String);

impl Form {
    fn read(body: &[u8]) -> Form {
        Form(String::from_utf8_lossy(body).replace('+', " "))
    }

    fn get(&self, k: &str) -> String {
        let mut all = self.0.split('&').filter_map(|kv| kv.split_once('='));
        all.find(|(n, _)| *n == k).map(|(_, v)| web::percent_decode(v)).unwrap_or_default()
    }
}

fn text(h: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    h.get(name)?.to_str().ok()
}

fn respond(r: Reply) -> Response<Body> {
    let b = r.headers.iter().fold(Response::builder().status(r.status), |b, (k, v)| b.header(k.as_str(), v.as_str()));
    b.body(Body::from(r.body)).unwrap_or_else(|_| Response::builder().status(500).body(Body::empty()).unwrap_or_default())
}

/// 断る答え。画面を開こうとしたのなら読める頁で、API なら JSON で返す。
fn refuse(status: u16, message: &str, api: bool) -> Reply {
    if api {
        web::dress(error_reply(status, "refused", message), "server")
    } else {
        pages::refused(status, message)
    }
}

/// 裏の糸で行う（パスワードの計算・抽出の問い合わせは待つので、通信の係を止めない）。
async fn aside(api: bool, f: impl FnOnce() -> Reply + Send + 'static) -> Response<Body> {
    respond(tokio::task::spawn_blocking(f).await.unwrap_or_else(|_| refuse(500, "処理が途中で止まりました。", api)))
}

pub async fn handle(State(site): State<Arc<Site>>, ConnectInfo(peer): ConnectInfo<Peer>, req: Request) -> Response<Body> {
    let (parts, body) = req.into_parts();
    let (method, path) = (parts.method.as_str().to_string(), parts.uri.path().to_string());
    let query = parts.uri.query().unwrap_or("").to_string();
    let api = path.starts_with("/api/");
    if let Err(why) = site.network.check(peer, || site.core.stamp()) {
        return respond(refuse(403, why, api));
    }
    if let Err((status, why)) = site.guard.check(&method, text(&parts.headers, header::HOST), text(&parts.headers, header::ORIGIN)) {
        return respond(refuse(status, why, api));
    }
    if let (true, Some(k)) = (method == "GET" && path == "/", query.split('&').find_map(|kv| kv.strip_prefix("key="))) {
        // サーバー本体として開けるのは、サーバーの PC の中からだけ
        if !same(k, &site.key) || !peer.here() {
            return respond(refuse(
                401,
                "鍵が違います。サーバーを起こしたときに出た URL で開き直してください（URL は起動のたびに変わります）。",
                false,
            ));
        }
        site.note(&site.at_server(), "鍵で開く", "", 200);
        return respond(site.enter(Who::Local, ""));
    }
    if (method.as_str(), path.as_str()) == ("POST", "/login") {
        let Ok(form) = axum::body::to_bytes(body, LOGIN_LIMIT).await else { return respond(refuse(413, TOO_LARGE, false)) };
        return aside(false, move || site.log_in(peer, &form)).await;
    }
    if (method.as_str(), path.as_str()) == ("POST", "/join") {
        let Ok(form) = axum::body::to_bytes(body, LOGIN_LIMIT).await else { return respond(refuse(413, TOO_LARGE, false)) };
        return aside(false, move || site.join(peer, &form)).await;
    }
    let cookie = text(&parts.headers, header::COOKIE);
    if (method.as_str(), path.as_str()) == ("POST", "/join/cancel") {
        return respond(site.leave(peer, cookie));
    }
    if (method.as_str(), path.as_str()) == ("GET", "/first/name") {
        return respond(site.first(peer, &parts.headers));
    }
    let me = site.person(cookie, peer).filter(|p| p.id.is_some() || peer.here());
    let Some(me) = me else {
        return respond(match api {
            true => web::dress(error_reply(401, "login", "ログインし直してください。"), "server"),
            false if site.is_new(peer, cookie, &query) => site.to("/first/name"),
            false => match site.waiting(cookie) {
                Some(Some(a)) => pages::waiting(&a.name, &site.pc(&a.last_from)),
                Some(None) => pages::login(401, "", "申し込みは、許可されませんでした。心当たりがなければ、管理する人に聞いてください。"),
                None => pages::login(401, &web::percent_decode(&cookie_of(cookie, &site.name_cookie()).unwrap_or_default()), ""),
            },
        });
    };
    if (method.as_str(), path.as_str()) == ("POST", "/logout") {
        site.sessions.end(&me.token);
        site.note(&me, "ログアウト", "", 200);
        return respond(site.to_top("", vec![]));
    }
    if (method.as_str(), path.as_str()) == ("GET", "/api/server/take") {
        let given = tokio::task::spawn_blocking(move || site.take(&me, &query)).await;
        return given.unwrap_or_else(|_| respond(refuse(500, "処理が途中で止まりました。", true)));
    }
    let Ok(body) = axum::body::to_bytes(body, BODY_LIMIT).await else { return respond(refuse(413, TOO_LARGE, api)) };
    // ログインの印の入ったクッキーは、中身には渡さない
    let headers = parts
        .headers
        .iter()
        .filter(|(k, _)| **k != header::COOKIE)
        .filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string())))
        .collect();
    let call = Call { peer, method, path, query, headers, body: body.to_vec() };
    aside(api, move || site.answer(&me, &call)).await
}

const TOO_LARGE: &str = "送られた物が大きすぎるか、途中で切れました。";

/// 名乗り。画面の「アプリ監視」が読む。
pub fn info(version: &str, started: &str, program: &std::path::Path, exe: &std::path::Path) -> Value {
    json!({"pid": std::process::id(), "shell": "server", "shell_version": env!("CARGO_PKG_VERSION"), "version": version, "started": started,
           "program": program, "exe": exe})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_that_breaks_is_answered_and_the_next_one_works() {
        let io = tokio::runtime::Builder::new_multi_thread().build().unwrap();
        let broken = io.block_on(aside(true, || panic!("試し")));
        let next = io.block_on(aside(true, || Reply::json(200, &json!({"ok": true}))));
        assert_eq!((broken.status().as_u16(), next.status().as_u16()), (500, 200));
    }
}
