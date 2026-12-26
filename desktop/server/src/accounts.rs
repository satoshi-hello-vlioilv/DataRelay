//! 利用者（名前・役割・パスワード）。置き場の `accounts.json` に持つ。
//!
//! パスワードは Argon2id で、元に戻せない形にして持つ。さらに、このサーバーだけの秘密（pepper）を混ぜる。秘密は
//! 接続情報と同じ「資格情報マネージャー」に置くので、`accounts.json` だけを読まれても、手元で当てて調べることができない
//! （編集する人は、テキストの下読みなどでサーバーの中のファイルを読めるため）。
//! 秘密が失われたら、だれもログインできなくなる。サーバー本体で開いて、パスワードを付け直せばよい。

use crate::roles::Role;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use datarelay_core::secret::Vault;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const PASSWORD_MIN: usize = 8;
const PASSWORD_MAX: usize = 256;
const NAME_MAX: usize = 40;
/// 許可を待てる人の数（でたらめな申し込みで、一覧を埋めさせない）
const WAITING_MAX: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub role: Role,
    /// 止めている利用者は false（記録に名前を残したまま、入れなくする）
    pub active: bool,
    hash: String,
    created_at: String,
    updated_at: String,
    /// 最後にログインした日時（まだなら空）
    last_login: String,
    /// 最後に開いた PC の番号（まだなら空）
    pub last_from: String,
    /// 本人が申し込んで、管理する人の許可を待っている（まだ入れない）
    pub waiting: bool,
    /// 本人が申し込んだときの名前（管理する人が足したなら空）。一覧の名前を直しても、この名前でもログインできる
    pub login: String,
}

impl Account {
    /// ログインしたことがあるか。
    pub fn has_been_in(&self) -> bool {
        !self.last_login.is_empty()
    }

    /// 画面へ返す形（パスワードに関わる物は返さない）。
    pub fn public(&self) -> Value {
        json!({"id": self.id, "name": self.name, "role": self.role.id(), "role_label": self.role.label(), "active": self.active,
               "created_at": self.created_at, "updated_at": self.updated_at, "last_login": self.last_login,
               "last_from": self.last_from, "waiting": self.waiting, "login": self.login})
    }

    fn stored(&self) -> Value {
        json!({"id": self.id, "name": self.name, "role": self.role.id(), "active": self.active, "password": self.hash,
               "created_at": self.created_at, "updated_at": self.updated_at, "last_login": self.last_login,
               "last_from": self.last_from, "waiting": self.waiting, "login": self.login})
    }

    fn read(v: &Value) -> Option<Account> {
        let s = |k: &str| v[k].as_str().map(str::to_string);
        Some(Account {
            id: s("id")?,
            name: s("name")?,
            role: Role::parse(v["role"].as_str()?)?,
            active: v["active"].as_bool()?,
            hash: s("password")?,
            created_at: s("created_at").unwrap_or_default(),
            updated_at: s("updated_at").unwrap_or_default(),
            last_login: s("last_login").unwrap_or_default(),
            last_from: s("last_from").unwrap_or_default(),
            waiting: v["waiting"] == true,
            login: s("login").unwrap_or_default(),
        })
    }
}

/// 直す所（None はそのまま）。
#[derive(Default)]
pub struct Change {
    pub name: Option<String>,
    pub role: Option<Role>,
    pub active: Option<bool>,
    pub password: Option<String>,
}

pub struct Accounts {
    file: PathBuf,
    pepper: Vec<u8>,
    list: Mutex<Vec<Account>>,
    /// パスワードの計算は 1 つずつ（1 回に約 19MB を使うので、いちどに大勢が試しても膨らまないように）
    turn: Mutex<()>,
}

type Done<T> = Result<T, String>;

