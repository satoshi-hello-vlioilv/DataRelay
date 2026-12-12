//! 値ごとのファイルを同時に作るときの鍵（app.py の _TurnGate・_ShareGate）。
//!
//! - `TurnGate`: 値の並びの番号の順に、1 本ずつ通す（変換は CPU を使い、ACCDB は Access を動かすので、同時に何本も走らせない）。
//! - `ShareGate`: 共有（公開先）を触るところを、同時に limit 本までにする。保留の確認は、枠の半分（scan_limit）まで。
use std::collections::HashSet;
use std::sync::{Condvar, Mutex, MutexGuard};

/// 握っている鍵（持っているあいだが、握っているあいだ。手放すと鍵が返る）。
pub trait Held {}
impl<T> Held for T {}

/// 鍵を握る（握っているあいだ、返した物を持つ）。公開（publish）へ渡す鍵の共通の形。
pub trait Hold: Sync {
    fn hold(&self) -> Box<dyn Held + '_>;
}

impl Hold for Mutex<()> {
    fn hold(&self) -> Box<dyn Held + '_> {
        Box::new(self.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 番号の順に、1 本ずつ通す鍵。
#[derive(Default)]
pub struct TurnGate {
    state: Mutex<TurnState>,
    cv: Condvar,
    one: Mutex<()>,
}

#[derive(Default)]
struct TurnState {
    serving: usize,
    done: HashSet<usize>,
}

impl TurnGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// 値 k の番を返す（変換に入らずに済んだ値・途中で失敗した値も呼ぶ。2 回呼んでも害は無い）。
    pub fn done(&self, k: usize) {
        let mut s = lock(&self.state);
        s.done.insert(k);
        while s.done.contains(&s.serving) {
            s.serving += 1;
        }
        self.cv.notify_all();
    }

    /// 値 k の鍵。
    pub fn turn(&self, k: usize) -> Turn<'_> {
        Turn { gate: self, k, first: std::sync::atomic::AtomicBool::new(true) }
    }
}

/// `TurnGate` の値 k の鍵（何度でも使える。はじめの 1 回だけ番を待つ）。
pub struct Turn<'a> {
    gate: &'a TurnGate,
    k: usize,
    first: std::sync::atomic::AtomicBool,
}

impl Turn<'_> {
    fn take_first(&self) -> bool {
        self.first.swap(false, std::sync::atomic::Ordering::SeqCst)
    }

    /// 番を先に手放す（このあと長くかかる値が、後ろの値の変換を止めないように）。この値の変換は、番を待たず 1 本ずつにするだけ。
    pub fn step_aside(&self) {
        if self.take_first() {
            self.gate.done(self.k);
        }
    }
}

struct TurnHold<'a> {
    _one: MutexGuard<'a, ()>,
    turn: &'a Turn<'a>,
    first: bool,
}

impl Drop for TurnHold<'_> {
    fn drop(&mut self) {
        // 鍵を返してから、番を次へ回す
        if self.first {
            self.turn.gate.done(self.turn.k);
        }
    }
}

impl Hold for Turn<'_> {
    fn hold(&self) -> Box<dyn Held + '_> {
        let g = self.gate;
        let first = self.take_first();
        if first {
            let mut s = lock(&g.state);
            while s.serving != self.k {
                s = g.cv.wait(s).unwrap_or_else(|e| e.into_inner());
            }
        }
        let one = lock(&g.one);
        Box::new(TurnHold { _one: one, turn: self, first })
    }
}

/// 数えるだけの枠（BoundedSemaphore）。
struct Sem {
    free: Mutex<usize>,
    cv: Condvar,
}

impl Sem {
    fn new(n: usize) -> Self {
        Sem { free: Mutex::new(n), cv: Condvar::new() }
    }
    fn acquire(&self) {
        let mut f = lock(&self.free);
        while *f == 0 {
            f = self.cv.wait(f).unwrap_or_else(|e| e.into_inner());
        }
        *f -= 1;
    }
    fn release(&self) {
        *lock(&self.free) += 1;
        self.cv.notify_one();
    }
}

