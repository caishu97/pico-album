use crate::config::Config;
use crate::db;
use anyhow::Result;
use rayon::prelude::*;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 为视频生成"网页版" MP4：
///   h264/avc1 → 直接 remux（-c copy），秒级
///   其它（HEVC 等）→ 转码 720p/1280 h264 + aac
pub fn run(cfg: &Config, conn: &Connection, limit: Option<usize>) -> Result<usize> {
    let mut vids: Vec<_> = db::all_media(conn)?.into_iter().filter(|m| m.kind == "video").collect();
    if let Some(l) = limit { vids.truncate(l); }
    println!("网页版视频: {} 个", vids.len());
    let dir = Path::new(&cfg.site_dir).join("media");
    std::fs::create_dir_all(&dir)?;

    let n = std::sync::atomic::AtomicUsize::new(0);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(3).build()?;
    pool.install(|| {
        vids.par_iter().for_each(|m| {
            let dst = dir.join(format!("{}.mp4", m.key));
            if dst.exists() { return; }
            let src = Path::new(&m.path);
            if !src.exists() { return; }
            let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let codec = probe_codec(src).unwrap_or_default();
            // 原片本身就是 mp4/m4v + h264：浏览器可直接播放，不需要网页版（省空间）
            if (ext == "mp4" || ext == "m4v") && (codec == "h264" || codec == "avc1") { return; }
            let size = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
            // h264 且不太大：直接换容器（秒级、无损）
            // 其它情况：转 720p h264（避免 NAS 上网页版体积失控）
            let ok = if (codec == "h264" || codec == "avc1") && size <= 250 * 1024 * 1024 {
                mux_copy(src, &dst, cfg)
            } else {
                transcode(src, &dst, cfg)
            };
            if ok { n.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
            let d = n.load(std::sync::atomic::Ordering::Relaxed);
            if d > 0 && d % 100 == 0 { println!("  ... {}", d); }
        });
    });
    println!("网页版视频完成: {}", n.load(std::sync::atomic::Ordering::Relaxed));
    Ok(n.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn web_path(cfg: &Config, key: &str) -> PathBuf {
    Path::new(&cfg.site_dir).join("media").join(format!("{}.mp4", key))
}

fn probe_codec(p: &Path) -> Option<String> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name",
               "-of", "default=nw=1:nk=1"])
        .arg(p).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn mux_copy(src: &Path, dst: &Path, _cfg: &Config) -> bool {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"]).arg(src)
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(dst).output();
    matches!(out, Ok(o) if o.status.success() && dst.exists())
}

fn transcode(src: &Path, dst: &Path, _cfg: &Config) -> bool {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"]).arg(src)
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "26",
               "-vf", "scale='min(720,ih)':-2",
               "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart"])
        .arg(dst).output();
    matches!(out, Ok(o) if o.status.success() && dst.exists())
}
