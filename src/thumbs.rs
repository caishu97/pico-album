use crate::config::Config;
use crate::db;
use anyhow::Result;
use rayon::prelude::*;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn run(cfg: &Config, conn: &Connection, limit: Option<usize>) -> Result<usize> {
    let mut media = db::all_media(conn)?;
    if let Some(l) = limit { media.truncate(l); }
    let tcfg = cfg.thumbs();
    let total = media.len();
    println!("待生成缩略图: {} 个文件 × {:?}", total, tcfg.sizes);

    let done = AtomicUsize::new(0);
    let skipped = AtomicUsize::new(0);

    // 从大到小生成：小尺寸直接从大尺寸派生，避免对同一个 SMB 源文件读两次
    let mut sizes_desc = tcfg.sizes.clone();
    sizes_desc.sort_unstable_by(|a, b| b.cmp(a));

    rayon::ThreadPoolBuilder::new()
        .num_threads(tcfg.workers.max(1))
        .build()?
        .install(|| {
            media.par_iter().for_each(|m| {
                let src = Path::new(&m.path);
                let mut any = false;
                let mut base: Option<PathBuf> = None;   // 已生成的大图，供派生小图
                for &size in &sizes_desc {
                    let dst = thumb_path(cfg, &m.key, size);
                    if dst.exists() { if base.is_none() { base = Some(dst); } continue; }
                    if let Some(dir) = dst.parent() { let _ = std::fs::create_dir_all(dir); }
                    let derived = base.is_some();
                    let input = base.as_deref().unwrap_or(src);
                    // 视频只有"第一张大图"需要从视频抽帧；之后的小图从已生成的 jpg 派生
                    let ok = if m.kind == "video" && !derived {
                        gen_video(input, &dst, size, tcfg.quality)
                    } else {
                        gen_image(input, &dst, size, tcfg.quality)
                    };
                    if ok { any = true; base = Some(dst); }
                    else { let _ = std::fs::remove_file(&dst); }
                }
                if any { done.fetch_add(1, Ordering::Relaxed); } else { skipped.fetch_add(1, Ordering::Relaxed); }
                let d = done.load(Ordering::Relaxed);
                if d > 0 && d % 2000 == 0 { println!("  ... {}", d); }
            });
        });

    println!("缩略图完成: 新增 {}，跳过 {}", done.load(Ordering::Relaxed), skipped.load(Ordering::Relaxed));
    Ok(done.load(Ordering::Relaxed))
}

pub fn thumb_path(cfg: &Config, key: &str, size: u32) -> PathBuf {
    let prefix = &key[..2.min(key.len())];
    cfg.thumbs_dir().join(prefix).join(format!("{}_{}.jpg", key, size))
}

fn gen_image(src: &Path, dst: &Path, size: u32, q: u32) -> bool {
    // macOS 原生 sips：快，支持 HEIC/PNG/TIFF；SMB 偶发瞬时失败，重试一次
    for attempt in 0..2 {
        let out = Command::new("sips")
            .args(["-Z", &size.to_string(), "-s", "format", "jpeg", "-s", "formatOptions", &q.to_string()])
            .arg(src).arg("--out").arg(dst).output();
        if matches!(out, Ok(o) if o.status.success() && dst.exists()) { return true; }
        let _ = std::fs::remove_file(dst);
        if attempt == 0 { std::thread::sleep(std::time::Duration::from_millis(400)); }
    }
    false
}

fn gen_video(src: &Path, dst: &Path, size: u32, q: u32) -> bool {
    let vf = format!("scale='min({},iw)':-2:flags=neighbor", size);
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-threads", "1", "-ss", "1", "-i"])
        .arg(src)
        .args(["-frames:v", "1", "-vf", &vf, "-q:v", &(q / 10).max(2).to_string()])
        .arg(dst)
        .output();
    matches!(out, Ok(o) if o.status.success() && dst.exists())
}
