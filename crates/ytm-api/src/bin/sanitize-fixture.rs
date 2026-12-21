//! Sanitize raw InnerTube responses (in /tmp) into repository fixtures.

use serde_json::Value;
use std::path::PathBuf;
use ytm_api::sanitize::sanitize_value;

const FILES: [(&str, &str); 6] = [
    ("home_browse.json", "home.json"),
    ("explore_browse.json", "explore.json"),
    ("search_q.json", "search.json"),
    ("album_browse.json", "album.json"),
    ("playlist_browse.json", "playlist.json"),
    ("artist_browse.json", "artist.json"),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut src = PathBuf::from("/tmp/kordwin-record-raw");
    let mut dst = PathBuf::from("crates/ytm-api/tests/fixtures");
    while let Some(a) = args.next() {
        match a.as_str() {
            "--src" => src = PathBuf::from(args.next().ok_or("--src needs value")?),
            "--dst" => dst = PathBuf::from(args.next().ok_or("--dst needs value")?),
            _ => {}
        }
    }
    std::fs::create_dir_all(&dst)?;
    let mut written = 0usize;
    for (from, to) in FILES {
        let p = src.join(from);
        if !p.exists() {
            eprintln!("skip missing {}", p.display());
            continue;
        }
        let raw = std::fs::read_to_string(&p)?;
        let mut v: Value = serde_json::from_str(&raw)?;
        let st = sanitize_value(&mut v);
        let out = serde_json::to_string(&v)?;
        let dst_path = dst.join(to);
        std::fs::write(&dst_path, out.as_bytes())?;
        written += 1;
        println!(
            "sanitized {from} -> {to}: {} -> {} bytes; tokens={} keys_removed={} urls={} strings={}",
            raw.len(),
            out.len(),
            st.tokens_redacted,
            st.keys_removed,
            st.urls_scrubbed,
            st.strings_scrubbed
        );
    }
    println!("fixtures_written={written}");
    Ok(())
}