impl Accounts {
    pub fn open(home: &Path, vault: &Vault) -> Done<Accounts> {
        let file = home.join("accounts.json");
        let list = match std::fs::read(&file) {
            Ok(b) => serde_json::from_slice::<Value>(&b)
                .ok()
                .and_then(|v| v["accounts"].as_array()?.iter().map(Account::read).collect::<Option<Vec<_>>>())
                .ok_or_else(|| format!("利用者の一覧が壊れています。控えから戻すか、別の場所へ移してください: {}", file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("利用者の一覧を読めません（{}）: {e}", file.display())),
        };
        Ok(Accounts { file, pepper: pepper(vault)?, list: Mutex::new(list), turn: Mutex::new(()) })
    }

    pub fn all(&self) -> Vec<Account> {
        self.lock().clone()
    }

    pub fn get(&self, id: &str) -> Option<Account> {
        self.lock().iter().find(|a| a.id == id).cloned()
    }

    pub fn add(&self, name: &str, role: Role, password: &str, now: &str) -> Done<Account> {
        let a = self.made(name, role, password, now)?;
        self.edit(|list| {
            unused(list, &a.name, "")?;
            list.push(a.clone());
            Ok(a.clone())
        })
    }

    /// 本人の申し込みを足す。管理する人が許可する（change の active）まで、入れない。
    pub fn apply(&self, name: &str, password: &str, from: &str, now: &str) -> Done<Account> {
        // 数を先に見る（いっぱいのときに、パスワードの計算をさせない）
        let full = |list: &[Account]| match list.iter().filter(|a| a.waiting).count() < WAITING_MAX {
            true => Ok(()),
            false => {
                Err("申し込みがたまっています。管理する人に、許可するか断るかしてもらってから、もう一度申し込んでください".to_string())
            }
        };
        full(&self.lock())?;
        let made = self.made(name, Role::View, password, now)?;
        let a = Account { active: false, waiting: true, login: made.name.clone(), last_from: from.into(), ..made };
        self.edit(|list| {
            full(list)?;
            unused(list, &a.name, "").map_err(|_| "この名前は使われています。別の名前にするか、下からログインしてください".to_string())?;
            list.push(a.clone());
            Ok(a.clone())
        })
    }

    fn made(&self, name: &str, role: Role, password: &str, now: &str) -> Done<Account> {
        Ok(Account {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name: good_name(name)?,
            role,
            active: true,
            hash: self.hash(password)?,
            created_at: now.into(),
            updated_at: now.into(),
            last_login: String::new(),
            last_from: String::new(),
            waiting: false,
            login: String::new(),
        })
    }

    pub fn change(&self, id: &str, c: Change, now: &str) -> Done<Account> {
        let name = c.name.as_deref().map(good_name).transpose()?;
        let hash = c.password.as_deref().map(|p| self.hash(p)).transpose()?;
        self.edit(|list| {
            if let Some(n) = &name {
                unused(list, n, id)?;
            }
            let a = list.iter_mut().find(|a| a.id == id).ok_or(GONE)?;
            if let Some(n) = name {
                a.name = n;
            }
            if let Some(h) = hash {
                a.hash = h;
            }
            a.role = c.role.unwrap_or(a.role);
            a.active = c.active.unwrap_or(a.active);
            a.waiting &= !a.active;
            a.updated_at = now.into();
            Ok(a.clone())
        })
    }

    /// ログインした日時と PC の番号を残す。残せなくても、ログインは通す（記録のためだけの物なので）。
    pub fn logged_in(&self, id: &str, from: &str, now: &str) {
        let _ = self.edit(|list| {
            let a = list.iter_mut().find(|a| a.id == id).ok_or(GONE)?;
            (a.last_login, a.last_from) = (now.into(), from.into());
            Ok(())
        });
    }

    pub fn remove(&self, id: &str) -> Done<Account> {
        self.edit(|list| {
            let i = list.iter().position(|a| a.id == id).ok_or(GONE)?;
            Ok(list.remove(i))
        })
    }

    /// 名前とパスワードが合えば、その利用者（許可を待っている人も）。止めている・居ない・違うは、外から見分けられないように同じ None・同じ手間にする。
    pub fn verify(&self, name: &str, password: &str) -> Option<Account> {
        let found = self.find(name).filter(|a| a.active || a.waiting);
        let hash = found.as_ref().map_or(NOBODY, |a| a.hash.as_str());
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let ok = password.len() <= PASSWORD_MAX * 4
            && PasswordHash::new(hash).is_ok_and(|h| self.engine().is_ok_and(|e| e.verify_password(password.as_bytes(), &h).is_ok()));
        found.filter(|_| ok)
    }

    pub fn find(&self, name: &str) -> Option<Account> {
        let key = fold(name);
        let list = self.lock();
        list.iter().find(|a| fold(&a.name) == key).or_else(|| list.iter().find(|a| !a.login.is_empty() && fold(&a.login) == key)).cloned()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Account>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 写しを直し、ファイルに書けてから、持っている物を入れ替える（書けなければ何も変わらない）。
    fn edit<T>(&self, f: impl FnOnce(&mut Vec<Account>) -> Done<T>) -> Done<T> {
        let mut now = self.lock();
        let mut next = now.clone();
        let out = f(&mut next)?;
        let text = serde_json::to_vec_pretty(&json!({"accounts": next.iter().map(Account::stored).collect::<Vec<_>>()}))
            .map_err(|e| e.to_string())?;
        let tmp = self.file.with_extension("tmp");
        let write = || -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            std::io::Write::write_all(&mut f, &text)?;
            f.sync_all()?;
            std::fs::rename(&tmp, &self.file)
        };
        write().map_err(|e| format!("利用者の一覧を保存できません（{}）: {e}", self.file.display()))?;
        *now = next;
        Ok(out)
    }

    fn engine(&self) -> Done<Argon2<'_>> {
        Argon2::new_with_secret(&self.pepper, Algorithm::Argon2id, Version::V0x13, Params::default()).map_err(|e| e.to_string())
    }

