//! ログインの状態。だれが、いつから使っているか。プロセスの中だけに持つ（サーバーを起こし直すと、全員がログインし直す）。
//!
//! 印（トークン）はブラウザーのクッキーが持つ。役割はここに持たず、問い合わせのたびに利用者の一覧を見る
//! （役割を変える・止めると、次の問い合わせから効く）。

use crate::guard::secret;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 使わないまま置いたら切れる長さ
const IDLE: Duration = Duration::from_secs(12 * 3600);
/// 使い続けていても、いちど切る長さ
const LIFE: Duration = Duration::from_secs(7 * 24 * 3600);
/// 続けて間違えてよい回数と、そのあと待たせる長さ
const TRIES: u32 = 5;
/// 同じ PC（番号）から、名前を替えながら続けて間違えてよい回数。大勢が 1 台を分け合っていても、ふだんは届かない数にする
const TRIES_FROM: u32 = 20;
const WAIT: Duration = Duration::from_secs(60);
/// 間違いを覚えておく名前・番号の数の上限（でたらめな名前を送り続けられても膨らまない）
const NAMES: usize = 1000;

#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    /// サーバー本体で、起動のときに出る鍵つきの URL から開いた人
    Local,
    /// ログインした利用者（id）
    Account(String),
}

struct Open {
    who: Who,
    born: Instant,
    seen: Instant,
}

#[derive(Default)]
pub struct Sessions {
    open: Mutex<HashMap<String, Open>>,
    /// 名前ごとの間違い（1 人のパスワードを当てさせない）
    missed: Mutex<Missed>,
    /// 番号ごとの間違い（名前を替えながらの試し・大量に送りつけての足止めを止める）
    missed_from: Mutex<Missed>,
}

/// 続けて間違えた回数と、最後に試した時刻。
#[derive(Default)]
struct Missed(HashMap<String, (u32, Instant)>);

impl Missed {
    /// 試した回数を数える。上限まで間違えていたら、待つ長さ（秒）を返して試させない。
    fn attempt(&mut self, key: String, tries: u32, now: Instant) -> Result<(), u64> {
        let map = &mut self.0;
        map.retain(|_, (_, last)| now.saturating_duration_since(*last) < WAIT);
        if let Some((_, last)) = map.get(&key).filter(|(n, _)| *n >= tries) {
            return Err((WAIT - now.saturating_duration_since(*last)).as_secs().max(1));
        }
        if map.len() >= NAMES && !map.contains_key(&key) {
            // いっぱいなら、間違いの少ない古い物から忘れる（たくさん間違えている物を、押し出させない）
            if let Some(least) = map.iter().min_by_key(|(_, m)| **m).map(|(k, _)| k.clone()) {
                map.remove(&least);
            }
        }
        let m = map.entry(key).or_insert((0, now));
        *m = (m.0 + 1, now);
        Ok(())
    }
}

impl Sessions {
    pub fn start(&self, who: Who, now: Instant) -> String {
        let token = secret();
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        open.retain(|_, o| alive(o, now));
        open.insert(token.clone(), Open { who, born: now, seen: now });
        token
    }

    /// 印の持ち主。使ったので、置いておける長さを延ばす。
    pub fn who(&self, token: &str, now: Instant) -> Option<Who> {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let o = open.get_mut(token).filter(|o| alive(o, now))?;
        o.seen = now;
        Some(o.who.clone())
    }

    pub fn end(&self, token: &str) {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).remove(token);
    }

    /// この利用者のログインを、すべて終わらせる（パスワードを変えた・止めた・消した）。keep はいまの画面の印（残す）。
    pub fn end_all(&self, id: &str, keep: Option<&str>) {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        open.retain(|t, o| o.who != Who::Account(id.into()) || Some(t.as_str()) == keep);
    }

    /// パスワードを確かめる前に、試した回数を数える。続けて間違えた名前なら、待つ長さ（秒）を返して試させない。
    /// 先に数えるのは、いちどに大量に送って、数え終わる前に試し切ることを防ぐため。合っていたら `passed` で消す。
    pub fn attempt(&self, name: &str, now: Instant) -> Result<(), u64> {
        self.missed.lock().unwrap_or_else(|e| e.into_inner()).attempt(key(name), TRIES, now)
    }

    pub fn passed(&self, name: &str) {
        self.missed.lock().unwrap_or_else(|e| e.into_inner()).0.remove(&key(name));
    }

    /// ログインの頁から届いた試しを、送り元の番号で数える。名前ごとの `attempt` より先に確かめる。
    pub fn attempt_from(&self, from: IpAddr, now: Instant) -> Result<(), u64> {
        self.missed_from.lock().unwrap_or_else(|e| e.into_inner()).attempt(from.to_string(), TRIES_FROM, now)
    }

    /// 合っていたので、その 1 回だけを数から外す（すべて消すと、自分のログインを挟みながら、ほかの人の分を試し続けられる）。
    pub fn passed_from(&self, from: IpAddr) {
        if let Some(m) = self.missed_from.lock().unwrap_or_else(|e| e.into_inner()).0.get_mut(&from.to_string()) {
            m.0 = m.0.saturating_sub(1);
        }
    }
}

