use crate::config::Config;
use crate::db::{self, Media};
use crate::util;
use crate::webvideo;
use anyhow::Result;
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const PER_PAGE: usize = 500;
/// 静态资源版本号：改 app.js/app.css 后 +1，强制浏览器重新拉取
const ASSET_VER: &str = "31";

pub fn run(cfg: &Config, conn: &Connection) -> Result<()> {
    let media = db::all_media(conn)?;
    let user_tags = build_user_tags(&media);
    if !user_tags.is_empty() { println!("用户标注标签: {} 条", user_tags.values().map(|v| v.len()).sum::<usize>()); }
    load_tagmap(conn, &user_tags);
    load_personmap(conn);
    println!("渲染 {} 个媒体 → {}", media.len(), cfg.site_dir);
    let site = Path::new(&cfg.site_dir);
    fs::create_dir_all(site.join("assets"))?;
    fs::create_dir_all(site.join("t"))?;
    for d in ["p", "f", "s", "starred", "c"] {
        fs::create_dir_all(site.join(d))?;
    }

    // 静态资源
    fs::write(site.join("assets/app.css"), include_str!("../assets/app.css"))?;
    fs::write(site.join("assets/app.js"), include_str!("../assets/app.js"))?;
    fs::write(site.join("assets/pad.js"), include_str!("../assets/pad.js"))?;
    fs::copy(Path::new("assets/leaflet.js"), site.join("assets/leaflet.js"))?;
    fs::copy(Path::new("assets/leaflet.css"), site.join("assets/leaflet.css"))?;

    // 分组：year -> month -> Vec<Media>
    let mut years: BTreeMap<String, BTreeMap<String, Vec<usize>>> = BTreeMap::new();
    for (i, m) in media.iter().enumerate() {
        let (y, mo) = split_time(m.taken_at.as_deref());
        years.entry(y).or_default().entry(mo).or_default().push(i);
    }

    // 首页 / 时间线
    write_home(cfg, &media, &years)?;
    write_timeline_index(cfg, &media, &years)?;
    write_onthisday(cfg, &media)?;

    for (y, months) in &years {
        let mut mcount: Vec<(String, usize, usize)> = Vec::new();
        for (mo, ids) in months {
            mcount.push((mo.clone(), ids.len(), ids[0]));
        }
        write_year(cfg, &media, y, &mcount)?;
        for (mo, ids) in months {
            write_month(cfg, &media, y, mo, ids)?;
        }
    }

    write_viewer(cfg)?;
    write_random(cfg, &years)?;
    write_clock(cfg)?;
    write_frame(cfg)?;
    write_tags(cfg, &media, conn, &user_tags)?;
    write_map(cfg, &media)?;
    write_places(cfg, &media, &years)?;
    let pnames = build_person_names();
    write_people(cfg, &media, conn, &pnames)?;
    write_relations(cfg, conn, &pnames)?;
    write_sources(cfg, &media)?;
    write_search(cfg, &media)?;
    println!("渲染完成");
    Ok(())
}

fn year_crumbs(y: &str) -> Vec<(String, String)> {
    vec![("相册".into(), "/".into()), ("时间线".into(), "/t/".into()), (format!("{}年", y), String::new())]
}

fn split_time(t: Option<&str>) -> (String, String) {
    match t {
        Some(s) if s.len() >= 7 => (s[0..4].to_string(), s[5..7].to_string()),
        _ => ("0000".into(), "00".into()),
    }
}

fn date_label(m: &Media) -> String {
    match m.taken_at.as_deref() {
        Some(s) if s.len() >= 10 => {
            let y: i32 = s[0..4].parse().unwrap_or(0);
            let mo: u32 = s[5..7].parse().unwrap_or(1);
            let d: u32 = s[8..10].parse().unwrap_or(1);
            format!("{}年{}月{}日", y, mo, d)
        }
        _ => "未知日期".into(),
    }
}

fn thumb_url(cfg: &Config, key: &str, size: u32) -> String {
    format!("{}/thumbs/{}/{}_{}.jpg", cfg.site_url, &key[..2.min(key.len())], key, size)
}

fn orig_url(cfg: &Config, m: &Media) -> String {
    // m.path 是 Mac 路径；用 source 的 nas 前缀还原
    // 简化：直接用 source 名 + 相对路径
    let src = cfg.sources.iter().find(|s| s.name == m.source);
    if let Some(s) = src {
        if let Ok(rel) = Path::new(&m.path).strip_prefix(Path::new(&s.local)) {
            let nas = format!("{}/{}", s.nas, rel.to_string_lossy());
            return cfg.url_of_nas(&nas);
        }
    }
    cfg.url_of_nas(&m.path)
}

