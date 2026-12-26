//! 操作の記録。だれが・いつ・何をして・どうなったか。`logs\actions.jsonl` に 1 行ずつ足す。
//! 大きくなったら 1 つ前へ回す（`actions.1.jsonl`）。読むだけの問い合わせは残さない。パスワードなど、送られた中身も残さない。

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_BYTES: u64 = 5 * 1024 * 1024;

pub struct Audit {
    file: PathBuf,
    turn: Mutex<()>,
    max: u64,
}

impl Audit {
    pub fn new(home: &Path) -> Audit {
        Audit { file: home.join("logs").join("actions.jsonl"), turn: Mutex::new(()), max: MAX_BYTES }
    }

    /// from は、どの PC（番号）から。空なら、サーバーの中のこと。書けたら true。
    pub fn add(&self, at: &str, who: &str, from: &str, act: &str, target: &str, status: u16) -> bool {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if std::fs::metadata(&self.file).is_ok_and(|m| m.len() > self.max) {
            let _ = std::fs::rename(&self.file, self.older());
        }
        let line = json!({"at": at, "who": who, "from": from, "act": act, "target": target, "status": status}).to_string() + "\n";
        let write = || {
            std::fs::create_dir_all(self.file.parent()?).ok()?;
            std::fs::OpenOptions::new().create(true).append(true).open(&self.file).ok()?.write_all(line.as_bytes()).ok()
        };
        write().is_some()
    }

    /// 新しい順に n 件。
    pub fn last(&self, n: usize) -> Vec<Value> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let lines = |p: &Path| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let (now, old) = (lines(&self.file), lines(&self.older()));
        now.lines().rev().chain(old.lines().rev()).filter_map(|l| serde_json::from_str(l).ok()).take(n).collect()
    }

    fn older(&self) -> PathBuf {
        self.file.with_file_name("actions.1.jsonl")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_across_the_turn_over() {
        let d = std::env::temp_dir().join(format!("dr-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let a = Audit { max: 200, ..Audit::new(&d) };
        for i in 0..6 {
            assert!(a.add("t", "山田\n", "10.0.0.5", "実行", &format!("j{i}"), 200));
        }
        let got: Vec<_> = a.last(4).iter().map(|v| v["target"].as_str().unwrap().to_string()).collect();
        assert_eq!(got, ["j5", "j4", "j3", "j2"], "回したあとも、続けて読める");
        assert!(d.join("logs").join("actions.1.jsonl").is_file());
        assert_eq!(a.last(1)[0]["who"], "山田\n", "改行の入った名前でも 1 行に収まる");
        let _ = std::fs::remove_dir_all(&d);
    }
}
