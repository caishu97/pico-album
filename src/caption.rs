//! 用 VLM（OpenAI 兼容接口，如 DGX 上的 Qwen4）把照片/视频读成「一句话描述 + 关键词」。
//! 增量：只处理 caption IS NULL 的记录；照片走 1280 缩略图，视频走网页版 MP4（原生 video_url）。
use anyhow::Result;
use rusqlite::Connection;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const PROMPT: &str = "看这张照片。只输出一个JSON对象，不要其他文字、不要markdown：{\"desc\":\"一句话中文描述画面（40字内）\",\"tags\":[\"3到6个中文关键词\"]}，desc 和 tags 必须全部用中文。关键词要覆盖：场景、活动、人物、物品、情绪等，用于相册标签云。";
const VPROMPT: &str = "看这段视频。只输出一个JSON对象，不要其他文字、不要markdown：{\"desc\":\"一句话中文描述画面（40字内）\",\"tags\":[\"3到6个中文关键词\"]}，desc 和 tags 必须全部用中文。关键词要覆盖：场景、活动、人物、物品、情绪等，用于相册标签云。";

pub struct Opts {
    pub api: String,
    pub model: String,
    pub batch: usize,
    pub videos: bool,
    pub threads: usize,
    /// NAS 的绝对地址（site_url 是相对路径，下载缩略图/网页版要拼上它）
    pub base: String,
}

enum JobOut {
    Ok(String, Vec<String>),
    /// 永久跳过（无网页版/损坏）：caption 写空串，之后不再重试
    Skip,
    /// 临时失败：留 NULL，下一批重试
    Fail(String),
}

const B64T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | (*c.get(2).unwrap_or(&0) as u32);
        out.push(B64T[(n >> 18) as usize & 63] as char);
        out.push(B64T[(n >> 12) as usize & 63] as char);
        out.push(B64T[(n >> 6) as usize & 63] as char);
        out.push(B64T[n as usize & 63] as char);
    }
    match data.len() % 3 {
        1 => { out.truncate(out.len() - 2); out.push_str("=="); }
        2 => { out.truncate(out.len() - 1); out.push('='); }
        _ => {}
    }
    out
}

/// 模型回复里容错提取 JSON（可能被 ``` 包裹）
fn parse_content(txt: &str) -> Option<(String, Vec<String>)> {
    let start = txt.find('{')?;
    let end = txt.rfind('}')?;
    if end <= start { return None; }
    let v: serde_json::Value = serde_json::from_str(&txt[start..=end]).ok()?;
    let desc = v["desc"].as_str().unwrap_or("").trim().to_string();
    let mut tags: Vec<String> = v["tags"].as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.chars().count() <= 12)
            .take(8).collect())
        .unwrap_or_default();
    tags.dedup();
    if desc.is_empty() && tags.is_empty() { return None; }
    Some((desc, tags))
}

