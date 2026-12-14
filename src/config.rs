use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize, Clone)]
pub struct Source {
    /// 显示名（也是 URL 里的一段，如 LUO）
    pub name: String,
    /// Mac 本地路径（SMB 挂载点）
    pub local: String,
    /// NAS 上的绝对路径（用于生成原图 URL）
    pub nas: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ThumbCfg {
    #[serde(default = "default_sizes")]
    pub sizes: Vec<u32>,
    #[serde(default = "default_quality")]
    pub quality: u32,
    #[serde(default = "default_workers")]
    pub workers: usize,
}

fn default_sizes() -> Vec<u32> { vec![320, 1280] }
fn default_quality() -> u32 { 72 }
fn default_workers() -> usize { 6 }

#[derive(Debug, Deserialize, Clone)]
pub struct Config {
    /// NAS 上被 lighttpd 作为 docroot 的前缀，用于把 nas 路径转成 URL
    #[serde(default = "default_nas_root")]
    pub nas_root: String,
    /// 站点输出目录（本地）
    pub site_dir: String,
    /// 站点对外 URL 前缀（如 /apps/photo）
    #[serde(default = "default_site_url")]
    pub site_url: String,
    /// 缓存（db + 缩略图）
    pub cache_dir: String,
    pub sources: Vec<Source>,
    #[serde(default)]
    pub thumbs: Option<ThumbCfg>,
}

fn default_nas_root() -> String { "/mnt/nas".into() }
fn default_site_url() -> String { "/apps/photo".into() }

impl Config {
    pub fn thumbs(&self) -> ThumbCfg {
        self.thumbs.clone().unwrap_or(ThumbCfg {
            sizes: default_sizes(),
            quality: default_quality(),
            workers: default_workers(),
        })
    }

    pub fn load(path: &str) -> anyhow::Result<Config> {
        let text = fs::read_to_string(path)?;
        Ok(toml::from_str(&text)?)
    }

    pub fn db_path(&self) -> PathBuf { Path::new(&self.cache_dir).join("album.db") }
    pub fn thumbs_dir(&self) -> PathBuf { Path::new(&self.site_dir).join("thumbs") }

    /// NAS 绝对路径 → 站点里的 URL（如 /Photos/LUO/x.jpg）
    pub fn url_of_nas(&self, nas_path: &str) -> String {
        let p = nas_path.strip_prefix(&self.nas_root).unwrap_or(nas_path);
        let p = p.trim_start_matches('/');
        format!("/{}", p.split('/').map(percent_encode).collect::<Vec<_>>().join("/"))
    }
}

fn percent_encode(seg: &str) -> String {
    let mut out = String::new();
    for b in seg.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn write_default(path: &str) -> anyhow::Result<()> {
    let home = std::env::var("HOME").unwrap_or_default();
    let text = format!(
        r#"# 静态相册配置
nas_root = "/mnt/nas"
site_dir = "site"
site_url = "/apps/photo"
cache_dir = "cache"

[[sources]]
name = "LUO"
local = "{home}/mnt/hdd/Photos/LUO"
nas = "/mnt/nas/Photos/old-disk"

[[sources]]
name = "手机"
local = "{home}/mnt/hdd/Photos/手机"
nas = "/mnt/nas/Photos/phone"

[[sources]]
name = "iCloud"
local = "{home}/mnt/hdd/Photos/iCloud"
nas = "/mnt/nas/Photos/cloud"

[thumbs]
sizes = [320, 1280]
quality = 72
workers = 6
"#
    );
    if Path::new(path).exists() {
        anyhow::bail!("{} 已存在", path);
    }
    fs::write(path, text)?;
    println!("已生成 {}", path);
    Ok(())
}
