//! ダブルクリックで起こしたときだけの手伝い（ブラウザーを開く・失敗の理由を読めるように待つ）。

/// この exe のためだけに開いた黒い画面か。コマンドやほかのプログラムから起こしたときは、呼び出し元も同じ画面にいるので、手伝わない。
#[cfg(windows)]
pub fn double_clicked() -> bool {
    use std::io::IsTerminal;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut ids = [0u32; 4];
    // 書き込むのは、渡した数（4 つ）まで。答えは、この黒い画面を使っているプロセスの数
    std::io::stdout().is_terminal() && unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) } == 1
}
#[cfg(not(windows))]
pub fn double_clicked() -> bool {
    false
}

/// 既定のブラウザーで開く。開けたら true。
#[cfg(windows)]
pub fn open(url: &str) -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(owner: isize, verb: *const u16, file: *const u16, args: *const u16, dir: *const u16, show: i32) -> isize;
    }
    const SHOW_NORMAL: i32 = 1;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, url) = (wide("open"), wide(url));
    // 文字は 0 で終わる形で、呼び出しが終わるまで持っている。32 より大きい答えが成功
    unsafe { ShellExecuteW(0, verb.as_ptr(), url.as_ptr(), std::ptr::null(), std::ptr::null(), SHOW_NORMAL) > 32 }
}
#[cfg(not(windows))]
pub fn open(_: &str) -> bool {
    false
}

/// 黒い画面がすぐ閉じて、理由が読めなくならないように待つ。
pub fn wait_for_enter() {
    eprintln!("\nEnter キーを押すと、この画面を閉じます。");
    let _ = std::io::stdin().read_line(&mut String::new());
}