fn process(agent: &ureq::Agent, site: &str, o: &Opts, key: &str) -> JobOut {
    let video = o.videos;
    let url = if video {
        format!("{}/media/{}.mp4", site, key)
    } else {
        format!("{}/thumbs/{}/{}_1280.jpg", site, &key[..2.min(key.len())], key)
    };
    let bytes = match agent.get(&url).call() {
        Ok(r) => {
            let st = r.status();
            if st == 404 { return JobOut::Skip; }
            if !(200..300).contains(&st) { return JobOut::Fail(format!("http {}", st)); }
            let mut buf = Vec::new();
            match std::io::Read::read_to_end(&mut r.into_reader(), &mut buf) {
                Ok(_) => buf,
                Err(e) => return JobOut::Fail(e.to_string()),
            }
        }
        Err(e) => {
            // ureq 把 4xx 当 Err；缺缩略图/无网页版要永久跳过，不能无限重试
            return match e.into_response() {
                Some(resp) if resp.status() == 404 => JobOut::Skip,
                Some(resp) => {
                    let st = resp.status();
                    let txt = resp.into_string().unwrap_or_default();
                    JobOut::Fail(format!("http {}: {}", st, txt.chars().take(120).collect::<String>()))
                }
                None => JobOut::Fail("连接失败".into()),
            };
        }
    };
    if bytes.len() < 3000 || bytes.len() > 120 * 1024 * 1024 { return JobOut::Skip; }

    let (_field, mime) = if video { ("video_url", "video/mp4") } else { ("image_url", "image/jpeg") };
    let data_url = format!("data:{};base64,{}", mime, b64(&bytes));
    let mut last = String::from("无响应");
    let prompt = if video { VPROMPT } else { PROMPT };
    let content = if video {
        json!([{"type": "video_url", "video_url": {"url": data_url}}, {"type": "text", "text": prompt}])
    } else {
        json!([{"type": "image_url", "image_url": {"url": data_url}}, {"type": "text", "text": prompt}])
    };
    for attempt in 0..3 {
        let body = json!({
            "model": o.model, "max_tokens": 300,
            // 关推理：JSON 提取任务不需要思考，开着会吃 max_tokens 导致空回复
            "chat_template_kwargs": {"reasoning_effort": "off"},
            "messages": [{"role": "user", "content": content}]
        }).to_string();
        match agent.post(&format!("{}/chat/completions", o.api))
            .set("Content-Type", "application/json")
            .send_string(&body) {
            Ok(resp) => match resp.into_json::<serde_json::Value>() {
                Ok(v) => {
                    let content = v["choices"][0]["message"]["content"].as_str().unwrap_or("");
                    if let Some((d, t)) = parse_content(content) { return JobOut::Ok(d, t); }
                    last = "非 JSON 回复".into();
                }
                Err(e) => last = format!("json: {}", e),
            },
            Err(e) => last = match e.into_response() {
                Some(resp) => {
                    let st = resp.status();
                    let txt = resp.into_string().unwrap_or_default();
                    format!("http {}: {}", st, txt.chars().take(200).collect::<String>())
                }
                None => "请求失败".into(),
            },
        }
        std::thread::sleep(Duration::from_millis(400 * (attempt + 1)));
    }
    JobOut::Fail(last)
}