fn page_shell(cfg: &Config, title: &str, active: &str, crumbs: &[(String, String)], body: &str) -> String {
    let nav = [
        ("/", "🖼", "照片"), ("/t/", "🕒", "时间线"), ("/onthisday/", "🗓", "往年"), ("/c/", "📁", "合集"), ("/tags/", "☁️", "标签"), ("/p/", "📍", "地点"), ("/map/", "🗺", "地图"),
        ("/f/", "👤", "人物"), ("/r/", "🕸", "关系"), ("/s/", "🏷", "场景"), ("/starred/", "⭐", "收藏"),
    ];
    let links = nav.iter().map(|(h, i, n)| {
        let cls = if *h == active { "on" } else { "" };
        format!(r#"<a href="{}{}" class="{}">{} {}</a>"#, cfg.site_url, h, cls, i, n)
    }).collect::<Vec<_>>().join("");
    let crumb_html = if crumbs.is_empty() {
        String::new()
    } else {
        let mut h = String::from(r#"<div class="crumbs">"#);
        for (i, (label, path)) in crumbs.iter().enumerate() {
            if i > 0 { h.push_str(r#"<span class="sep">/</span>"#); }
            if path.is_empty() {
                h.push_str(&format!(r#"<span class="cur">{}</span>"#, util::html_escape(label)));
            } else {
                h.push_str(&format!(r#"<a href="{}{}">{}</a>"#, cfg.site_url, path, util::html_escape(label)));
            }
        }
        h.push_str("</div>");
        h
    };
    let _ = active;
    format!(r#"<!doctype html><html lang="zh"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title} · 相册</title><link rel="stylesheet" href="{site}/assets/app.css?v={ver}"></head>
<body>
<div class="top">
  <a class="logo" href="{site}/"><span class="dot"></span>相册</a>
  <form class="search" action="{site}/search/"><span>🔍</span><input name="q" placeholder="搜索年份、地点、文件名…"></form>
  <div class="avatar">蔡</div>
</div>
<div class="topnav">{links}</div>
<div class="main">{crumbs}{body}</div>
<script>window.SITE="{site}";</script>
<script src="{site}/assets/app.js?v={ver}"></script>
<script src="{site}/assets/pad.js?v={ver}"></script>
</body></html>"#,
        title = util::html_escape(title),
        site = cfg.site_url,
        ver = ASSET_VER,
        links = links,
        crumbs = crumb_html,
        body = body)
}

fn tile(cfg: &Config, m: &Media, href: &str) -> String {
    let badge = if m.kind == "video" {
        match m.duration {
            Some(d) if d >= 1.0 => format!(r#"<span class="badge">▶ {}</span>"#, fmt_dur(d)),
            _ => r#"<span class="badge">▶</span>"#.to_string(),
        }
    } else { String::new() };
    format!(
        r#"<a class="tile" href="{}"><img loading="lazy" src="{}" alt="" onerror="this.style.opacity=0">{}</a>"#,
        href, thumb_url(cfg, &m.key, 320), badge)
}

fn fmt_dur(s: f64) -> String {
    let s = s.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn write_home(cfg: &Config, media: &[Media], years: &BTreeMap<String, BTreeMap<String, Vec<usize>>>) -> Result<()> {
    let mut body = String::from("<h1>相册</h1>");
    // 相框仪表盘（ES5 pad.js 填时钟/天气）
    body.push_str(&format!(
        r##"<div class="padbar">
  <a class="padcard" id="padclock" href="{site}/clock/"><span class="ptime" id="padtime">--:--</span><span class="pdate" id="paddate"></span><span class="plabel">🕐 全屏时钟</span></a>
  <a class="padcard" id="padplay" href="{site}/frame/"><span class="pbig">▶</span><span class="plabel">随机播放全部</span></a>
  <div class="padcard padw" id="padw">天气加载中…</div>
  <a class="padcard padfull" id="padfull" href="javascript:void(0)"><span class="pbig">⛶</span><span class="plabel">全屏</span></a>
</div>"##, site = cfg.site_url));
    // 年份卡片
    body.push_str(r#"<h2>按年份 <a class="more" href="/t/">时间线</a></h2><div class="row">"#);
    for (y, months) in years.iter().rev() {
        if y == "0000" { continue; }
        let ids: Vec<usize> = months.values().flatten().copied().collect();
        if ids.is_empty() { continue; }
        let cover = &media[*months.iter().next_back().map(|(_, v)| &v[0]).unwrap()];
        body.push_str(&format!(
            r#"<a class="cardplace" href="{}/t/{}/"><img loading="lazy" src="{}"><b>{}</b></a>"#,
            cfg.site_url, y, thumb_url(cfg, &cover.key, 320), y));
    }
    body.push_str("</div>");
    // 往年今日（app.js 按浏览器"今天"填充）
    body.push_str(r#"<h2 id="otdh">往年今日 <span class="more"><a id="otdday">往年同日 ›</a> · <a id="otdmonth">往年同月 ›</a></span></h2><div class="row" id="otdrow"></div>"#);
    // 最近
    body.push_str(&format!(r#"<h2>最近 <span class="more">{} 项</span></h2><div class="grid">"#, media.len()));
    for (i, m) in media.iter().enumerate().take(48) {
        let (y, mo) = split_time(m.taken_at.as_deref());
        // 查看器按"月"取列表，索引必须是该月内的序号
        let local = years.get(&y).and_then(|ms| ms.get(&mo))
            .and_then(|ids| ids.iter().position(|&x| x == i)).unwrap_or(0);
        body.push_str(&tile(cfg, m, &format!("{}/viewer.html?src=t/{}/{}&i={}", cfg.site_url, y, mo, local)));
    }
    body.push_str("</div>");
    fs::write(Path::new(&cfg.site_dir).join("index.html"),
              page_shell(cfg, "相册", "/", &[], &body))?;
    Ok(())
}

fn write_timeline_index(cfg: &Config, media: &[Media],
                        years: &BTreeMap<String, BTreeMap<String, Vec<usize>>>) -> Result<()> {
    let mut body = String::from("<h1>时间线</h1>");
    for (y, months) in years.iter().rev() {
        if y == "0000" { continue; }
        let ids: Vec<usize> = months.values().flatten().copied().collect();
        if ids.is_empty() { continue; }
        let cover = &media[*months.iter().next_back().map(|(_, v)| &v[0]).unwrap()];
        body.push_str(&format!(
            r#"<div class="yearbar">{}年</div><div class="months"><a class="month" href="{}/t/{}/"><img loading="lazy" src="{}"><div class="t"><span>全年</span><span>{} 项</span></div></a></div>"#,
            y, cfg.site_url, y, thumb_url(cfg, &cover.key, 320), ids.len()));
    }
    fs::write(Path::new(&cfg.site_dir).join("t/index.html"),
              page_shell(cfg, "时间线", "/t/", &[("相册".into(), "/".into()), ("时间线".into(), "".into())], &body))?;
    Ok(())
}

fn write_year(cfg: &Config, media: &[Media], y: &str, months: &[(String, usize, usize)]) -> Result<()> {
    let dir = Path::new(&cfg.site_dir).join("t").join(y);
    fs::create_dir_all(&dir)?;
    let mut body = format!("<h1>{}年</h1><div class=\"months\">", y);
    for (mo, count, first) in months.iter().rev() {
        let cover = &media[*first];
        body.push_str(&format!(
            r#"<a class="month" href="{}/t/{}/{}/"><img loading="lazy" src="{}"><div class="t"><span>{}月</span><span>{} 项</span></div></a>"#,
            cfg.site_url, y, mo, thumb_url(cfg, &cover.key, 320), mo, count));
    }
    body.push_str("</div>");
    fs::write(dir.join("index.html"), page_shell(cfg, &format!("{}年", y), "/t/", &crate::render::year_crumbs(y), &body))?;
    Ok(())
}

/// 查看器用的单条 JSON（月份/地点/人物/场景 共用）
thread_local! {
    static TAGMAP: std::cell::RefCell<Option<std::collections::HashMap<i64, Vec<String>>>> = std::cell::RefCell::new(None);
}
fn load_tagmap(conn: &Connection, user_tags: &std::collections::HashMap<i64, Vec<String>>) {
    let mut map: std::collections::HashMap<i64, Vec<String>> = std::collections::HashMap::new();
    if let Ok(mut st) = conn.prepare("SELECT media_id, tag FROM tags") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
            for row in rows.flatten() { map.entry(row.0).or_default().push(row.1); }
        }
    }
    for (id, tags) in user_tags { map.entry(*id).or_default().extend(tags.iter().cloned()); }
    TAGMAP.with(|t| *t.borrow_mut() = Some(map));
}

thread_local! {
    static PPMAP: std::cell::RefCell<Option<std::collections::HashMap<i64, Vec<i64>>>> = std::cell::RefCell::new(None);
}
fn load_personmap(conn: &Connection) {
    let mut map: std::collections::HashMap<i64, Vec<i64>> = std::collections::HashMap::new();
    if let Ok(mut st) = conn.prepare("SELECT media_id, person_id FROM faces WHERE person_id IS NOT NULL") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
            for (mid, pid) in rows.flatten() { map.entry(mid).or_default().push(pid); }
        }
    }
    for v in map.values_mut() { v.sort(); v.dedup(); }
    PPMAP.with(|t| *t.borrow_mut() = Some(map));
}

/// 从 NAS CGI 拉用户主动标注（jsonl：{key, note, tags}）；拉不到就空，查看器端仍实时显示
fn build_user_tags(media: &[Media]) -> std::collections::HashMap<i64, Vec<String>> {
    let mut out: std::collections::HashMap<i64, Vec<String>> = std::collections::HashMap::new();
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_millis(2000)).build();
    let txt = match agent.get("http://127.0.0.1:18091/apps/photo/annot.cgi").call() {
        Ok(r) => r.into_string().unwrap_or_default(),
        Err(_) => return out,
    };
    let key2id: std::collections::HashMap<&str, i64> = media.iter().map(|m| (m.key.as_str(), m.id)).collect();
    for line in txt.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            if let (Some(k), Some(tags)) = (v["key"].as_str(), v["tags"].as_array()) {
                if let Some(&id) = key2id.get(k) {
                    let e = out.entry(id).or_default();
                    for t in tags.iter().filter_map(|x| x.as_str()) { e.push(t.to_string()); }
                }
            }
        }
    }
    out
}

/// 从 NAS CGI 拉人物命名（jsonl：{"id":1,"name":"小明"}）
fn build_person_names() -> std::collections::HashMap<i64, String> {
    let mut out: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_millis(2000)).build();
    let txt = match agent.get("http://127.0.0.1:18091/apps/photo/pname.cgi").call() {
        Ok(r) => r.into_string().unwrap_or_default(),
        Err(_) => return out,
    };
    for line in txt.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            if let (Some(id), Some(name)) = (v["id"].as_i64(), v["name"].as_str()) {
                let n = name.trim();
                if !n.is_empty() { out.insert(id, n.to_string()); }
            }
        }
    }
    out
}

/// 「标签」云：VLM 标签 + 用户主动标注的标签，合并计数，字号 ∝ 频次
fn write_tags(cfg: &Config, media: &[Media], conn: &Connection,
              user_tags: &std::collections::HashMap<i64, Vec<String>>) -> Result<()> {
    let mut cm: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    {
        let mut st = conn.prepare("SELECT tag, COUNT(*) FROM tags GROUP BY tag")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)))?;
        for r in rows { let (t, c) = r?; *cm.entry(t).or_default() += c; }
    }
    let mut id2idx: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    for (i, m) in media.iter().enumerate() { id2idx.insert(m.id, i); }
    // 用户标签合并计数 + 每标签的媒体下标
    let mut user_ids_by_tag: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (id, tags) in user_tags {
        if let Some(&i) = id2idx.get(id) {
            for t in tags {
                *cm.entry(t.clone()).or_default() += 1;
                user_ids_by_tag.entry(t.clone()).or_default().push(i);
            }
        }
    }
    let mut counts: Vec<(String, usize)> = cm.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let dir = Path::new(&cfg.site_dir).join("tags");
    fs::create_dir_all(&dir)?;
    let mut cloud = String::from("<h1>标签</h1>");
    let total_tags: usize = counts.iter().map(|c| c.1).sum();
    cloud.push_str(&format!("<p style=\"color:#5f6368;margin:0 0 14px\">{} 个标签 · {} 条标签 · 云展示 Top 1500（其余在查看器标签芯片里）</p><div class=\"cloud\">", counts.len(), total_tags));
    // 长尾标签近乎每照片一个词，全渲染会成链接墙；云只展示高频的
    for (tag, c) in counts.iter().take(1500) {
        let size = (11.0 + 3.2 * (*c as f64).ln()).min(34.0);
        cloud.push_str(&format!("<a href=\"{}/tags/{}\" style=\"font-size:{:.0}px\">{}</a>",
            cfg.site_url, tag.replace('/', "-"), size, util::html_escape(tag)));
    }
    cloud.push_str("</div>");
    fs::write(dir.join("index.html"), page_shell(cfg, "标签", "/tags/",
        &[("相册".into(), "/".into()), ("标签".into(), String::new())], &cloud))?;

    for (tag, _) in &counts {
        // 目录名用原文：浏览器请求时自动百分号编码，lighttpd 解码后正好对上
        let slug = tag.replace('/', "-");
        let mut ids: Vec<usize> = Vec::new();
        {
            let mut st = conn.prepare("SELECT media_id FROM tags WHERE tag=?1")?;
            let rows = st.query_map(rusqlite::params![tag], |r| Ok(r.get::<_, i64>(0)?))?;
            for id in rows.flatten() { if let Some(&i) = id2idx.get(&id) { ids.push(i); } }
        }
        if let Some(u) = user_ids_by_tag.get(tag) { ids.extend(u.iter().copied()); }
        ids.sort(); ids.dedup();
        if ids.is_empty() { continue; }
        write_collection(cfg, media, &ids, &format!("tags/{}", slug), tag, "/tags/", &format!("tags/{}", slug),
            &[("相册".into(), "/".into()), ("标签".into(), "/tags/".into()), (tag.clone(), String::new())])?;
    }
    Ok(())
}

/// 「地图」：GPS 实拍点（红）+ 推断地点城市质心点（蓝），Leaflet canvas 渲染
fn write_map(cfg: &Config, media: &[Media]) -> Result<()> {
    let geo = crate::geo::Geo::load(Path::new(&cfg.cache_dir));
    let mut pts: Vec<String> = Vec::new();
    let mut city_first: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for m in media {
        if let (Some(lat), Some(lon)) = (m.lat, m.lon) {
            pts.push(format!(r#"{{"lat":{:.5},"lon":{:.5},"t":"{}","k":"{}","n":"{}","d":"{}","c":"{}"}}"#,
                lat, lon, m.key, if m.kind == "video" { "v" } else { "i" },
                util::json_escape(&m.name), util::json_escape(&date_label(m)),
                util::json_escape(m.city.as_deref().unwrap_or(""))));
        } else if let Some(c) = m.city.as_deref() {
            let e = city_first.entry(c.to_string()).or_insert((m.key.clone(), 0));
            e.1 += 1;
        }
    }
    for (c, (key, n)) in city_first {
        if let Some((lat, lon)) = geo.find(&c) {
            pts.push(format!(r#"{{"lat":{:.5},"lon":{:.5},"t":"{}","c":"{}","count":{}}}"#,
                lat, lon, key, util::json_escape(&c), n));
        }
    }
    let dir = Path::new(&cfg.site_dir).join("map");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("points.json"), format!("[{}]", pts.join(",")))?;

    let body = format!(r##"<h1>地图</h1>
<p style="color:#5f6368;margin:0 0 10px">{n} 个点 · <span style="color:#d93025">●</span> 有 GPS 实拍 · <span style="color:#1a73e8">●</span> 城市推断（质心，数字=张数）</p>
<div id="map" style="height:calc(100vh - 190px);border-radius:12px;overflow:hidden"></div>
<script src="{site}/assets/leaflet.js?v={ver}"></script>
<script>
const SITE = "{site}";
fetch(SITE + "/map/points.json").then(r => r.json()).then(pts => {{
  const map = L.map("map", {{ renderer: L.canvas() }}).setView([34, 110], 4);
  L.tileLayer("https://tile.openstreetmap.org/{{z}}/{{x}}/{{y}}.png", {{ attribution: "© OpenStreetMap", maxZoom: 18 }}).addTo(map);
  const layers = [];
  pts.forEach(p => {{
    const inf = !!p.count;
    const html = `<img src="${{SITE}}/thumbs/${{p.t.slice(0,2)}}/${{p.t}}_320.jpg" style="width:140px;border-radius:6px"><br>${{p.d || ""}} ${{p.n || ""}}${{p.c ? " · " + p.c : ""}}${{inf ? " · " + p.count + " 张" : ""}}`;
    const mk = L.circleMarker([p.lat, p.lon], {{ radius: inf ? 5 : 3.5, color: inf ? "#1a73e8" : "#d93025", fillColor: inf ? "#1a73e8" : "#d93025", fillOpacity: .75, weight: 1 }});
    mk.bindPopup(html);
    layers.push(mk);
  }});
  L.layerGroup(layers).addTo(map);
  if (pts.length) map.fitBounds(L.latLngBounds(pts.map(p => [p.lat, p.lon])), {{ padding: [30, 30] }});
}});
</script>"##,
        n = pts.len(), site = cfg.site_url, ver = ASSET_VER);
    fs::write(dir.join("index.html"), page_shell(cfg, "地图", "/map/",
        &[("相册".into(), "/".into()), ("地图".into(), String::new())], &body))?;
    Ok(())
}

fn item_json(cfg: &Config, m: &Media) -> String {
    // 视频若有网页版 MP4，则提供 w 字段供浏览器播放（.MOV 容器多数浏览器不支持）
    let w = if m.kind == "video" && webvideo::web_path(cfg, &m.key).exists() {
        format!(r#""w":"{}/media/{}.mp4","#, cfg.site_url, m.key)
    } else {
        String::new()
    };
    let p = m.city.as_deref().map(util::slug).unwrap_or_default();
    let cap = m.caption.as_deref().filter(|s| !s.is_empty()).unwrap_or("");
    let tg = TAGMAP.with(|t| t.borrow().as_ref().and_then(|mm| mm.get(&m.id).cloned()).unwrap_or_default());
    let tg_json = format!("[{}]", tg.iter().map(|t| format!("\"{}\"", util::json_escape(t))).collect::<Vec<_>>().join(","));
    let pp = PPMAP.with(|t| t.borrow().as_ref().and_then(|mm| mm.get(&m.id).cloned()).unwrap_or_default());
    let pp_json = format!("[{}]", pp.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
    let px = match (m.width, m.height) { (Some(w), Some(h)) => format!("{}×{}", w, h), _ => String::new() };
    format!(
        r#"{{"n":"{}","d":"{}","t":"{}","k":"{}",{}"o":"{}","c":"{}","cs":"{}","p":"{}","meta":"{}","dur":{},"px":"{}","sz":{},"cap":"{}","tg":{},"pp":{}}}"#,
        util::json_escape(&m.name),
        util::json_escape(&date_label(m)),
        m.key,
        if m.kind == "video" { "v" } else { "i" },
        w,
        util::json_escape(&orig_url(cfg, m)),
        util::json_escape(m.city.as_deref().unwrap_or("")),
        m.city_src.as_deref().unwrap_or(""),
        p,
        util::json_escape(m.camera.as_deref().unwrap_or("")),
        m.duration.map(|d| format!("{:.1}", d)).unwrap_or_else(|| "null".into()),
        px,
        m.bytes,
        util::json_escape(cap),
        tg_json,
        pp_json,
    )
}

/// 生成一个"集合"页面：list.json + 分页网格
/// rel_dir 例："p/ab12cd34"、"t/2014/11"；src 例："p/ab12cd34"
fn write_collection(cfg: &Config, media: &[Media], ids: &[usize],
                    rel_dir: &str, title: &str, active: &str, src: &str,
                    crumbs: &[(String, String)]) -> Result<()> {
    let dir = Path::new(&cfg.site_dir).join(rel_dir);
    fs::create_dir_all(&dir)?;

    let items: Vec<String> = ids.iter().map(|&i| item_json(cfg, &media[i])).collect();
    fs::write(dir.join("list.json"), format!(r#"{{"items":[{}]}}"#, items.join(",")))?;

    let pages = (ids.len() + PER_PAGE - 1) / PER_PAGE;
    for p in 0..pages.max(1) {
        let start = p * PER_PAGE;
        let end = (start + PER_PAGE).min(ids.len());
        let mut body = format!(
            "<h1>{} <span style=\"color:#5f6368;font-size:14px;font-weight:400\">{} 项</span></h1><div class=\"grid\">",
            util::html_escape(title), ids.len());
        for (k, &i) in ids[start..end].iter().enumerate() {
            let m = &media[i];
            body.push_str(&tile(cfg, m, &format!("{}/viewer.html?src={}&i={}", cfg.site_url, src, start + k)));
        }
        body.push_str("</div>");
        if pages > 1 {
            body.push_str(r#"<div class="pager">"#);
            if p > 0 {
                let prev = if p == 1 { "index.html".to_string() } else { format!("p{}.html", p) };
                body.push_str(&format!(r#"<a href="{}">← 上一页</a>"#, prev));
            }
            body.push_str(&format!("<span style=\"padding:8px 0;color:#5f6368\">第 {}/{} 页</span>", p + 1, pages));
            if p + 1 < pages { body.push_str(&format!(r#"<a href="p{}.html">下一页 →</a>"#, p + 2)); }
            body.push_str("</div>");
        }
        let name = if p == 0 { "index.html".to_string() } else { format!("p{}.html", p + 1) };
        fs::write(dir.join(name), page_shell(cfg, title, active, crumbs, &body))?;
    }
    Ok(())
}

fn write_month(cfg: &Config, media: &[Media], y: &str, mo: &str, ids: &[usize]) -> Result<()> {
    write_collection(cfg, media, ids, &format!("t/{}/{}", y, mo),
                     &format!("{}年{}月", y, mo), "/t/", &format!("t/{}/{}", y, mo),
                     &[("相册".into(), "/".into()), ("时间线".into(), "/t/".into()),
                       (format!("{}年", y), format!("/t/{}/", y)),
                       (format!("{}月", mo), String::new())])
}

/// 「往年」：按 media 的 taken_at 预生成同日（366 个 MM-DD）与同月（12 个 MM）集合，前端按浏览器今天跳转
fn write_onthisday(cfg: &Config, media: &[Media]) -> Result<()> {
    let dir = Path::new(&cfg.site_dir).join("onthisday");
    fs::create_dir_all(&dir)?;

    let mut days: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut months: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut ymonths: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
    for (i, m) in media.iter().enumerate() {
        let t = match m.taken_at.as_deref() {
            Some(s) if s.len() >= 10 => s,
            _ => continue,
        };
        if &t[0..4] == "0000" { continue; }
        let yy = &t[0..4];
        let mm = &t[5..7];
        let dd = &t[8..10];
        months.entry(mm.to_string()).or_default().push(i);
        days.entry(format!("{}-{}", mm, dd)).or_default().push(i);
        ymonths.entry((yy.to_string(), mm.to_string())).or_default().push(i);
    }

    for (md, ids) in &days {
        let (mm, dd) = md.split_once('-').unwrap();
        let title = format!("同日 · {}月{}日", mm.trim_start_matches('0'), dd.trim_start_matches('0'));
        write_collection(cfg, media, ids, &format!("onthisday/day/{}", md), &title, "/onthisday/",
                         &format!("onthisday/day/{}", md),
                         &[("相册".into(), "/".into()), ("往年".into(), "/onthisday/".into()),
                           (title.clone(), String::new())])?;
    }
    // 往年同月：按 (年, 月) 生成集合（往年 = 往年同月的各个年份），并写 index.json 供 landing 页 JS 用
    for ((yy, mm), ids) in &ymonths {
        let title = format!("{}年{}月", yy, mm.trim_start_matches('0'));
        write_collection(cfg, media, ids, &format!("onthisday/month/{}-{}", yy, mm), &title, "/onthisday/",
                         &format!("onthisday/month/{}-{}", yy, mm),
                         &[("相册".into(), "/".into()), ("往年".into(), "/onthisday/".into()),
                           (format!("往年同月 · {}月", mm.trim_start_matches('0')), format!("/onthisday/month/{}/", mm)),
                           (title.clone(), String::new())])?;
    }
    let mut months_index: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for ((yy, mm), ids) in &ymonths {
        months_index.entry(mm.clone()).or_default().insert(yy.clone(), ids.len());
    }
    let months_json: Vec<String> = months_index.iter().map(|(mm, ys)| {
        let inner: Vec<String> = ys.iter().map(|(y, n)| format!("\"{}\":{}", y, n)).collect();
        format!("\"{}\":{{{}}}", mm, inner.join(","))
    }).collect();
    fs::write(dir.join("index.json"), format!(r#"{{"months":{{{}}}}}"#, months_json.join(",")))?;
    // 每个月一个 landing 页：JS 按浏览器今天列出「往年这个月」的年份入口（不含今年）
    for mm in months.keys() {
        let d = dir.join("month").join(mm);
        fs::create_dir_all(&d)?;
        if let Ok(rd) = fs::read_dir(&d) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n == "list.json" || (n.starts_with('p') && n.ends_with(".html")) {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
        let m_num = mm.trim_start_matches('0');
        let body = format!(r##"<h1>往年同月 · {}月</h1>
<p class="relhint">下面列出往年这个月的照片（不含今年）。</p>
<div class="months" id="otdmlist" data-mm="{}"></div>"##, m_num, mm);
        fs::write(d.join("index.html"), page_shell(cfg, &format!("往年同月 · {}月", m_num), "/onthisday/",
            &[("相册".into(), "/".into()), ("往年".into(), "/onthisday/".into()),
              (format!("往年同月 · {}月", m_num), String::new())], &body))?;
    }

    let body = r##"<h1>往年</h1>
<p class="relhint">按今天的日期列出往年同日 / 同月的照片和视频（用浏览器的“今天”计算）。</p>
<div class="months">
  <a class="month" id="otddaycard" href="#"><div class="t"><span id="otddayt">往年同日</span><span></span></div></a>
  <a class="month" id="otdmonthcard" href="#"><div class="t"><span id="otdmontht">往年同月</span><span></span></div></a>
</div>"##;
    fs::write(dir.join("index.html"), page_shell(cfg, "往年", "/onthisday/",
        &[("相册".into(), "/".into()), ("往年".into(), String::new())], body))?;
    Ok(())
}

/// 随机播放「所有」的分片清单：每个 年/月 一个 {s, n}
fn write_random(cfg: &Config, years: &BTreeMap<String, BTreeMap<String, Vec<usize>>>) -> Result<()> {
    let dir = Path::new(&cfg.site_dir).join("random");
    fs::create_dir_all(&dir)?;
    let mut parts: Vec<String> = Vec::new();
    for (y, months) in years {
        if y == "0000" { continue; }
        for (mo, ids) in months {
            if ids.is_empty() { continue; }
            parts.push(format!(r#"{{"s":"t/{}/{}","n":{}}}"#, y, mo, ids.len()));
        }
    }
    fs::write(dir.join("index.json"), format!("[{}]", parts.join(",")))?;
    Ok(())
}

/// 全屏时钟页 /clock/（ES5 pad.js）
fn write_clock(cfg: &Config) -> Result<()> {
    let dir = Path::new(&cfg.site_dir).join("clock");
    fs::create_dir_all(&dir)?;
    let html = format!(r##"<!doctype html><html lang="zh"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>时钟 · 相册</title>
<link rel="stylesheet" href="{site}/assets/app.css?v={ver}"></head><body class="clockpage">
<div class="clockwrap" id="clockwrap">
  <div class="clocktime" id="clockbig"><span id="clocktime">--:--</span><span class="clocksec" id="clocksec">:--</span></div>
  <div class="clockdate" id="clockdate"></div>
  <div class="clockw" id="clockw">天气加载中…</div>
  <div class="clockcal" id="clockcal">
    <div class="calhead" id="calhead"></div>
    <div class="calgrid" id="calgrid"></div>
  </div>
  <div class="clockbar">
    <button class="fbtn" id="clockmode" type="button">📅 日历</button>
    <button class="fbtn" id="clockin" type="button">⛶ 全屏</button>
    <button class="fbtn" id="clockout" type="button">⛶ 退出全屏</button>
    <a class="fbtn" href="{site}/" title="返回相册">←</a>
  </div>
</div>
<script>window.SITE="{site}";</script>
<script src="{site}/assets/pad.js?v={ver}"></script>
</body></html>"##, site = cfg.site_url, ver = ASSET_VER);
    fs::write(dir.join("index.html"), html)?;
    Ok(())
}

/// 全屏随机播放页 /frame/（ES5 pad.js）
fn write_frame(cfg: &Config) -> Result<()> {
    let dir = Path::new(&cfg.site_dir).join("frame");
    fs::create_dir_all(&dir)?;
    let html = format!(r##"<!doctype html><html lang="zh"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>随机播放 · 相册</title>
<link rel="stylesheet" href="{site}/assets/app.css?v={ver}"></head><body class="framepage hidebar">
<div class="framebox" id="framebox">
  <img id="frameimg" alt="">
  <div id="framevid"></div>
  <div class="frameinfo" id="finfo"></div>
  <div class="framemask" id="framemask">▶</div>
  <div class="framebar">
    <a class="fbtn" href="{site}/" title="返回相册">←</a>
    <button class="fbtn" id="fprev" type="button" title="上一张">⏮</button>
    <button class="fbtn" id="fpause" type="button" title="暂停/播放">⏸</button>
    <button class="fbtn" id="fnext" type="button" title="下一张">⏭</button>
    <button class="fbtn" id="frot" type="button" title="旋转">⟳</button>
    <button class="fbtn" id="fsound" type="button" title="声音">🔇</button>
    <button class="fbtn" id="ffullin" type="button" title="全屏">⛶ 全屏</button>
    <button class="fbtn" id="ffullout" type="button" title="退出全屏">⛶ 退出全屏</button>
  </div>
</div>
<script>window.SITE="{site}";</script>
<script src="{site}/assets/pad.js?v={ver}"></script>
</body></html>"##, site = cfg.site_url, ver = ASSET_VER);
    fs::write(dir.join("index.html"), html)?;
    Ok(())
}

fn write_viewer(cfg: &Config) -> Result<()> {
    let html = format!(r#"<!doctype html><html lang="zh"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>查看 · 相册</title>
<link rel="stylesheet" href="{site}/assets/app.css?v={ver}"></head><body>
<div class="vw" id="viewer">
  <div class="bar"><a href="javascript:history.back()">← 返回</a>
    <a href="{site}/" style="color:#9aa0a6">相册</a>
    <a id="votd" href="{site}/onthisday/" style="color:#9aa0a6">🗓 往年今日</a>
    <span style="color:#9aa0a6;font-size:12px;margin-left:auto">← → 切换 · Esc 返回</span></div>
  <div class="stage" id="vstage"></div>
  <div class="info" id="vinfo"></div>
  <div class="acts" id="vacts"></div>
  <div class="strip" id="vstrip"></div>
  <div class="vbtns" style="display:flex;gap:10px;justify-content:center;padding:10px;flex-wrap:wrap">
    <button class="btn" id="vprev">‹ 上一张</button>
    <button class="btn" id="vnext">下一张 ›</button>
    <button class="btn" id="vplay">▶ 播放</button>
    <button class="btn" id="vshuf">顺序</button>
  </div>
</div>
<script>window.SITE="{site}";</script>
<script src="{site}/assets/app.js?v={ver}"></script>
<script src="{site}/assets/pad.js?v={ver}"></script>
</body></html>"#, site = cfg.site_url, ver = ASSET_VER);
    fs::write(Path::new(&cfg.site_dir).join("viewer.html"), html)?;
    Ok(())
}

/// 「合集」：按照片源（顶层目录）归类，例如 LUO / video / iCloud / 二宝足球
fn write_sources(cfg: &Config, media: &[Media]) -> Result<()> {
    let mut by_src: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, m) in media.iter().enumerate() {
        by_src.entry(m.source.clone()).or_default().push(i);
    }
    let mut groups: Vec<(String, Vec<usize>)> = by_src.into_iter().collect();
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()));

    let mut body = String::from("<h1>合集</h1>");
    body.push_str(&format!(r#"<p style="color:#5f6368;margin:0 0 14px">{} 个来源</p><div class="grid">"#, groups.len()));
    for (srcname, ids) in &groups {
        let key = util::slug(srcname);
        let cover = &media[ids[0]];
        body.push_str(&format!(
            r#"<a class="cardplace" href="{}/c/{}/"><img loading="lazy" src="{}"><b>{} · {}</b></a>"#,
            cfg.site_url, key, thumb_url(cfg, &cover.key, 320),
            util::html_escape(srcname), ids.len()));
    }
    body.push_str("</div>");
    fs::write(Path::new(&cfg.site_dir).join("c/index.html"),
              page_shell(cfg, "合集", "/c/", &[("相册".into(), "/".into()), ("合集".into(), String::new())], &body))?;

    for (srcname, ids) in &groups {
        let key = util::slug(srcname);
        write_collection(cfg, media, ids, &format!("c/{}", key), srcname, "/c/", &format!("c/{}", key),
                         &[("相册".into(), "/".into()), ("合集".into(), "/c/".into()),
                           (srcname.clone(), String::new())])?;
    }
    Ok(())
}

fn write_places(cfg: &Config, media: &[Media], _years: &BTreeMap<String, BTreeMap<String, Vec<usize>>>) -> Result<()> {
    let dir = Path::new(&cfg.site_dir);

    // 按城市分组
    let mut by_city: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, m) in media.iter().enumerate() {
        if let Some(c) = m.city.as_deref() {
            if !c.is_empty() { by_city.entry(c.to_string()).or_default().push(i); }
        }
    }
    let mut groups: Vec<(String, Vec<usize>)> = by_city.into_iter().collect();
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));

    let mut places = String::from("<h1>地点</h1>");
    if groups.is_empty() {
        places.push_str(r#"<div class="empty">没有带 GPS 的照片。地点来自照片 EXIF 中的 GPS 坐标 + 离线城市库。</div>"#);
    } else {
        places.push_str(&format!(r#"<p style="color:#5f6368;margin:0 0 14px">{} 个城市/地区</p><div class="grid">"#, groups.len()));
        for (city, ids) in &groups {
            let key = util::slug(city);
            let cover = &media[ids[0]];
            places.push_str(&format!(
                r#"<a class="cardplace" href="{}/p/{}/"><img loading="lazy" src="{}"><b>{} · {}</b></a>"#,
                cfg.site_url, key, thumb_url(cfg, &cover.key, 320), util::html_escape(city), ids.len()));
        }
        places.push_str("</div>");
        for (city, ids) in &groups {
            let key = util::slug(city);
            write_collection(cfg, media, ids, &format!("p/{}", key), city, "/p/", &format!("p/{}", key),
                             &[("相册".into(), "/".into()), ("地点".into(), "/p/".into()),
                               (city.clone(), String::new())])?;
        }
    }
    fs::write(dir.join("p/index.html"), page_shell(cfg, "地点", "/p/",
        &[("相册".into(), "/".into()), ("地点".into(), String::new())], &places))?;

    let scenes = r#"<h1>场景</h1><div class="empty">场景分类将在 P3 阶段（Vision 图像分类）生成</div>"#;
    fs::write(dir.join("s/index.html"), page_shell(cfg, "场景", "/s/",
        &[("相册".into(), "/".into()), ("场景".into(), String::new())], scenes))?;

    let starred = r#"<h1>收藏</h1><div class="empty">收藏功能在 P5 阶段提供（cache/overrides.json 标记）</div>"#;
    fs::write(dir.join("starred/index.html"), page_shell(cfg, "收藏", "/starred/",
        &[("相册".into(), "/".into()), ("收藏".into(), String::new())], starred))?;
    Ok(())
}

/// 「人物」：人脸聚类结果（cache/album.db 的 persons + faces 表）
fn write_people(cfg: &Config, media: &[Media], conn: &Connection,
                names: &std::collections::HashMap<i64, String>) -> Result<()> {
    use std::collections::HashMap;
    let dir = Path::new(&cfg.site_dir).join("f");
    fs::create_dir_all(&dir)?;

    let mut idx_by_id: HashMap<i64, usize> = HashMap::with_capacity(media.len());
    for (i, m) in media.iter().enumerate() {
        idx_by_id.insert(m.id, i);
    }

    let mut persons: Vec<(i64, String, i64)> = Vec::new();
    if let Ok(mut st) = conn.prepare("SELECT id, name, photos FROM persons ORDER BY photos DESC, id") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))) {
            for r in rows.flatten() { persons.push(r); }
        }
    }

    if persons.is_empty() {
        let html = r#"<h1>人物</h1><div class="empty">人物识别结果尚未生成（先跑 scripts/faces/detect.py + cluster.py）</div>"#;
        fs::write(dir.join("index.html"), page_shell(cfg, "人物", "/f/",
            &[("相册".into(), "/".into()), ("人物".into(), String::new())], html))?;
        return Ok(());
    }

    let mut cards = String::from("<h1>人物</h1>");
    cards.push_str(&format!(
        r#"<p style="color:#5f6368;margin:0 0 14px">{} 个人物 · 本机人脸识别聚类（按照片数排序）</p><div class="pgrid">"#,
        persons.len()));

    for (pid, dbname, _photos) in &persons {
        let name = names.get(pid).cloned().unwrap_or_else(|| dbname.clone());
        let mut ids: Vec<usize> = Vec::new();
        if let Ok(mut st) = conn.prepare("SELECT DISTINCT media_id FROM faces WHERE person_id=?") {
            if let Ok(rows) = st.query_map([pid], |r| r.get::<_, i64>(0)) {
                for mid in rows.flatten() {
                    if let Some(&i) = idx_by_id.get(&mid) { ids.push(i); }
                }
            }
        }
        ids.sort();
        ids.dedup();
        if ids.is_empty() { continue; }

        cards.push_str(&format!(
            r#"<div class="person" data-pid="{pid}"><a class="ph" href="{site}/f/{pid}/"><img loading="lazy" src="{site}/faces/{pid}.jpg" alt=""></a><b class="pn">{name}</b><br><span>{n} 张</span><br><a href="javascript:void(0)" class="pnbtn" data-pid="{pid}">✏️ 标注</a></div>"#,
            site = cfg.site_url, pid = pid, name = util::html_escape(&name), n = ids.len()));

        write_collection(cfg, media, &ids, &format!("f/{}", pid), &name, "/f/", &format!("f/{}", pid),
                         &[("相册".into(), "/".into()), ("人物".into(), "/f/".into()),
                           (name.clone(), String::new())])?;
    }
    cards.push_str("</div>");

    fs::write(dir.join("index.html"), page_shell(cfg, "人物", "/f/",
        &[("相册".into(), "/".into()), ("人物".into(), String::new())], &cards))?;
    Ok(())
}

/// 「人物关系图」：同图共现（faces 按 media_id 聚合，人物两两计数）→ site/r/graph.json + site/r/index.html
fn write_relations(cfg: &Config, conn: &Connection,
                   names: &std::collections::HashMap<i64, String>) -> Result<()> {
    use std::collections::HashMap;
    let dir = Path::new(&cfg.site_dir).join("r");
    fs::create_dir_all(&dir)?;

    // 节点：persons（名字用 pname.cgi 覆盖名）
    let mut nodes_json: Vec<String> = Vec::new();
    if let Ok(mut st) = conn.prepare("SELECT id, name, photos, faces FROM persons ORDER BY photos DESC, id") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?,
                                                   r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))) {
            for (id, dbname, photos, faces) in rows.flatten() {
                let name = names.get(&id).cloned().unwrap_or(dbname);
                nodes_json.push(format!(
                    r#"{{"id":{},"name":"{}","photos":{},"faces":{}}}"#,
                    id, util::json_escape(&name), photos, faces));
            }
        }
    }

    // 同图共现：每张 media 下出现的不同人物，两两计数（media 内已按 person_id 去重 → 不会自环）
    let mut by_media: HashMap<i64, Vec<i64>> = HashMap::new();
    if let Ok(mut st) = conn.prepare(
        "SELECT media_id, person_id FROM faces WHERE person_id IS NOT NULL GROUP BY media_id, person_id") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
            for (mid, pid) in rows.flatten() {
                by_media.entry(mid).or_default().push(pid);
            }
        }
    }
    let mut pairs: HashMap<(i64, i64), i64> = HashMap::new();
    for (_mid, mut ids) in by_media {
        ids.sort();
        ids.dedup();
        if ids.len() < 2 { continue; }
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                *pairs.entry((ids[i], ids[j])).or_insert(0) += 1;
            }
        }
    }
    let mut edges: Vec<(i64, i64, i64)> = pairs.into_iter().map(|((a, b), c)| (a, b, c)).collect();
    edges.sort_by(|x, y| y.2.cmp(&x.2).then(x.0.cmp(&y.0)).then(x.1.cmp(&y.1)));
    let edges_json: Vec<String> = edges.iter().map(|(a, b, c)| format!("[{},{},{}]", a, b, c)).collect();

    fs::write(dir.join("graph.json"),
              format!(r#"{{"nodes":[{}],"edges":[{}]}}"#, nodes_json.join(","), edges_json.join(",")))?;

    let body = r#"<h1>人物关系图</h1>
<p class="relhint">线条越粗 = 同框照片越多。点一条线标注关系（如「父女」「朋友」）；点人物看 ta 的照片；勾头像右上角的小方块 → 只看 ta 和所选「关联度」以内的人（可多选）。</p>
<div class="relbar">
  <label>最少同图 <input id="relmin" type="range" min="1" max="10" value="2"><b id="relminv">2</b></label>
  <label>关联度 <select id="reldeg"><option value="1">1 度</option><option value="2" selected>2 度</option><option value="3">3 度</option><option value="0">全部</option></select></label>
  <input id="relq" placeholder="找人…">
  <button id="relreset" type="button">重置布局</button>
  <span id="relstat"></span>
</div>
<div class="relwrap"><canvas id="relcanvas"></canvas><div class="relzoom"><button id="relzin" type="button" title="放大">＋</button><button id="relzout" type="button" title="缩小">－</button></div></div>"#;
    fs::write(dir.join("index.html"), page_shell(cfg, "人物关系图", "/r/",
        &[("相册".into(), "/".into()), ("人物关系图".into(), String::new())], body))?;
    Ok(())
}

fn write_search(cfg: &Config, media: &[Media]) -> Result<()> {
    let dir = Path::new(&cfg.site_dir).join("search");
    fs::create_dir_all(&dir)?;
    let items: Vec<String> = media.iter().map(|m| {
        let (y, mo) = split_time(m.taken_at.as_deref());
        format!(r#"{{"y":"{}","m":"{}","d":"{}","n":"{}","t":"{}","k":"{}","c":"{}"}}"#,
                y, mo, util::json_escape(&date_label(m)),
                util::json_escape(&m.name), m.key,
                if m.kind == "video" { "v" } else { "i" },
                util::json_escape(m.city.as_deref().unwrap_or("")))
    }).collect();
    fs::write(Path::new(&cfg.site_dir).join("assets/search.json"),
              format!(r#"{{"items":[{}]}}"#, items.join(",")))?;

    let body = r#"<h1>搜索</h1>
<div class="chips">
  <span class="chip" data-f="k:v">只看视频</span>
  <span class="chip" data-f="y:2020">2020 年</span>
  <span class="chip" data-f="y:2016">2016 年</span>
</div>
<p style="color:#5f6368;margin:0 0 12px">结果：<b id="cnt">-</b></p>
<div class="grid" id="results"></div>"#;
    fs::write(dir.join("index.html"), page_shell(cfg, "搜索", "",
        &[("相册".into(), "/".into()), ("搜索".into(), String::new())], body))?;
    Ok(())
}
