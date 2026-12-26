//! 外の Web から 1 つ落とす（releases.rs だけが使う）。
//!
//! Windows では WinHTTP に任せる。社内のプロキシ（自動で決まる物も）と証明書は、Windows の設定のとおりになる。
//! ほかの OS は確かめのときだけなので、curl に任せる。

/// 読み書きがこれだけ止まったら、あきらめる（ミリ秒）
const WAIT: i32 = 30_000;

/// url の中身。max を超えたら、途中でやめる。
pub fn get(url: &str, max: u64) -> Result<Vec<u8>, String> {
    // 途中で読まれたり、すり替えられたりする道は使わない（この PC の中の先を使うのは、GitHub の代わりを決めた確かめのときだけ）
    let stand_in = || cfg!(test) || crate::releases::stand_in().is_some();
    if !(url.starts_with("https://") || crate::releases::on_this_pc(url) && stand_in()) {
        return Err("この場所からは落としません".into());
    }
    web::get(url, max)
}

/// 相手の答えの番号が 200 でないときの理由。
fn refused(status: u32) -> String {
    match status {
        403 | 429 => "GitHub が、問い合わせが多いので少し待つように言っています。1 時間ほどおいて、もう一度試してください".into(),
        407 => "会社のプロキシに断られました。サーバーの PC から GitHub を見られるか、情報システムの担当に確かめてください".into(),
        n => format!("GitHub から受け取れませんでした（{n}）"),
    }
}

const NO_WAY: &str = "サーバーの PC から GitHub へつながりませんでした";
const TOO_BIG: &str = "GitHub から届いた物が大きすぎます";

#[cfg(not(windows))]
mod web {
    use super::*;
    use std::process::Command;

    pub fn get(url: &str, max: u64) -> Result<Vec<u8>, String> {
        let out = Command::new("curl")
            .args([
                "-sSL",
                "--max-time",
                &(WAIT / 1000 * 4).to_string(),
                "--max-filesize",
                &max.to_string(),
                "-A",
                "DataRelay",
                "-w",
                "%{stderr}%{http_code}",
                "--",
                url,
            ])
            .output()
            .map_err(|e| format!("{NO_WAY}（{e}）"))?;
        let words = String::from_utf8_lossy(&out.stderr);
        let status = words.get(words.len().saturating_sub(3)..).and_then(|n| n.parse().ok()).unwrap_or(0);
        match (out.status.code(), status) {
            (Some(63), _) => Err(TOO_BIG.into()),
            (Some(0), 200) if out.stdout.len() as u64 <= max => Ok(out.stdout),
            (Some(0), 200) => Err(TOO_BIG.into()),
            (Some(0), n) => Err(refused(n)),
            _ => Err(NO_WAY.into()),
        }
    }
}

