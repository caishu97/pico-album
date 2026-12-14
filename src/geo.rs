use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 离线地点库：GeoNames cities15000（人口 > 15000 的城市，约 2.6 万个）
/// 用途：把 EXIF GPS 坐标解析成"城市"名称，完全离线、无需联网服务。
pub struct City {
    pub name: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

pub struct Geo {
    /// 0.5° 网格 → 城市下标
    cells: HashMap<(i32, i32), Vec<usize>>,
    cities: Vec<City>,
}

impl Geo {
    /// 按城市名查质心坐标（地图页展示「推断地点」用）
    pub fn find(&self, name: &str) -> Option<(f64, f64)> {
        self.cities.iter().find(|c| c.name == name).map(|c| (c.lat, c.lon))
    }
}

fn geo_dir(cache_dir: &Path) -> PathBuf { cache_dir.join("geo") }
fn txt_path(cache_dir: &Path) -> PathBuf { geo_dir(cache_dir).join("cities15000.txt") }

/// 确保城市库存在（缺了就下载）
pub fn ensure(cache_dir: &Path) -> Result<PathBuf> {
    let dir = geo_dir(cache_dir);
    std::fs::create_dir_all(&dir)?;
    let txt = txt_path(cache_dir);
    if txt.exists() { return Ok(txt); }
    let zip = dir.join("cities15000.zip");
    println!("下载 GeoNames 城市库…");
    let st = std::process::Command::new("curl")
        .args(["-sS", "--fail", "-m", "300", "-o"])
        .arg(&zip)
        .arg("https://download.geonames.org/export/dump/cities15000.zip")
        .status()?;
    if !st.success() { anyhow::bail!("下载城市库失败"); }
    let st = std::process::Command::new("unzip")
        .args(["-o", "-q"]).arg(&zip).arg("-d").arg(&dir)
        .status()?;
    if !st.success() { anyhow::bail!("解压城市库失败"); }
    let _ = std::fs::remove_file(&zip);
    Ok(txt)
}

impl Geo {
    /// 加载城市库；文件缺失时返回空库（地点功能静默关闭）
    pub fn load(cache_dir: &Path) -> Geo {
        let txt = match ensure(cache_dir) {
            Ok(p) => p,
            Err(e) => { eprintln!("地点库不可用: {}", e); return Geo { cells: HashMap::new(), cities: Vec::new() }; }
        };
        let text = match std::fs::read_to_string(&txt) {
            Ok(t) => t,
            Err(e) => { eprintln!("读取城市库失败: {}", e); return Geo { cells: HashMap::new(), cities: Vec::new() }; }
        };
        let mut cities = Vec::new();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 15 { continue; }
            // geonameid, name, asciiname, alternatenames, lat, lon, ... country_code(8), ..., population(14)
            let (Ok(lat), Ok(lon)) = (f[4].parse::<f64>(), f[5].parse::<f64>()) else { continue };
            if lat.abs() < 0.0001 && lon.abs() < 0.0001 { continue; }
            let country = f[8].to_string();
            if country.is_empty() { continue; }
            let pop: u64 = f[14].parse().unwrap_or(0);
            let name = pick_cn(f[3]).unwrap_or_else(|| f[1].to_string());
            cities.push((pop, City { name, country, lat, lon }));
        }
        // 人口降序：相邻距离打平时优先大城市
        cities.sort_by(|a, b| b.0.cmp(&a.0));
        Geo::build(cities.into_iter().map(|(_, c)| c).collect())
    }

