//! 指定した取り方を独立プロセスで同時に起こし、終わった順に結果を集める（app.py の _spawn_racers。段 N4-12）。
//!
//! 終わった順が要るのは競争のためだけではなく、どのパートが足を引っ張ったかも、これで分かる。
//!   - stop_when が真を返した時点で、残りは止める（結果は ok=false・aborted=true。失敗ではなく、要らなくなっただけ）
//!   - 応答が返らないものがあると呼び出し側が返らなくなるので、1 本ごとに起こした時から数えた時間制限をつける（最低 60 秒）
//!   - limit で同時に動かす数を抑える（終わった数だけ次を起こす）
//!   - 中止（cancel）が立ったら、走っているものを止め、まだ起こしていないものも「中断」として返す
//!
//! 各パートの作業フォルダーは `<work>/part<index>`。ワーカーは Worker（worker.rs）で起こす。
//! まだ実行から呼ばれない（分割で取る道を Rust へ移す段で使う）。
use crate::worker::{Spawn, Worker};
use serde_json::{json, Map, Value};
use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

/// 起こす 1 本。payload はそのままワーカーへ渡す（rust_worker を入れれば Rust のワーカーで動く）。
pub struct RacerSpec {
    pub index: i64,
    pub label: String,
    pub group: String,
    pub payload: Value,
}

/// 打ち切りの判断（終わった順の結果を見て、残りを止めるなら真）。
pub type StopWhen<'a> = &'a dyn Fn(&[&Map<String, Value>]) -> bool;
/// 進み具合の知らせ（起こしてからの秒と、全パートの様子）。
pub type OnTick<'a> = Option<&'a dyn Fn(f64, &[Tick])>;

/// 進み具合（on_tick へ渡す 1 本ぶん）。
pub struct Tick<'a> {
    pub label: &'a str,
    pub done: bool,
    pub started: bool,
    pub result: Option<&'a Map<String, Value>>,
    pub status: Map<String, Value>,
}

#[derive(Clone, Copy)]
pub struct Run<'a> {
    pub python: &'a Path,
    pub program_root: &'a Path,
    pub work: &'a Path,
    /// 1 本ごとの時間制限（秒。60 未満は 60 に直す）
    pub timeout: i64,
    pub limit: Option<usize>,
}

/// 「中断」の結果。
fn aborted(label: &str, group: &str, why: &str, at: f64) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("ok".into(), json!(false));
    m.insert("aborted".into(), json!(true));
    m.insert("part".into(), json!(label));
    m.insert("group".into(), json!(group));
    m.insert("error".into(), json!(why));
    m.insert("finished_at".into(), json!(round2(at)));
    m
}

/// Python の round(x, 2)（銀行丸めではなく、2 進の近似どおりの丸め。ここでは試験の比べでも使わない値なので四捨五入で足りる）。
fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

struct Slot {
    label: String,
    group: String,
    worker: Worker,
    deadline: Instant,
    done: bool,
}

/// 時間制限（Python の max(60, int(timeout)) 秒）。
pub fn time_limit(timeout: i64) -> Duration {
    Duration::from_secs(timeout.max(60) as u64)
}