    fn hash(&self, password: &str) -> Done<String> {
        let n = password.chars().count();
        if n < PASSWORD_MIN {
            return Err(format!("パスワードは {PASSWORD_MIN} 文字以上にしてください"));
        }
        if n > PASSWORD_MAX {
            return Err(format!("パスワードは {PASSWORD_MAX} 文字までにしてください"));
        }
        let salt = SaltString::encode_b64(uuid::Uuid::new_v4().as_bytes()).map_err(|e| e.to_string())?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        self.engine()?.hash_password(password.as_bytes(), &salt).map(|h| h.to_string()).map_err(|e| e.to_string())
    }
}

const GONE: &str = "この利用者は、もう登録されていません";
/// 居ない利用者のときに比べる相手（どのパスワードとも合わない）。手間を本物と同じにするためだけに使う。
const NOBODY: &str = "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

/// 最初に渡すパスワード。口で伝えても書き写しても間違えにくいよう、紛らわしい字（0 と o・1 と l と i・u と v）を使わず、4 字ずつ区切る。
/// 28 字から 12 字で、およそ 58 ビット。
pub fn new_password() -> String {
    const LETTERS: &[u8; 28] = b"abcdefghjkmnpqrstwxyz3456789";
    let mut out = String::new();
    while out.len() < 14 {
        for (i, b) in uuid::Uuid::new_v4().into_bytes().into_iter().enumerate() {
            // UUID の 6・8 番目は決まったビットを含むので使わない。28 で割り切れる所までだけを使う（字の出やすさを偏らせない）
            if out.len() < 14 && i != 6 && i != 8 && b < 252 {
                if out.len() % 5 == 4 {
                    out.push('-');
                }
                out.push(LETTERS[usize::from(b) % 28] as char);
            }
        }
    }
    out
}

/// 名前の比べ方（大文字と小文字・前後の空白を区別しない。似た名前の 2 人を作らせない）。
fn fold(name: &str) -> String {
    name.trim().to_lowercase()
}

fn good_name(name: &str) -> Done<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("名前を入れてください".into());
    }
    if n.chars().count() > NAME_MAX || n.chars().any(char::is_control) {
        return Err(format!("名前は {NAME_MAX} 文字までの、ふつうの文字にしてください"));
    }
    Ok(n.into())
}

fn unused(list: &[Account], name: &str, but: &str) -> Done<()> {
    match list.iter().find(|a| a.id != but && [&a.name, &a.login].iter().any(|n| fold(n) == fold(name))) {
        Some(_) => Err(format!("「{}」は、すでに使われています", name.trim())),
        None => Ok(()),
    }
}

