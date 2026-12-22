//! Talking to the internet through the curl that comes with Windows 10+ and macOS, so nothing
//! extra is built in. Used for album details (MusicBrainz, Cover Art Archive) and updates (GitHub).

use std::path::Path;
use std::process::Command;

/// How Vibes introduces itself; MusicBrainz asks every program to say who it is.
pub const AGENT: &str = concat!("Vibes/", env!("CARGO_PKG_VERSION"), " ( https://github.com/AlliedVera/Vibes-player )");

/// Radio stations and their directory only hear which app is asking.
const RADIO_AGENT: &str = concat!("Vibes/", env!("CARGO_PKG_VERSION"));

fn quiet_curl() -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // no console window flashing up
        c.creation_flags(0x0800_0000);
    }
    c
}

fn curl(max_secs: u32) -> Command {
    let mut c = quiet_curl();
    c.args(["--silent", "--show-error", "--location", "--fail", "--max-time"]).arg(max_secs.to_string()).arg("--user-agent").arg(AGENT);
    c
}

fn run(mut c: Command) -> Result<Vec<u8>, String> {
    let out = c.output().map_err(|e| format!("couldn't start curl: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { "no answer".into() } else { err.trim_start_matches("curl: ").to_string() })
    }
}

/// The body of a page.
pub fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut c = curl(30);
    // MusicBrainz answers "busy" (503) when asked too often: wait and ask again
    c.args(["--retry", "3", "--retry-delay", "2"]).arg("--url").arg(url);
    run(c)
}

pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let body = get(url)?;
    serde_json::from_slice(&body).map_err(|e| format!("unexpected answer: {e}"))
}

/// A MusicBrainz answer: given up on sooner than a download, asked again once if it is busy.
pub fn get_json_mb(url: &str) -> Result<serde_json::Value, String> {
    let mut c = curl(15);
    c.args(["--connect-timeout", "8", "--retry", "2", "--retry-delay", "1"]).arg("--url").arg(url);
    let body = run(c)?;
    serde_json::from_slice(&body).map_err(|e| format!("unexpected answer: {e}"))
}

/// An answer from a service that answers at once (Deezer): given up on soon.
pub fn get_json_fast(url: &str) -> Result<serde_json::Value, String> {
    let mut c = curl(12);
    c.args(["--connect-timeout", "6", "--retry", "1", "--retry-delay", "1"]).arg("--url").arg(url);
    let body = run(c)?;
    serde_json::from_slice(&body).map_err(|e| format!("unexpected answer: {e}"))
}

/// A picture (or the Cover Art Archive's list of them). A missing one answers at once.
pub fn get_pic(url: &str) -> Result<Vec<u8>, String> {
    let mut c = curl(25);
    c.args(["--connect-timeout", "8", "--retry", "1", "--retry-delay", "1", "--max-filesize", "40000000"]).arg("--url").arg(url);
    run(c)
}

/// The body of a page that should answer soon, asked for by the plain name of the app only.
pub fn get_quick(url: &str) -> Result<Vec<u8>, String> {
    let mut c = curl(12);
    c.args(["--user-agent", RADIO_AGENT, "--connect-timeout", "6", "--proto", "=https,http", "--max-filesize", "8000000"]).arg("--url").arg(url);
    run(c)
}

/// A radio stream, headers first, for as long as it goes on. Song titles are asked for as well.
pub fn stream(url: &str) -> Command {
    let mut c = quiet_curl();
    c.args(["--silent", "--show-error", "--location", "--max-redirs", "8", "--fail", "--include", "--no-buffer", "--connect-timeout", "10"]);
    // a station that sends nothing for a while is gone
    c.args(["--speed-limit", "1", "--speed-time", "20", "--proto", "=https,http", "--proto-redir", "=https,http"]);
    c.args(["--user-agent", RADIO_AGENT, "--header", "Icy-MetaData: 1"]).arg("--url").arg(url);
    c
}

/// Saves what is at `url` into the file `to`.
pub fn download(url: &str, to: &Path) -> Result<(), String> {
    let mut c = curl(900);
    c.arg("--output").arg(to).arg("--url").arg(url);
    run(c).map(|_| ())
}

/// `s` made safe to put in a web address.
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The SHA-256 of `data` in hex, to check a download is the file the release says it is.
pub fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_addresses() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(enc("Beat It & Thriller"), "Beat%20It%20%26%20Thriller");
    }
}