    fn build(cities: Vec<City>) -> Geo {
        let mut cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, c) in cities.iter().enumerate() {
            cells.entry(cell_of(c.lat, c.lon)).or_default().push(i);
        }
        Geo { cells, cities }
    }

    pub fn len(&self) -> usize { self.cities.len() }

    /// 坐标 → "城市" / "城市, 国家"。附近 150km 内无城市则返回 None。
    pub fn locate(&self, lat: f64, lon: f64) -> Option<String> {
        if self.cities.is_empty() { return None; }
        let (cy, cx) = cell_of(lat, lon);
        let mut best: Option<(f64, &City)> = None;
        // 0.5° ≈ 55km；搜到 ±3° 覆盖 150km+
        for dy in -6..=6 {
            for dx in -6..=6 {
                if let Some(ids) = self.cells.get(&(cy + dy, cx + dx)) {
                    for &i in ids {
                        let c = &self.cities[i];
                        let d = haversine(lat, lon, c.lat, c.lon);
                        if best.map(|(bd, _)| d < bd).unwrap_or(true) { best = Some((d, c)); }
                    }
                }
            }
        }
        let (dist, c) = best?;
        if dist > 150.0 { return None; }
        let cn = country_zh(&c.country);
        if c.country == "CN" { Some(c.name.clone()) }
        else if cn.is_empty() { Some(format!("{}, {}", c.name, c.country)) }
        else { Some(format!("{}, {}", c.name, cn)) }
    }
}

fn cell_of(lat: f64, lon: f64) -> (i32, i32) {
    ((lat * 2.0).floor() as i32, (lon * 2.0).floor() as i32)
}

fn haversine(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6371.0;
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().asin()
}

/// 从 GeoNames alternatenames 里挑中文名（转简体、去行政区后缀、取最短）
fn pick_cn(alts: &str) -> Option<String> {
    let mut best: Option<String> = None;
    for tok in alts.split(',') {
        let mut s = t2s(tok.trim());
        // 去掉单个字的行政区后缀（大连市 → 大连）
        for suf in ['市', '县', '区', '鎮', '镇', '縣', '區'] {
            if s.ends_with(suf) && s.chars().count() > 2 {
                s.pop();
                break;
            }
        }
        let n = s.chars().count();
        if n < 2 || n > 8 { continue; }
        if !s.chars().all(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch)) { continue; }
        if best.as_ref().map(|b| n < b.chars().count()).unwrap_or(true) { best = Some(s); }
    }
    best
}