/// このサーバーだけの秘密。無ければ作って置く。
fn pepper(vault: &Vault) -> Done<Vec<u8>> {
    let say = |e: String| format!("パスワードを守るための秘密を扱えません: {e}");
    if let Some(v) = vault.load().map_err(say)? {
        return v["pepper"].as_str().filter(|s| s.len() >= 32).map(|s| s.as_bytes().to_vec()).ok_or_else(|| say("形が違います".into()));
    }
    let p = crate::guard::secret();
    vault.save(&Map::from_iter([("pepper".to_string(), json!(p))])).map_err(say)?;
    Ok(p.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(PathBuf);
    impl Home {
        fn new(name: &str) -> Home {
            let d = std::env::temp_dir().join(format!("dr-accounts-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Home(d)
        }
        fn open(&self) -> Accounts {
            Accounts::open(&self.0, &Vault::File(self.0.join("pepper.json"))).unwrap()
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn people_are_kept_and_passwords_are_not() {
        let h = Home::new("keep");
        let a = h.open();
        let p = a.add(" 山田 ", Role::Edit, "ひみつの言葉です1", "t1").unwrap();
        assert_eq!((p.name.as_str(), p.role, p.active), ("山田", Role::Edit, true));
        let text = std::fs::read_to_string(h.0.join("accounts.json")).unwrap();
        assert!(text.contains("$argon2id$") && !text.contains("ひみつ"));
        assert!(p.public().get("password").is_none() && !p.public().to_string().contains("argon2"));
        let again = h.open();
        assert_eq!(again.all(), a.all(), "起こし直しても残る");
        assert_eq!(again.verify("山田", "ひみつの言葉です1").map(|x| x.id), Some(p.id.clone()));
        again.logged_in(&p.id, "10.0.0.5", "t9");
        assert_eq!(h.open().get(&p.id).map(|x| x.last_login), Some("t9".into()));
        assert!(again.verify("山田", "ひみつの言葉です2").is_none() && again.verify("居ない人", "ひみつの言葉です1").is_none());
    }

    #[test]
    fn the_list_alone_does_not_open_the_door() {
        let h = Home::new("pepper");
        h.open().add("a", Role::View, "password-1", "t").unwrap();
        std::fs::remove_file(h.0.join("pepper.json")).unwrap();
        assert!(h.open().verify("a", "password-1").is_none(), "秘密が違えば、正しいパスワードでも合わない");
    }

    #[test]
    fn changes_take_effect_and_mistakes_change_nothing() {
        let h = Home::new("change");
        let a = h.open();
        let x = a.add("Tanaka", Role::View, "password-1", "t").unwrap();
        let y = a.add("suzuki", Role::View, "password-2", "t").unwrap();
        for (name, pw, word) in [
            ("tanaka", "password-3", "すでに"),
            ("", "password-3", "名前"),
            ("新人", "short", "8 文字以上"),
            ("改\n行", "password-3", "ふつうの文字"),
        ] {
            assert!(a.add(name, Role::View, pw, "t").unwrap_err().contains(word), "{name}");
        }
        assert!(a.change(&y.id, Change { name: Some("TANAKA".into()), ..Change::default() }, "t").is_err());
        assert_eq!(a.all().len(), 2);
        let c = Change { name: Some("tanaka".into()), role: Some(Role::Manage), password: Some("password-9".into()), ..Change::default() };
        assert_eq!(a.change(&x.id, c, "t2").map(|p| (p.name, p.role)), Ok(("tanaka".into(), Role::Manage)), "自分の名前の書き直しはできる");
        assert!(a.verify("tanaka", "password-1").is_none() && a.verify("Tanaka ", "password-9").is_some());
        a.change(&x.id, Change { active: Some(false), ..Change::default() }, "t3").unwrap();
        assert!(a.verify("tanaka", "password-9").is_none(), "止めた利用者は入れない");
        a.remove(&x.id).unwrap();
        assert!(a.remove(&x.id).is_err() && a.get(&x.id).is_none());
    }

    #[test]
    fn given_passwords_are_easy_to_hand_over() {
        let p = new_password();
        assert_eq!(p.split('-').map(str::len).collect::<Vec<_>>(), [4, 4, 4], "{p}");
        assert!(p.chars().all(|c| c == '-' || (c.is_ascii_alphanumeric() && !"0o1liuv".contains(c))), "{p}");
        assert_ne!(p, new_password());
        assert!(p.chars().count() >= PASSWORD_MIN);
    }

    #[test]
    fn a_broken_list_stops_the_start() {
        let h = Home::new("broken");
        std::fs::write(h.0.join("accounts.json"), "{\"accounts\":[{\"id\":1}]}").unwrap();
        let e = Accounts::open(&h.0, &Vault::File(h.0.join("pepper.json"))).err().unwrap();
        assert!(e.contains("壊れています"), "黙って空から始めない: {e}");
    }
}
