use crate::config::Config;
use crate::db;
use crate::util;
use anyhow::Result;
use rusqlite::Connection;
use std::path::Path;
use walkdir::WalkDir;

/// 扫描所有源目录，把新文件/变更文件写入 DB
pub fn run(cfg: &Config, conn: &Connection, limit: Option<usize>) -> Result<usize> {
    let mut n = 0usize;
    for src in &cfg.sources {
        let root = Path::new(&src.local);
        if !root.is_dir() {
            eprintln!("跳过（不存在）: {}", src.local);
            continue;
        }
        println!("扫描 {} ← {}", src.name, src.local);
        for e in WalkDir::new(root).follow_links(false).into_iter().filter_map(|e| e.ok()) {
            let p = e.path();
            if e.file_type().is_dir() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if util::skip_dir(name) && p != root {
                        // 目录级剪枝：WalkDir 不支持直接剪枝，这里靠下面跳过文件
                    }
                }
                continue;
            }
            let name = match p.file_name().and_then(|s| s.to_str()) { Some(x) => x, None => continue };
            if util::skip_file(name) || !util::is_media(p) {
                continue;
            }
            if p.components().any(|c| c.as_os_str().to_str().map(util::skip_dir).unwrap_or(false)) {
                continue;
            }
            let meta = match std::fs::metadata(p) { Ok(m) => m, Err(_) => continue };
            let mtime = meta.modified().ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let rel = p.strip_prefix(root).map(|r| r.to_string_lossy().to_string()).unwrap_or_default();
            // Live Photo 的视频分量（IMG_1234_HEVC.MOV）不单独当视频收录
            if name.to_uppercase().ends_with("_HEVC.MOV") { continue; }
            // macOS Photos 图库包里的 _105_ / _102_o 是缩略图/中等尺寸渲染，不是原图
            // （masters/originals/renders 才是全尺寸）
            if rel.contains("photoslibrary") && (name.contains("_105_") || name.contains("_102_o")) { continue; }
            let key = util::key_of(&format!("{}/{}", src.name, rel));
            let kind = if util::is_vid(p) { "video" } else { "photo" };
            db::upsert_file(conn, &p.to_string_lossy(), &src.name, &src.name, name, kind,
                            meta.len() as i64, mtime, &key)?;
            n += 1;
            if let Some(l) = limit { if n >= l { println!("达到 limit={}，停止", l); return Ok(n); } }
            if n % 2000 == 0 { println!("  ... {}", n); }
        }
    }
    println!("扫描完成，共 {} 个媒体文件", n);
    Ok(n)
}
