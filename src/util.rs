use sha2::{Digest, Sha256};
use std::path::Path;

pub const IMG_EXT: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "webp", "jfif", "tif", "tiff", "heic", "heif"];
pub const VID_EXT: &[&str] = &["mp4", "mov", "avi", "mkv", "m4v", "3gp", "wmv", "flv", "mts", "m2ts", "mpg", "mpeg", "webm"];

pub fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn is_img(p: &Path) -> bool { IMG_EXT.contains(&ext_of(p).as_str()) }
pub fn is_vid(p: &Path) -> bool { VID_EXT.contains(&ext_of(p).as_str()) }
pub fn is_media(p: &Path) -> bool { is_img(p) || is_vid(p) }

/// 跳过 macOS 影子文件、隐藏文件
pub fn skip_file(name: &str) -> bool {
    name.starts_with("._") || name == ".DS_Store" || name == "Thumbs.db" || name.starts_with('.')
}

/// 有些目录是垃圾（缩略图缓存/系统备份），不进相册
pub fn skip_dir(name: &str) -> bool {
    const BAD: &[&str] = &["缩略图", "win10", "example-user-folder", ".Trashes", ".Spotlight-V100", "Thumbs", "iPod Photo Cache"];
    BAD.contains(&name) || name.starts_with('.')
}

/// 缩略图键：sha1(相对路径) 前 16 位（稳定、跨重建不变、不读文件内容）
pub fn key_of(rel: &str) -> String {
    let mut h = Sha256::new();
    h.update(rel.as_bytes());
    let d = h.finalize();
    d.iter().take(8).map(|b| format!("{:02x}", b)).collect()
}

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// 分组键（地点/人物/场景的目录名）：8 位 hex，稳定且不依赖文件系统编码
/// 与 JS encodeURIComponent 一致的百分号编码（标签目录用，前后端必须一致）
pub fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'!' | b'\'' | b'(' | b')' | b'*' => out.push(*b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn slug(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    h.finalize().iter().take(4).map(|b| format!("{:02x}", b)).collect()
}

/// URL 段编码（用于把中文名放进 href 的查询参数之外的地方）
pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ")
}

pub fn now_ts() -> std::time::SystemTime { std::time::SystemTime::now() }