/// 常见繁体字 → 简体字（仅覆盖地名里高频字）
fn t2s(s: &str) -> String {
    s.chars().map(|c| match c {
        '東' => '东', '寧' => '宁', '遼' => '辽', '廣' => '广', '門' => '门',
        '慶' => '庆', '龍' => '龙', '頭' => '头', '縣' => '县', '區' => '区',
        '鎮' => '镇', '島' => '岛', '灣' => '湾', '興' => '兴', '貴' => '贵',
        '雲' => '云', '蘇' => '苏', '陝' => '陕', '陜' => '陕', '肅' => '肃',
        '臺' => '台', '颱' => '台', '萬' => '万', '豐' => '丰', '潤' => '润',
        '澤' => '泽', '濱' => '滨', '濟' => '济', '齊' => '齐', '魯' => '鲁',
        '晉' => '晋', '鄭' => '郑', '開' => '开', '關' => '关', '錦' => '锦',
        '鐵' => '铁', '嶺' => '岭', '崗' => '岗', '陽' => '阳', '陰' => '阴',
        '順' => '顺', '義' => '义', '樂' => '乐', '鄉' => '乡', '會' => '会',
        '廈' => '厦', '溫' => '温', '瀋' => '沈', '漢' => '汉', '濰' => '潍',
        '淵' => '渊', '澗' => '涧', '灤' => '滦', '瀘' => '泸', '滎' => '荥',
        '潿' => '涠', '灕' => '漓', '潛' => '潜', '瀾' => '澜', '莊' => '庄',
        '園' => '园', '場' => '场', '樓' => '楼', '橋' => '桥', '溝' => '沟',
        '壩' => '坝', '銅' => '铜', '銀' => '银', '錫' => '锡', '鋼' => '钢',
        '鈞' => '钧', '隴' => '陇', '隨' => '随', '雙' => '双', '雞' => '鸡',
        '鴨' => '鸭', '鶴' => '鹤', '鷹' => '鹰', '鳥' => '鸟', '魚' => '鱼',
        '龜' => '龟', '峽' => '峡', '嶼' => '屿', '嶽' => '岳', '巒' => '峦',
        '峴' => '岘', '嵐' => '岚', '崍' => '崃', '嶗' => '崂', '嶧' => '峄',
        '瀏' => '浏', '漣' => '涟', '瀟' => '潇',
        '煙' => '烟', '熾' => '炽', '燈' => '灯', '營' => '营',
        '薩' => '萨', '蘭' => '兰', '蘆' => '芦', '蘊' => '蕴',
        '藝' => '艺', '蘄' => '蕲', '萊' => '莱', '蓮' => '莲', '蔭' => '荫',
        '蕭' => '萧', '蔣' => '蒋', '蔥' => '葱', '蒞' => '莅', '蒼' => '苍',
        '蓋' => '盖', '蘚' => '藓', '蘿' => '萝', '處' => '处', '號' => '号',
        '蟲' => '虫', '衝' => '冲', '衛' => '卫', '裝' => '装', '裡' => '里',
        '邊' => '边', '遠' => '远', '連' => '连', '運' => '运', '進' => '进',
        '過' => '过', '達' => '达', '遷' => '迁', '選' => '选', '遺' => '遗',
        '醫' => '医', '釋' => '释', '鑒' => '鉴', '鍾' => '钟',
        '鐘' => '钟', '欽' => '钦', '錢' => '钱', '陳' => '陈', '陸' => '陆',
        '陘' => '陉', '隊' => '队', '階' => '阶', '際' => '际', '險' => '险',
        '雖' => '虽', '雜' => '杂', '離' => '离', '難' => '难', '電' => '电',
        '霧' => '雾', '靈' => '灵', '韋' => '韦', '韓' => '韩', '頁' => '页',
        '頂' => '顶', '項' => '项', '須' => '须', '頓' => '顿', '頗' => '颇',
        '領' => '领', '頻' => '频', '題' => '题', '額' => '额', '顏' => '颜',
        '願' => '愿', '類' => '类', '顧' => '顾', '顯' => '显', '風' => '风',
        '飛' => '飞', '飯' => '饭', '飲' => '饮', '養' => '养', '馬' => '马',
        '駐' => '驻', '駕' => '驾', '騎' => '骑', '驗' => '验', '體' => '体',
        '髮' => '发', '鬥' => '斗', '鮮' => '鲜', '鳴' => '鸣',
        '鴻' => '鸿', '鵬' => '鹏', '麗' => '丽', '麥' => '麦', '黃' => '黄',
        '點' => '点', '黨' => '党', '齒' => '齿', '齡' => '龄',
        other => other,
    }).collect()
}

