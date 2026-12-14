use anyhow::Result;
use rusqlite::{params, Connection};
use std::path::Path;

pub const SCHEMA: &str = r#"
PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS media (
  id          INTEGER PRIMARY KEY,
  path        TEXT UNIQUE NOT NULL,
  source      TEXT NOT NULL,
  name        TEXT NOT NULL,
  kind        TEXT NOT NULL,
  bytes       INTEGER,
  mtime       INTEGER,
  key         TEXT NOT NULL,        -- 缩略图键（sha1(相对路径) 前 16 位）
  taken_at    TEXT,                 -- YYYY-MM-DDTHH:MM:SS（本地）
  camera      TEXT,
  width       INTEGER,
  height      INTEGER,
  duration    REAL,
  lat         REAL,
  lon         REAL,
  city        TEXT,
  is_screenshot INTEGER DEFAULT 0,
  sys         TEXT,                 -- 来源目录（LUO/手机/…）
  broken      INTEGER DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_media_time ON media(taken_at);
CREATE INDEX IF NOT EXISTS idx_media_key  ON media(key);
"#;

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let conn = Connection::open(path)?;
    conn.execute_batch("PRAGMA busy_timeout=15000;")?;
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

#[derive(Debug, Clone)]
pub struct Media {
    pub id: i64,
    pub path: String,
    pub source: String,
    pub sys: String,
    pub name: String,
    pub kind: String,
    pub key: String,
    pub taken_at: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub city: Option<String>,
    pub duration: Option<f64>,
    pub is_screenshot: bool,
    pub camera: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub bytes: i64,
    pub city_src: Option<String>,
    pub caption: Option<String>,
}

pub fn upsert_file(
    conn: &Connection,
    path: &str,
    source: &str,
    sys: &str,
    name: &str,
    kind: &str,
    bytes: i64,
    mtime: i64,
    key: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO media(path,source,sys,name,kind,bytes,mtime,key)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(path) DO UPDATE SET
            bytes=excluded.bytes, mtime=excluded.mtime,
            source=excluded.source, sys=excluded.sys, name=excluded.name, kind=excluded.kind, key=excluded.key",
        params![path, source, sys, name, kind, bytes, mtime, key],
    )?;
    Ok(())
}

pub fn need_meta(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut st = conn.prepare(
        "SELECT id, path, kind FROM media WHERE taken_at IS NULL AND broken=0 ORDER BY id",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn set_meta(
    conn: &Connection,
    id: i64,
    taken_at: Option<&str>,
    camera: Option<&str>,
    w: Option<i64>,
    h: Option<i64>,
    duration: Option<f64>,
    lat: Option<f64>,
    lon: Option<f64>,
    city: Option<&str>,
    shot: bool,
) -> Result<()> {
    conn.execute(
        "UPDATE media SET taken_at=?2, camera=?3, width=?4, height=?5, duration=?6,
            lat=?7, lon=?8, city=?9, is_screenshot=?10 WHERE id=?1",
        params![id, taken_at, camera, w, h, duration, lat, lon, city, if shot { 1 } else { 0 }],
    )?;
    Ok(())
}

pub fn all_media(conn: &Connection) -> Result<Vec<Media>> {
    let mut st = conn.prepare(
        "SELECT id,path,source,sys,name,kind,key,taken_at,lat,lon,city,duration,is_screenshot,camera,width,height,bytes,city_src,caption
         FROM media WHERE broken=0
         ORDER BY COALESCE(taken_at,'0000') DESC, path ASC",
    )?;
    let it = st.query_map([], |r| {
        Ok(Media {
            id: r.get(0)?,
            path: r.get(1)?,
            source: r.get(2)?,
            sys: r.get(3)?,
            name: r.get(4)?,
            kind: r.get(5)?,
            key: r.get(6)?,
            taken_at: r.get(7)?,
            lat: r.get(8)?,
            lon: r.get(9)?,
            city: r.get(10)?,
            duration: r.get(11)?,
            is_screenshot: r.get::<_, i64>(12)? != 0,
            camera: r.get(13)?,
            width: r.get(14)?,
            height: r.get(15)?,
            bytes: r.get(16)?,
            city_src: r.get(17)?,
            caption: r.get(18)?,
        })
    })?;
    Ok(it.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn stats(conn: &Connection) -> Result<(i64, i64, i64, String)> {
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM media WHERE broken=0", [], |r| r.get(0))?;
    let vids: i64 = conn.query_row("SELECT COUNT(*) FROM media WHERE kind='video'", [], |r| r.get(0))?;
    let no_time: i64 = conn.query_row("SELECT COUNT(*) FROM media WHERE taken_at IS NULL", [], |r| r.get(0))?;
    let bytes: i64 = conn.query_row("SELECT COALESCE(SUM(bytes),0) FROM media", [], |r| r.get(0))?;
    Ok((total, vids, no_time, format!("{:.1} GB", bytes as f64 / 1e9)))
}