pub fn run(cfg: &crate::config::Config, conn: &mut Connection, o: &Opts) -> Result<()> {
    let has_col: bool = conn.prepare("SELECT caption FROM media LIMIT 0").is_ok();
    if !has_col { conn.execute_batch("ALTER TABLE media ADD COLUMN caption TEXT;")?; }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS tags(media_id INTEGER NOT NULL, tag TEXT NOT NULL);
         CREATE INDEX IF NOT EXISTS idx_tags_tag ON tags(tag);")?;

    let kind = if o.videos { "video" } else { "photo" };
    let items: Vec<(i64, String)> = {
        let mut st = conn.prepare(
            "SELECT id, key FROM media WHERE broken=0 AND kind=?1 AND caption IS NULL ORDER BY id LIMIT ?2")?;
        let rows: Vec<rusqlite::Result<(i64, String)>> =
            st.query_map(rusqlite::params![kind, o.batch as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect();
        rows.into_iter().collect::<rusqlite::Result<Vec<_>>>()?
    };
    if items.is_empty() { println!("{}：没有待处理的，全部完成", kind); return Ok(()); }
    println!("批次 {} 个{} · 并发 {} · {}", items.len(), kind, o.threads, o.api);

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(300))
        .build();

    let queue = Arc::new(Mutex::new(items.iter().cloned().collect::<VecDeque<_>>()));
    let (tx, rx) = mpsc::channel::<(i64, JobOut)>();
    let done = Arc::new(AtomicUsize::new(0));
    let okc = Arc::new(AtomicUsize::new(0));
    let t0 = Instant::now();
    let total = items.len();

    std::thread::spawn({
        let done = done.clone(); let okc = okc.clone();
        move || loop {
            std::thread::sleep(Duration::from_secs(30));
            let d = done.load(Ordering::Relaxed);
            if d >= total { break; }
            let el = t0.elapsed().as_secs().max(1) as f64;
            println!("  … {}/{} · {:.1} 条/秒 · ok {}", d, total, d as f64 / el, okc.load(Ordering::Relaxed));
        }
    });

    // writer 线程：在 scope 内消费结果通道，每 500 条落盘一次——崩溃最多丢 500 条，不丢整批。
    // （旧写法把消费循环放在 thread::scope 之外，worker 全部跑完才落盘，中途崩溃会丢整批内存结果）
    let ok_a = Arc::new(AtomicUsize::new(0));
    let skip_a = Arc::new(AtomicUsize::new(0));
    let fail_a = Arc::new(AtomicUsize::new(0));
    let (ok_c, skip_c, fail_c) = (ok_a.clone(), skip_a.clone(), fail_a.clone());
    let db_path = cfg.db_path();

    std::thread::scope(|s| {
        let writer = s.spawn(move || {
            let mut conn = match crate::db::open(&db_path) {
                Ok(c) => c,
                Err(e) => { eprintln!("writer 线程打不开数据库: {}", e); return; }
            };
            let mut buf: Vec<(i64, JobOut)> = Vec::with_capacity(500);
            let mut flush = |buf: &mut Vec<(i64, JobOut)>| -> Result<()> {
                if buf.is_empty() { return Ok(()); }
                let txn = conn.transaction()?;
                {
                    let mut u = txn.prepare("UPDATE media SET caption=?2 WHERE id=?1")?;
                    let mut it = txn.prepare("INSERT OR IGNORE INTO tags(media_id,tag) VALUES(?1,?2)")?;
                    for (id, out) in buf.drain(..) {
                        match out {
                            JobOut::Ok(desc, tags) => {
                                u.execute(rusqlite::params![id, desc])?;
                                for t in tags { it.execute(rusqlite::params![id, t])?; }
                                ok_c.fetch_add(1, Ordering::Relaxed);
                            }
                            JobOut::Skip => { u.execute(rusqlite::params![id, ""])?; skip_c.fetch_add(1, Ordering::Relaxed); }
                            JobOut::Fail(m) => {
                                if fail_c.fetch_add(1, Ordering::Relaxed) < 5 { println!("  FAIL: {}", m); }
                            }
                        }
                    }
                }
                txn.commit()?;
                Ok(())
            };
            for r in rx.iter() {
                buf.push(r);
                if buf.len() >= 500 {
                    if let Err(e) = flush(&mut buf) { eprintln!("落盘失败: {}", e); }
                }
            }
            if let Err(e) = flush(&mut buf) { eprintln!("最终落盘失败: {}", e); }
        });
        for _ in 0..o.threads.max(1) {
            let queue = queue.clone(); let agent = agent.clone(); let tx = tx.clone();
            let done = done.clone(); let okc = okc.clone();
            let o2 = Opts { api: o.api.clone(), model: o.model.clone(), batch: 0, videos: o.videos, threads: 0, base: o.base.clone() };
            let site = format!("{}{}", o.base.trim_end_matches('/'), cfg.site_url);
            s.spawn(move || {
                loop {
                    let item = { let mut q = queue.lock().unwrap(); q.pop_front() };
                    let Some((id, key)) = item else { break };
                    let out = process(&agent, &site, &o2, &key);
                    if matches!(out, JobOut::Ok(..)) { okc.fetch_add(1, Ordering::Relaxed); }
                    let _ = tx.send((id, out));
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        drop(tx);
        let _ = writer.join();
    });

    let (ok, skip, fail) = (
        ok_a.load(Ordering::Relaxed),
        skip_a.load(Ordering::Relaxed),
        fail_a.load(Ordering::Relaxed),
    );

    let el = t0.elapsed().as_secs_f64().max(0.1);
    println!("完成: ok {} / skip {} / fail {} · {:.1} 条/秒 · {:.0}s", ok, skip, fail, total as f64 / el, el);
    let left: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM media WHERE broken=0 AND kind='{}' AND caption IS NULL", kind),
        [], |r| r.get(0))?;
    println!("剩余未处理 {}: {}", kind, left);
    Ok(())
}