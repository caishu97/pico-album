use crate::db;
use crate::geo::Geo;
use anyhow::Result;
use chrono::{DateTime, Local};
use rayon::prelude::*;
use rusqlite::Connection;
use std::io::BufReader;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

/// 单个文件的提取结果（并行读取，串行落库）
struct Row {
    id: i64,
    taken: Option<String>,
    camera: Option<String>,
    w: Option<i64>,
    h: Option<i64>,
    dur: Option<f64>,
    lat: Option<f64>,
    lon: Option<f64>,
    city: Option<String>,
    shot: bool,
}

pub fn run(cfg: &crate::config::Config, conn: &Connection, limit: Option<usize>) -> Result<usize> {
    let mut rows = db::need_meta(conn)?;
    if let Some(l) = limit { rows.truncate(l); }
    println!("待处理元数据: {} 个", rows.len());
    if rows.is_empty() { println!("元数据完成: 0"); return Ok(0); }

    let geo = Arc::new(Geo::load(std::path::Path::new(&cfg.cache_dir)));
    println!("地点库: {} 个城市", geo.len());

    // EXIF/ffprobe 是 IO 密集型（SMB 上单线程 ~0.3s/文件），并行读、串行写
    let workers = 8.min(rows.len().max(1));
    let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build()?;
    let mut n = 0usize;
    for chunk in rows.chunks(1000) {
        let out: Vec<Row> = pool.install(|| {
            chunk.par_iter().map(|(id, path, kind)| extract(*id, path, kind, &geo)).collect()
        });
        for r in out {
            db::set_meta(conn, r.id, r.taken.as_deref(), r.camera.as_deref(),
                         r.w, r.h, r.dur, r.lat, r.lon, r.city.as_deref(), r.shot)?;
            n += 1;
        }
        println!("  ... {}", n);
    }
    println!("元数据完成: {}", n);
    Ok(n)
}

fn extract(id: i64, path: &str, kind: &str, geo: &Geo) -> Row {
    let p = Path::new(path);
    let mut taken: Option<String> = None;
    let mut camera: Option<String> = None;
    let mut w = None; let mut h = None;
    let mut dur = None; let mut lat = None; let mut lon = None;
    let shot = is_screenshot(p);

    if kind == "photo" {
        if let Ok(f) = std::fs::File::open(p) {
            let mut r = BufReader::new(f);
            if let Ok(exif) = exif::Reader::new().read_from_container(&mut r) {
                taken = exif_datetime(&exif);
                camera = exif_camera(&exif);
                w = exif_u32(&exif, exif::Tag::PixelXDimension).map(|v| v as i64);
                h = exif_u32(&exif, exif::Tag::PixelYDimension).map(|v| v as i64);
                if let Some((la, lo)) = exif_gps(&exif) { lat = Some(la); lon = Some(lo); }
            }
        }
    } else {
        dur = ffprobe_duration(p);
        // 视频优先用容器里的 creation_time（UTC→北京时间），比文件 mtime 准
        taken = ffprobe_creation(p);
    }

    if taken.is_none() { taken = mtime_str(p); }
    let city = match (lat, lon) {
        (Some(la), Some(lo)) => geo.locate(la, lo),
        _ => None,
    };
    Row { id, taken, camera, w, h, dur, lat, lon, city, shot }
}

fn is_screenshot(p: &Path) -> bool {
    let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    n.contains("screenshot") || n.contains("screen shot") || n.starts_with("屏幕截图")
}

fn exif_datetime(e: &exif::Exif) -> Option<String> {
    for tag in [exif::Tag::DateTimeOriginal, exif::Tag::DateTimeDigitized, exif::Tag::DateTime] {
        if let Some(f) = e.get_field(tag, exif::In::PRIMARY) {
            let s = f.display_value().to_string();
            // 2016-10-03 12:51:37
            if s.len() >= 19 {
                let d = &s[0..10];
                let t = &s[11..19];
                if d.as_bytes()[4] == b'-' { return Some(format!("{}T{}", d, t)); }
            }
        }
    }
    None
}