/// 共有を触るところの鍵（limit 本まで）と、いま何本が中にいるかの数。
pub struct ShareGate {
    pub limit: usize,
    pub scan_limit: usize,
    all: Sem,
    scan: Sem,
    counts: Mutex<(usize, usize)>,
}

impl ShareGate {
    pub fn new(limit: usize) -> Self {
        let limit = limit.max(1);
        let scan_limit = (limit / 2).max(1);
        ShareGate { limit, scan_limit, all: Sem::new(limit), scan: Sem::new(scan_limit), counts: Mutex::new((0, 0)) }
    }

    /// 共有の中にいる数（保留の確認・写す・差し替え）。
    pub fn inside(&self) -> usize {
        lock(&self.counts).0
    }

    /// そのうち、保留の確認をしている数。
    pub fn scanning(&self) -> usize {
        lock(&self.counts).1
    }

    /// 保留の確認の入口（共有の枠の半分までしか使わない）。
    pub fn scan(&self) -> ScanHold<'_> {
        ScanHold(self)
    }

    fn enter(&self, scan: bool) -> ShareGuard<'_> {
        if scan {
            self.scan.acquire();
        }
        self.all.acquire();
        let mut c = lock(&self.counts);
        c.0 += 1;
        c.1 += usize::from(scan);
        ShareGuard { gate: self, scan }
    }
}

pub struct ShareGuard<'a> {
    gate: &'a ShareGate,
    scan: bool,
}

impl Drop for ShareGuard<'_> {
    fn drop(&mut self) {
        {
            let mut c = lock(&self.gate.counts);
            c.0 -= 1;
            c.1 -= usize::from(self.scan);
        }
        self.gate.all.release();
        if self.scan {
            self.gate.scan.release();
        }
    }
}

impl Hold for ShareGate {
    fn hold(&self) -> Box<dyn Held + '_> {
        Box::new(self.enter(false))
    }
}

/// `ShareGate` の保留の確認ぶんの入口。
pub struct ScanHold<'a>(&'a ShareGate);

impl Hold for ScanHold<'_> {
    fn hold(&self) -> Box<dyn Held + '_> {
        Box::new(self.0.enter(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn turns_pass_in_order_even_when_started_backwards() {
        let gate = Arc::new(TurnGate::new());
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut hs = Vec::new();
        for k in (0..6).rev() {
            let (g, o) = (gate.clone(), order.clone());
            hs.push(std::thread::spawn(move || {
                let t = g.turn(k);
                let _h = t.hold();
                o.lock().unwrap().push(k);
            }));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(*order.lock().unwrap(), vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_skipped_value_gives_its_turn_back() {
        let gate = TurnGate::new();
        gate.done(0);
        let t1 = gate.turn(1);
        let _h = t1.hold(); // 値 0 の番が返っているので、待たずに入れる
    }

    #[test]
    fn step_aside_lets_the_next_value_in_but_keeps_one_at_a_time() {
        let gate = TurnGate::new();
        let t0 = gate.turn(0);
        t0.step_aside();
        let t1 = gate.turn(1);
        drop(t1.hold());
        drop(t0.hold()); // 手放したあとも、1 本ずつの鍵は通る
    }

    #[test]
    fn share_gate_never_exceeds_its_limit_and_scan_takes_half() {
        let gate = Arc::new(ShareGate::new(4));
        assert_eq!(gate.scan_limit, 2);
        let (cur, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let mut hs = Vec::new();
        for i in 0..12 {
            let (g, c, p) = (gate.clone(), cur.clone(), peak.clone());
            hs.push(std::thread::spawn(move || {
                let scan = g.scan();
                let _h = if i % 3 == 0 { scan.hold() } else { g.hold() };
                let now = c.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(10));
                c.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for h in hs {
            h.join().unwrap();
        }
        assert!(peak.load(Ordering::SeqCst) <= 4);
        assert_eq!((gate.inside(), gate.scanning()), (0, 0));
    }
}