impl Run<'_> {
    /// 全部を起こして、終わった順に集める。返すのは specs と同じ並び。
    /// Python と同じ答えにならないとき（起こせない・結果が JSON の物でない）は Err（呼ぶ側が Python へ回す）。
    pub fn run(
        &self,
        specs: &[RacerSpec],
        stop_when: StopWhen,
        cancelled: &dyn Fn() -> bool,
        on_tick: OnTick,
    ) -> Result<Vec<Map<String, Value>>, String> {
        self.run_for(time_limit(self.timeout), specs, stop_when, cancelled, on_tick)
    }

    /// run と同じで、時間制限を直に渡す（試験用。60 秒の下限を待たずに打ち切りを確かめる）。
    pub fn run_for(
        &self,
        limit_time: Duration,
        specs: &[RacerSpec],
        stop_when: StopWhen,
        cancelled: &dyn Fn() -> bool,
        on_tick: OnTick,
    ) -> Result<Vec<Map<String, Value>>, String> {
        let started = Instant::now();
        // limit が 0・省略なら全部いっぺんに（Python の `if not limit`）
        let cap = self.limit.filter(|l| *l > 0).unwrap_or(specs.len());
        let mut waiting: VecDeque<&RacerSpec> = specs.iter().collect();
        let mut slots: Vec<Slot> = vec![];
        // 終わった順（label → 結果）。Python の dict と同じく、入れた順を覚える
        let mut done: Vec<(String, Map<String, Value>)> = vec![];
        let mut order = 0i64;

        let fill = |waiting: &mut VecDeque<&RacerSpec>, slots: &mut Vec<Slot>| -> Result<(), String> {
            while !waiting.is_empty() && slots.iter().filter(|s| !s.done).count() < cap {
                let spec = waiting.pop_front().ok_or("no spec")?;
                let dir = self.work.join(format!("part{}", spec.index));
                let worker = Worker::spawn(&Spawn {
                    python: self.python,
                    program_root: self.program_root,
                    dir: &dir,
                    payload: &spec.payload,
                    line: &spec.label,
                })
                .map_err(|e| format!("ワーカーを起こせません: {e}"))?;
                slots.push(Slot {
                    label: spec.label.clone(),
                    group: spec.group.clone(),
                    worker,
                    deadline: Instant::now() + limit_time,
                    done: false,
                });
            }
            Ok(())
        };
        fill(&mut waiting, &mut slots)?;

        let abort_all =
            |why: &str, waiting: &mut VecDeque<&RacerSpec>, slots: &mut Vec<Slot>, done: &mut Vec<(String, Map<String, Value>)>| {
                let at = started.elapsed().as_secs_f64();
                for sl in slots.iter_mut().filter(|s| !s.done) {
                    sl.worker.kill_tree(Duration::from_secs(10));
                    sl.done = true;
                    done.push((sl.label.clone(), aborted(&sl.label, &sl.group, why, at)));
                }
                while let Some(sp) = waiting.pop_front() {
                    done.push((sp.label.clone(), aborted(&sp.label, &sp.group, why, at)));
                }
            };

        while !waiting.is_empty() || slots.iter().any(|s| !s.done) {
            let now = started.elapsed().as_secs_f64();
            if cancelled() {
                abort_all("ユーザーにより中断されました", &mut waiting, &mut slots, &mut done);
                break;
            }
            for sl in slots.iter_mut().filter(|s| !s.done) {
                match sl.worker.poll(None) {
                    None => {
                        if Instant::now() > sl.deadline {
                            sl.worker.kill_tree(Duration::from_secs(10));
                            sl.done = true;
                            order += 1;
                            let mut m = Map::new();
                            m.insert("ok".into(), json!(false));
                            m.insert("part".into(), json!(sl.label));
                            m.insert("group".into(), json!(sl.group));
                            m.insert("error".into(), json!(format!("{}秒を超えたため中止しました", self.timeout)));
                            m.insert("order".into(), json!(order));
                            m.insert("finished_at".into(), json!(round2(now)));
                            done.push((sl.label.clone(), m));
                        }
                    }
                    Some(end) => {
                        sl.done = true;
                        order += 1;
                        // 結果が読めなければ Python と同じ形の失敗（part と、終了コード）
                        let mut r = match std::fs::read_to_string(&sl.worker.result_path)
                            .ok()
                            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                        {
                            Some(Value::Object(m)) => m,
                            Some(_) => return Err("ワーカーの結果が辞書ではありません".into()),
                            None => {
                                let mut m = Map::new();
                                m.insert("ok".into(), json!(false));
                                m.insert("part".into(), json!(sl.label));
                                m.insert(
                                    "error".into(),
                                    json!(format!("Worker終了コード {}", end.code.map_or_else(|| "None".to_string(), |c| c.to_string()))),
                                );
                                m
                            }
                        };
                        r.insert("group".into(), json!(sl.group));
                        r.insert("order".into(), json!(order));
                        r.insert("finished_at".into(), json!(round2(now)));
                        done.push((sl.label.clone(), r));
                    }
                }
            }
            if !done.is_empty() {
                let view: Vec<&Map<String, Value>> = done.iter().map(|(_, m)| m).collect();
                if stop_when(&view) {
                    abort_all("先に決着がついたため中断しました", &mut waiting, &mut slots, &mut done);
                    break;
                }
            }
            fill(&mut waiting, &mut slots)?;
            if !waiting.is_empty() || slots.iter().any(|s| !s.done) {
                if let Some(tick) = on_tick {
                    let mut view: Vec<Tick> = slots
                        .iter()
                        .map(|s| Tick {
                            label: &s.label,
                            done: s.done,
                            started: true,
                            result: done.iter().find(|(l, _)| *l == s.label).map(|(_, m)| m),
                            status: s.worker.status().unwrap_or_default(),
                        })
                        .collect();
                    view.extend(waiting.iter().map(|w| Tick {
                        label: &w.label,
                        done: false,
                        started: false,
                        result: None,
                        status: Map::new(),
                    }));
                    tick(started.elapsed().as_secs_f64(), &view);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        specs
            .iter()
            .map(|sp| {
                done.iter().find(|(l, _)| *l == sp.label).map(|(_, m)| m.clone()).ok_or_else(|| format!("結果がありません: {}", sp.label))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_limit_has_a_floor_of_sixty_seconds() {
        assert_eq!(time_limit(5), Duration::from_secs(60));
        assert_eq!(time_limit(-3), Duration::from_secs(60));
        assert_eq!(time_limit(1800), Duration::from_secs(1800));
    }

    /// 応答が返らないワーカーは、制限を過ぎたら子ごと止めて失敗として返す。
    #[cfg(unix)]
    #[test]
    fn a_silent_worker_is_cut_off_at_the_limit() {
        // 偽の Python のワーカーを起こす試験。既定（Python が居ない形）は Python のワーカーを断るので、Python が居る形（逃げ道）を明示する
        std::env::set_var(crate::worker::PYTHON_SWITCH, "python");
        let t = std::env::temp_dir().join(format!("racers_t_{}", std::process::id()));
        std::fs::create_dir_all(t.join("lib")).unwrap();
        std::fs::write(t.join("lib/api_worker.py"), "import time\ntime.sleep(60)\n").unwrap();
        let spec = [RacerSpec { index: 1, label: "ライン1".into(), group: "g".into(), payload: json!({}) }];
        let work = t.join("w");
        let run = Run { python: Path::new("python3"), program_root: &t, work: &work, timeout: 1800, limit: None };
        let t0 = Instant::now();
        let r = run.run_for(Duration::from_millis(600), &spec, &|_| false, &|| false, None).unwrap();
        assert!(t0.elapsed() < Duration::from_secs(20));
        assert_eq!(r[0]["ok"], json!(false));
        assert_eq!(r[0]["order"], json!(1));
        assert_eq!(r[0]["part"], json!("ライン1"));
        assert_eq!(r[0]["error"], json!("1800秒を超えたため中止しました"));
        let _ = std::fs::remove_dir_all(&t);
    }
}