#[cfg(windows)]
mod web {
    use super::*;
    use std::ffi::c_void;
    use windows::core::{w, Error, HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;

    /// 使い終わったら閉じる口。
    struct Handle(*mut c_void);

    impl Handle {
        fn new(h: *mut c_void) -> Result<Self, String> {
            match h.is_null() {
                true => Err(why(Error::from_thread())),
                false => Ok(Handle(h)),
            }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: 開けた口を、1 度だけ閉じる
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn why(e: Error) -> String {
        format!("{NO_WAY}（エラー {}）", e.code().0 & 0xffff)
    }

    pub fn get(url: &str, max: u64) -> Result<Vec<u8>, String> {
        let (scheme, rest) = url.split_once("://").ok_or(NO_WAY)?;
        let (place, path) = rest.split_once('/').unwrap_or((rest, ""));
        let safe = scheme == "https";
        let (host, port) = match place.split_once(':') {
            Some((h, p)) => (h, p.parse().map_err(|_| NO_WAY)?),
            None => (place, if safe { 443 } else { 80 }),
        };
        let (host, path) = (HSTRING::from(host), HSTRING::from(format!("/{path}")));
        // 転送先（ZIP の置き場は、別の名前のサーバー）へは、WinHTTP が進む。https から http へは進まない（既定のまま）
        let flags = if safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        // SAFETY: 渡す字はどれも終わりが 0 の UTF-16 で、呼び終わるまで生きている。口は Handle が閉じる（開けた逆の順）。
        // 受け皿の大きさは、渡す数と同じ
        unsafe {
            let all = Handle::new(WinHttpOpen(w!("DataRelay"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
            WinHttpSetTimeouts(all.0, WAIT, WAIT, WAIT, WAIT).map_err(why)?;
            let to = Handle::new(WinHttpConnect(all.0, &host, port, 0))?;
            let ask = Handle::new(WinHttpOpenRequest(to.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
            WinHttpSendRequest(ask.0, None, None, 0, 0, 0).map_err(why)?;
            WinHttpReceiveResponse(ask.0, std::ptr::null_mut()).map_err(why)?;
            let (mut status, mut size) = (0u32, 4u32);
            let kind = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
            WinHttpQueryHeaders(ask.0, kind, PCWSTR::null(), Some((&raw mut status).cast()), &mut size, std::ptr::null_mut())
                .map_err(why)?;
            if status != 200 {
                return Err(refused(status));
            }
            let (mut out, mut part) = (vec![], vec![0u8; 64 * 1024]);
            loop {
                let mut n = 0u32;
                WinHttpReadData(ask.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n).map_err(why)?;
                if n == 0 {
                    return Ok(out);
                }
                out.extend_from_slice(&part[..n as usize]);
                if out.len() as u64 > max {
                    return Err(TOO_BIG.into());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// 決めた答えを、来た順に返す手元のサーバー。
    fn serve(answers: Vec<Vec<u8>>) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for a in answers {
                let (mut s, _) = l.accept().unwrap();
                let _ = s.read(&mut [0; 4096]);
                let _ = s.write_all(&a);
            }
        });
        at
    }

    fn answer(status: &str, more: &str, body: &[u8]) -> Vec<u8> {
        [format!("HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes(), body].concat()
    }

    #[test]
    fn it_brings_the_whole_body_and_says_why_not() {
        let big: Vec<u8> = (0..300_000u32).map(|i| i as u8).collect();
        let at = serve(vec![
            answer("200 OK", "", &big),
            answer("302 Found", "Location: /b\r\n", b""),
            answer("200 OK", "", b"b"),
            answer("200 OK", "", &big),
            answer("403 Forbidden", "", b"{}"),
            answer("404 Not Found", "", b""),
        ]);
        assert_eq!(get(&format!("{at}/a?x=1"), 300_000).unwrap(), big);
        assert_eq!(get(&format!("{at}/moved"), 10).unwrap(), b"b", "転送された先まで行く");
        assert_eq!(get(&format!("{at}/a"), 1000).unwrap_err(), TOO_BIG);
        assert!(get(&format!("{at}/a"), 1000).unwrap_err().contains("1 時間"));
        assert!(get(&format!("{at}/a"), 1000).unwrap_err().contains("404"));
        assert!(get("http://127.0.0.1:9/", 10).unwrap_err().starts_with(NO_WAY));
        for url in [
            "http://example.com/",
            "file:///etc/passwd",
            "ftp://127.0.0.1/",
            "http://127.0.0.1:80@example.com/",
            "http://127.0.0.1.example.com/",
        ] {
            assert!(get(url, 10).unwrap_err().contains("落としません"), "{url}");
        }
    }

    /// 本物の GitHub から、転送と証明書を通して落とせるか（つながると分かっている CI でだけ）。
    #[test]
    fn a_real_release_comes_through() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let zip =
            get("https://github.com/satoshi-hello-vlioilv/DataRelay/releases/download/v2.260.0/DataRelayServer_v2.260.0.zip", 12_000_000)
                .unwrap();
        assert_eq!(crate::releases::print_of(&zip), "103f5c06b03bbbaf95166c6ccadd668b2dd1c59192ad708d52ab0b810dbac7de");
    }
}
