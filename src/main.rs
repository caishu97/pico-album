mod caption;
mod config;
mod db;
mod geo;
mod meta;
mod render;
mod scan;
mod thumbs;
mod util;
mod webvideo;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::Path;
use std::process::Command;

#[derive(Parser)]
#[command(name = "picoalbum", version, about = "静态相册生成器（Mac 端生成，纯静态输出）")]
struct Cli {
    /// 配置文件
    #[arg(short, long, global = true, default_value = "config.toml")]
    config: String,
    /// 只处理前 N 个（调试用）
    #[arg(long, global = true)]
    limit: Option<usize>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// 生成默认配置
    Init,
    /// 扫描源目录，写入索引
    Scan,
    /// 读取 EXIF / GPS / 视频时长
    Meta,
    /// 生成缩略图（320/1280）
    Thumbs,
    /// 生成视频网页版 MP4（h264 直接 remux，其它转码）
    WebVideo,
    /// 给有 GPS 但缺城市的记录补城市（离线 GeoNames）
    GeoFill,
    /// 用 VLM 读照片/视频生成描述+标签（增量，按批跑）
    Caption {
        /// 每批处理条数
        #[arg(long, default_value_t = 1000)]
        batch: usize,
        /// 处理视频（默认照片）
        #[arg(long)]
        videos: bool,
        #[arg(long, default_value_t = 8)]
        threads: usize,
        #[arg(long, default_value = "http://127.0.0.1:18892/v1")]
        api: String,
        #[arg(long, default_value = "Qwen/Qwen4-35B-A3B")]
        model: String,
        /// NAS 绝对地址（拼相对 site_url）
        #[arg(long, default_value = "http://nas.local:8090")]
        base: String,
    },
    /// 生成静态页面
    Render,
    /// = scan + meta + thumbs + webvideo + render
    Build,
    /// 统计
    Stats,
    /// 发布到 NAS（rsync）
    Publish {
        /// 目标，如 user@nas.local:/mnt/nas/apps/photo 或本地目录
        #[arg(long)]
        to: String,
        /// 删除目标端多余文件
        #[arg(long)]
        delete: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    if matches!(cli.cmd, Cmd::Init) {
        return config::write_default(&cli.config);
    }
    let cfg = config::Config::load(&cli.config)?;
    let mut conn = db::open(&cfg.db_path())?;

    match cli.cmd {
        Cmd::Init => unreachable!(),
        Cmd::Scan => { scan::run(&cfg, &conn, cli.limit)?; }
        Cmd::Meta => { meta::run(&cfg, &conn, cli.limit)?; }
        Cmd::Thumbs => { thumbs::run(&cfg, &conn, cli.limit)?; }
        Cmd::WebVideo => { webvideo::run(&cfg, &conn, cli.limit)?; }
        Cmd::GeoFill => { meta::fill_cities(&cfg, &conn)?; }
        Cmd::Caption { batch, videos, threads, api, model, base } => {
            caption::run(&cfg, &mut conn, &caption::Opts { api, model, batch, videos, threads, base })?;
        }
        Cmd::Render => { render::run(&cfg, &conn)?; }
        Cmd::Build => {
            scan::run(&cfg, &conn, cli.limit)?;
            meta::run(&cfg, &conn, cli.limit)?;
            thumbs::run(&cfg, &conn, cli.limit)?;
            webvideo::run(&cfg, &conn, cli.limit)?;
            render::run(&cfg, &conn)?;
        }
        Cmd::Stats => {
            let (total, vids, no_time, bytes) = db::stats(&conn)?;
            println!("媒体总数 : {}", total);
            println!("其中视频 : {}", vids);
            println!("无时间戳 : {}", no_time);
            println!("总大小   : {}", bytes);
            let thumbs: usize = walkdir::WalkDir::new(cfg.thumbs_dir())
                .into_iter().filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file()).count();
            println!("缩略图   : {}", thumbs);
        }
        Cmd::Publish { to, delete } => {
            let site = &cfg.site_dir;
            if !Path::new(site).is_dir() {
                anyhow::bail!("站点目录不存在: {}（先跑 render）", site);
            }
            let mut args = vec!["-a".to_string()];
            if delete { args.push("--delete".into()); }
            args.push(format!("{}/", site));
            args.push(if to.ends_with('/') { to.clone() } else { format!("{}/", to) });
            println!("rsync {}", args.join(" "));
            let status = Command::new("rsync").args(&args).status()?;
            if !status.success() { anyhow::bail!("rsync 失败"); }
            println!("发布完成 → {}", to);
        }
    }
    Ok(())
}