/// ISO 3166-1 alpha-2 → 中文国家/地区名（常见项，未列出的显示代码）
fn country_zh(code: &str) -> &'static str {
    match code {
        "CN" => "中国", "HK" => "中国香港", "MO" => "中国澳门", "TW" => "中国台湾",
        "JP" => "日本", "KR" => "韩国", "KP" => "朝鲜", "MN" => "蒙古",
        "TH" => "泰国", "VN" => "越南", "LA" => "老挝", "KH" => "柬埔寨", "MM" => "缅甸",
        "MY" => "马来西亚", "SG" => "新加坡", "ID" => "印度尼西亚", "PH" => "菲律宾",
        "IN" => "印度", "PK" => "巴基斯坦", "BD" => "孟加拉国", "LK" => "斯里兰卡",
        "NP" => "尼泊尔", "BT" => "不丹", "MV" => "马尔代夫", "KZ" => "哈萨克斯坦",
        "UZ" => "乌兹别克斯坦", "KG" => "吉尔吉斯斯坦", "TJ" => "塔吉克斯坦", "TM" => "土库曼斯坦",
        "AE" => "阿联酋", "SA" => "沙特阿拉伯", "QA" => "卡塔尔", "KW" => "科威特",
        "BH" => "巴林", "OM" => "阿曼", "IL" => "以色列", "JO" => "约旦", "LB" => "黎巴嫩",
        "TR" => "土耳其", "IR" => "伊朗", "IQ" => "伊拉克", "SY" => "叙利亚", "YE" => "也门",
        "GE" => "格鲁吉亚", "AM" => "亚美尼亚", "AZ" => "阿塞拜疆", "CY" => "塞浦路斯",
        "RU" => "俄罗斯", "UA" => "乌克兰", "BY" => "白俄罗斯", "MD" => "摩尔多瓦",
        "PL" => "波兰", "CZ" => "捷克", "SK" => "斯洛伐克", "HU" => "匈牙利", "RO" => "罗马尼亚",
        "BG" => "保加利亚", "RS" => "塞尔维亚", "HR" => "克罗地亚", "SI" => "斯洛文尼亚",
        "BA" => "波黑", "ME" => "黑山", "MK" => "北马其顿", "AL" => "阿尔巴尼亚",
        "GR" => "希腊", "IT" => "意大利", "ES" => "西班牙", "PT" => "葡萄牙", "FR" => "法国",
        "DE" => "德国", "AT" => "奥地利", "CH" => "瑞士", "BE" => "比利时", "NL" => "荷兰",
        "LU" => "卢森堡", "GB" => "英国", "IE" => "爱尔兰", "DK" => "丹麦", "NO" => "挪威",
        "SE" => "瑞典", "FI" => "芬兰", "IS" => "冰岛", "EE" => "爱沙尼亚", "LV" => "拉脱维亚",
        "LT" => "立陶宛", "MT" => "马耳他", "MC" => "摩纳哥", "VA" => "梵蒂冈",
        "US" => "美国", "CA" => "加拿大", "MX" => "墨西哥", "GT" => "危地马拉", "BZ" => "伯利兹",
        "SV" => "萨尔瓦多", "HN" => "洪都拉斯", "NI" => "尼加拉瓜", "CR" => "哥斯达黎加",
        "PA" => "巴拿马", "CU" => "古巴", "JM" => "牙买加", "HT" => "海地", "DO" => "多米尼加",
        "PR" => "波多黎各", "BS" => "巴哈马", "BB" => "巴巴多斯", "TT" => "特立尼达和多巴哥",
        "BR" => "巴西", "AR" => "阿根廷", "CL" => "智利", "PE" => "秘鲁", "CO" => "哥伦比亚",
        "VE" => "委内瑞拉", "EC" => "厄瓜多尔", "BO" => "玻利维亚", "PY" => "巴拉圭",
        "UY" => "乌拉圭", "GY" => "圭亚那", "SR" => "苏里南",
        "AU" => "澳大利亚", "NZ" => "新西兰", "FJ" => "斐济", "PG" => "巴布亚新几内亚",
        "EG" => "埃及", "MA" => "摩洛哥", "DZ" => "阿尔及利亚", "TN" => "突尼斯", "LY" => "利比亚",
        "SD" => "苏丹", "ET" => "埃塞俄比亚", "KE" => "肯尼亚", "TZ" => "坦桑尼亚", "UG" => "乌干达",
        "RW" => "卢旺达", "ZA" => "南非", "NA" => "纳米比亚", "BW" => "博茨瓦纳", "ZW" => "津巴布韦",
        "ZM" => "赞比亚", "MZ" => "莫桑比克", "MG" => "马达加斯加", "MU" => "毛里求斯",
        "SC" => "塞舌尔", "NG" => "尼日利亚", "GH" => "加纳", "SN" => "塞内加尔", "CI" => "科特迪瓦",
        "CM" => "喀麦隆", "AO" => "安哥拉",
        _ => "",
    }
}