fn clean_exif(s: &str) -> String {
    let t = s.replace('\0', " ");
    let parts: Vec<&str> = t.split_whitespace()
        .map(|x| x.trim_matches('"'))
        .filter(|x| !x.is_empty())
        .collect();
    parts.join(" ").chars().take(80).collect()
}

fn exif_camera(e: &exif::Exif) -> Option<String> {
    let make = e.get_field(exif::Tag::Make, exif::In::PRIMARY).map(|f| clean_exif(&f.display_value().to_string()));
    let model = e.get_field(exif::Tag::Model, exif::In::PRIMARY).map(|f| clean_exif(&f.display_value().to_string()));
    match (make, model) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => Some(format!("{} {}", a, b)),
        (_, Some(b)) if !b.is_empty() => Some(b),
        (Some(a), _) if !a.is_empty() => Some(a),
        _ => None,
    }
}

fn exif_u32(e: &exif::Exif, tag: exif::Tag) -> Option<u32> {
    let f = e.get_field(tag, exif::In::PRIMARY)?;
    match f.value {
        exif::Value::Long(ref v) => v.first().copied(),
        exif::Value::Short(ref v) => v.first().map(|x| *x as u32),
        _ => None,
    }
}

fn exif_gps(e: &exif::Exif) -> Option<(f64, f64)> {
    let lat = gps_coord(e, exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef)?;
    let lon = gps_coord(e, exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef)?;
    if lat.abs() < 0.001 && lon.abs() < 0.001 { return None; }
    Some((lat, lon))
}

fn gps_coord(e: &exif::Exif, tag: exif::Tag, reftag: exif::Tag) -> Option<f64> {
    let f = e.get_field(tag, exif::In::PRIMARY)?;
    let vals = match f.value {
        exif::Value::Rational(ref v) if v.len() >= 3 => v,
        _ => return None,
    };
    let d = vals[0].to_f64();
    let m = vals[1].to_f64();
    let s = vals[2].to_f64();
    let mut v = d + m / 60.0 + s / 3600.0;
    if let Some(r) = e.get_field(reftag, exif::In::PRIMARY) {
        let rs = r.display_value().to_string();
        if rs.contains('S') || rs.contains('W') { v = -v; }
    }
    Some(v)
}

fn ffprobe_creation(p: &Path) -> Option<String> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format_tags=creation_time",
               "-of", "default=nw=1:nk=1"])
        .arg(p).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.len() < 19 { return None; }
    let dt = chrono::NaiveDateTime::parse_from_str(&s[..19], "%Y-%m-%dT%H:%M:%S").ok()?;
    Some((dt + chrono::Duration::hours(8)).format("%Y-%m-%dT%H:%M:%S").to_string())
}

fn ffprobe_duration(p: &Path) -> Option<f64> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"])
        .arg(p)
        .output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().ok()
}

fn mtime_str(p: &Path) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?;
    let dt: DateTime<Local> = t.into();
    Some(dt.format("%Y-%m-%dT%H:%M:%S").to_string())
}

/// 给有经纬度但没城市的记录补城市（离线 GeoNames）
pub fn fill_cities(cfg: &crate::config::Config, conn: &Connection) -> Result<usize> {
    let geo = Geo::load(std::path::Path::new(&cfg.cache_dir));
    let rows: Vec<(i64, f64, f64)> = {
        let mut st = conn.prepare("SELECT id,lat,lon FROM media WHERE lat IS NOT NULL AND (city IS NULL OR city='')")?;
        let it = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        it.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut n = 0;
    for (id, lat, lon) in rows {
        if let Some(c) = geo.locate(lat, lon) {
            conn.execute("UPDATE media SET city=?2 WHERE id=?1", rusqlite::params![id, c])?;
            n += 1;
        }
    }
    println!("补城市: {}", n);
    Ok(n)
}