fn alive(o: &Open, now: Instant) -> bool {
    now.saturating_duration_since(o.seen) < IDLE && now.saturating_duration_since(o.born) < LIFE
}

fn key(name: &str) -> String {
    name.trim().to_lowercase().chars().take(64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn a_login_lasts_while_used_and_not_forever() {
        let (s, t0) = (Sessions::default(), Instant::now());
        let me = Who::Account("a".into());
        let t = s.start(me.clone(), t0);
        assert_eq!((s.who(&t, t0 + 11 * HOUR), s.who(&t, t0 + 22 * HOUR)), (Some(me.clone()), Some(me.clone())), "使えば延びる");
        assert_eq!(s.who(&t, t0 + 35 * HOUR), None, "使わなければ切れる");
        let t = s.start(me, t0);
        assert!((1..16).all(|i| s.who(&t, t0 + i * 11 * HOUR).is_some() || i * 11 >= 168));
        assert_eq!(s.who(&t, t0 + 169 * HOUR), None, "使い続けても、7 日でいちど切る");
        assert_eq!(s.who("", t0), None);
    }

    #[test]
    fn one_person_can_be_signed_out_everywhere() {
        let (s, now) = (Sessions::default(), Instant::now());
        let a = Who::Account("a".into());
        let (a1, a2, b, l) = (s.start(a.clone(), now), s.start(a, now), s.start(Who::Account("b".into()), now), s.start(Who::Local, now));
        s.end_all("a", Some(&a2));
        assert_eq!([&a1, &a2, &b, &l].map(|t| s.who(t, now).is_some()), [false, true, true, true]);
        s.end(&a2);
        assert_eq!(s.who(&a2, now), None);
    }

    #[test]
    fn guessing_is_slowed_down() {
        let (s, now) = (Sessions::default(), Instant::now());
        for name in ["Yamada", "yamada", " YAMADA ", "yamada", "Yamada"] {
            assert_eq!(s.attempt(name, now), Ok(()));
        }
        assert_eq!((s.attempt("yamada", now), s.attempt("suzuki", now)), (Err(60), Ok(())), "その名前だけを待たせる");
        assert_eq!(s.attempt("yamada", now + WAIT / 2), Err(30), "待つあいだに試しても、待つ長さは延びない");
        assert_eq!(s.attempt("yamada", now + WAIT), Ok(()), "待てば、また試せる");
        s.passed("Yamada");
        assert_eq!((0..6).map(|_| s.attempt("yamada", now + WAIT).is_ok()).filter(|x| *x).count(), 5, "合えば、数え直す");
    }

    #[test]
    fn trying_many_names_from_one_place_is_stopped() {
        let (s, now) = (Sessions::default(), Instant::now());
        let (bad, other): (IpAddr, IpAddr) = ("192.168.1.5".parse().unwrap(), "192.168.1.6".parse().unwrap());
        for _ in 0..TRIES_FROM * 3 {
            assert!(s.attempt_from(other, now).is_ok(), "合っていれば、何人続けて入ってもよい");
            s.passed_from(other);
        }
        for i in 1..TRIES_FROM {
            assert!(s.attempt_from(bad, now).is_ok(), "{i}");
        }
        assert!(s.attempt_from(bad, now).is_ok());
        s.passed_from(bad);
        assert!(s.attempt_from(bad, now).is_ok(), "自分のログインを挟んでも、減るのは 1 回だけ");
        assert_eq!((s.attempt_from(bad, now), s.attempt_from(other, now)), (Err(60), Ok(())), "その番号だけを待たせる");
        assert_eq!(s.attempt_from(bad, now + WAIT), Ok(()), "待てば、また試せる");
    }

    #[test]
    fn a_flood_of_names_does_not_hide_the_one_being_guessed() {
        let (s, now) = (Sessions::default(), Instant::now());
        for _ in 0..TRIES {
            assert!(s.attempt("yamada", now).is_ok());
        }
        for i in 0..NAMES * 2 {
            assert!(s.attempt(&format!("x{i}"), now).is_ok());
        }
        assert!(s.missed.lock().unwrap().0.len() <= NAMES);
        assert_eq!(s.attempt("yamada", now), Err(60));
    }
}
