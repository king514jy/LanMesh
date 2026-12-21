use std::path::{Path, PathBuf};
use anyhow::Result;
use lofty::file::TaggedFileExt;
use lofty::read_from_path;
use lofty::tag::Accessor;

#[derive(Debug, Clone, Default)]
pub struct MusicMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub has_embedded_cover: bool,
    pub embedded_cover_bytes: Option<Vec<u8>>,
    pub embedded_cover_mime: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MusicEnrichTask {
    pub id: i64,
    pub file_path: String,
    pub file_hash: String,
    pub file_name: String,
    pub artist: String,
    pub title: String,
    pub needs_cover: bool,
    pub needs_lyrics: bool,
    pub priority: i32,
    pub status: String,
    pub retry_count: i32,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 华语与流行知名歌手/乐团/音乐人词典 (Tier 2 高频命中库，0 毫秒秒判)
pub static KNOWN_ARTISTS: &[&str] = &[
    "周杰伦", "陈奕迅", "林俊杰", "王力宏", "陶喆", "孙燕姿", "梁静茹", "蔡依林", "张惠妹", "邓紫棋",
    "薛之谦", "毛不易", "李荣浩", "华晨宇", "汪苏泷", "许嵩", "徐良", "刀郎", "庞龙", "郑源",
    "欢子", "易欣", "六哲", "凤凰传奇", "筷子兄弟", "光良", "品冠", "无印良品", "张学友", "刘德华",
    "黎明", "郭富城", "beyond", "黄家驹", "谭咏麟", "李克勤", "张国荣", "陈百强", "梅艳芳", "王菲",
    "那英", "田震", "韩红", "孙楠", "汪峰", "许巍", "朴树", "郑智化", "童安格", "齐秦",
    "齐豫", "罗大佑", "李宗盛", "周华健", "赵传", "张信哲", "伍佰", "迪克牛仔", "任贤齐", "苏有朋",
    "吴奇隆", "陈志朋", "小虎队", "可米小子", "f4", "言承旭", "周渝民", "朱孝天", "吴建豪", "五月天",
    "阿信", "苏打绿", "吴青峰", "飞儿乐团", "f.i.r.", "fir", "s.h.e", "she", "selina", "hebe",
    "田馥甄", "ella", "twins", "蔡卓妍", "钟欣潼", "容祖儿", "杨千嬅", "卫兰", "谢霆锋", "陈冠希",
    "余文乐", "潘玮柏", "张震岳", "热狗", "mc hotdog", "告五人", "草东没有派对", "草东", "痛仰", "新裤子",
    "逃跑计划", "反光镜", "刺猬", "落日飞车", "房东的猫", "好妹妹", "好妹妹乐队", "陈粒", "赵雷", "宋冬野",
    "马頔", "谢春花", "花粥", "柳爽", "焦迈奇", "周深", "希林娜依高", "单依纯", "郁可唯", "张靓颖",
    "李宇春", "周笔畅", "尚雯婕", "谭维维", "吉克隽逸", "袁娅维", "萧敬腾", "杨宗纬", "林宥嘉", "韦礼安",
    "卢广仲", "胡夏", "白举纲", "霍尊", "摩登兄弟", "刘宇宁", "金志文", "关喆", "平安", "梁博",
    "信乐团", "苏见信", "八三夭", "动力火车", "飞轮海", "汪东城", "炎亚纶", "吴尊", "辰亦儒", "至上励合",
    "tfboys", "王俊凯", "王源", "易烊千玺", "时代少年团", "马天宇", "井柏然", "付辛博", "乔任梁", "李易峰",
    "陈伟霆", "鹿晗", "吴亦凡", "张艺兴", "黄子韬", "王嘉尔", "蔡徐坤", "范丞丞", "黄明昊", "朱正廷",
    "陈立农", "尤长靖", "小鬼", "王琳凯", "gai", "周延", "vava", "艾热", "早安", "杨和苏",
    "宝石gem", "董宝石", "王以太", "盛宇", "派克特", "弹壳", "乃万", "欧阳靖", "尹正", "腾格尔",
    "龚琳娜", "萨顶顶", "降央卓玛", "乌兰图雅", "云朵", "阿宝", "玖月奇迹", "水木年华", "羽泉", "陈羽凡",
    "胡海泉", "零点乐队", "黑豹乐队", "唐朝乐队", "达达乐队", "达闻西", "康姆士", "回春丹", "麻园诗人", "声音玩具",
    "面孔", "盘尼西林", "旅行团", "九连真人", "丢火车", "棱镜", "橘子海", "脆乐团", "莫文蔚", "辛晓琪",
    "万芳", "许美静", "许茹芸", "彭佳慧", "顺子", "戴佩妮", "蔡健雅", "范玮琪", "张韶涵", "王心凌",
    "萧亚轩", "卓文萱", "郭静", "弦子", "金莎", "刘惜君", "黄雅莉", "何洁", "戚薇", "冯提莫",
    "庄心妍", "胜屿", "本兮", "阿悄", "单色凌", "崔健", "窦唯", "何勇", "张楚", "二手玫瑰",
    "梁龙", "五条人", "重塑雕像的权利", "后海大鲨鱼", "carsick cars", "惘闻", "甜梅号", "大象体操", "鹿先森",
    "费玉清", "费翔", "邓丽君", "凤飞飞", "甄妮", "潘越云", "陈淑桦", "苏芮", "黄莺莺", "蔡琴",
    "潘安邦", "叶佳修", "胡德夫", "高胜美", "李茂山", "林淑容", "罗时丰", "龙千玉", "蔡小虎", "翁立友",
    "陈雷", "江蕙", "江淑娜", "黄乙玲", "黄霑", "顾嘉辉", "林夕", "黄伟文", "侧田", "张敬轩",
    "方大同", "王菀之", "谢安琪", "薛凯琪", "周柏豪", "连诗雅", "许廷铿", "胡鸿钧", "吴若希", "曾比特",
    "炎明熹", "洪嘉豪", "mc张天赋", "冯允谦", "陈蕾", "岑宁儿", "aga", "gin lee", "泳儿", "草蜢",
    "温拿乐队", "温拿", "杜德伟", "吕方", "梁汉文", "苏永康", "许志安", "张卫健", "郑中基", "陈小春",
    "郑伊健", "古天乐", "古巨基", "孙耀威", "钟汉良", "邰正宵", "游鸿明", "张宇", "林志炫", "伍思凯",
    "庾澄庆", "黄品源", "阿牛", "曹格", "张栋梁", "巫启贤", "李心洁", "阿杜", "陈洁仪", "董姿彦",
    "taylor swift", "ed sheeran", "adele", "bruno mars", "justin bieber", "billie eilish", "coldplay",
    "maroon 5", "imagine dragons", "queen", "the beatles", "michael jackson", "avril lavigne", "linkin park",
    "eminem", "rihanna", "katy perry", "lady gaga", "shakira", "alan walker", "chainsmokers", "marshmello",
    "charlie puth", "shawn mendes", "dua lipa", "ariana grande", "one direction", "westlife", "backstreet boys",
    "刘若英", "徐誉滕", "谢军", "崔子格", "罗百吉", "m2m", "余雪琴", "尚舞客", "k娃"
];

/// 判定字符串是否命中知名歌手/乐团词表
pub fn is_known_artist(name: &str) -> bool {
    let cleaned = name.trim().to_lowercase();
    if cleaned.is_empty() {
        return false;
    }
    KNOWN_ARTISTS.iter().any(|&a| cleaned == a || cleaned.contains(a))
}

/// 检查是否为音频文件格式
pub fn is_audio_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_lowercase().as_str(),
        "mp3" | "flac" | "wav" | "m4a" | "ogg" | "aac" | "ape" | "wma" | "opus"
    )
}

/// 智能清洗文件名中的前导音轨号与音质技术标记
pub fn sanitize_music_title(file_name: &str) -> (String, String) {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name);

    let mut cleaned = stem.trim().to_string();

    // 1. 去除前导音轨号，如 "01. ", "02 - ", "12_"
    if let Some(pos) = cleaned.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '_' && c != ' ') {
        let prefix = &cleaned[..pos];
        if prefix.chars().any(|c| c.is_ascii_digit())
            && (prefix.ends_with('.') || prefix.ends_with('-') || prefix.ends_with('_') || prefix.ends_with(' '))
        {
            cleaned = cleaned[pos..].trim().to_string();
        }
    }

    // 2. 清洗方括号或圆括号内的技术/版本标记（如 [FLAC], (320k), (Hi-Res), (Live), (伴奏) 等）
    let tag_keywords = [
        "flac", "320k", "128k", "hires", "hi-res", "remix", "24bit", "无损", "live", "伴奏", "instrumental",
    ];

    let mut result = String::new();
    let mut in_bracket = false;
    let mut bracket_content = String::new();
    let mut bracket_open = ' ';

    for c in cleaned.chars() {
        if c == '[' || c == '(' || c == '【' || c == '（' {
            in_bracket = true;
            bracket_open = c;
            bracket_content.clear();
        } else if in_bracket && (c == ']' || c == ')' || c == '】' || c == '）') {
            in_bracket = false;
            let lower = bracket_content.to_lowercase();
            let is_tech_tag = tag_keywords.iter().any(|kw| lower.contains(kw));
            if !is_tech_tag {
                result.push(bracket_open);
                result.push_str(&bracket_content);
                result.push(c);
            }
        } else if in_bracket {
            bracket_content.push(c);
        } else {
            result.push(c);
        }
    }
    cleaned = result.trim().to_string();

    // 2.5 去除前导音质/母带/无损前缀（如 "母带-爱情果-庞龙" -> "爱情果-庞龙"）
    for prefix in [
        "母带-", "母带_", "母带 ", "无损-", "无损_", "无损 ", "Hi-Res-", "HiRes-", "FLAC-",
    ] {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            cleaned = rest.trim().to_string();
        }
    }

    // 3. 区分 "歌手 - 歌名" 或 "歌名-歌手" / "歌手-歌名"
    let candidate_parts = if let Some((p1, p2)) = cleaned.split_once(" - ") {
        Some((p1.trim(), p2.trim(), true))
    } else if let Some((p1, p2)) = cleaned.split_once('—') {
        Some((p1.trim(), p2.trim(), false))
    } else if let Some((p1, p2)) = cleaned.split_once('-') {
        Some((p1.trim(), p2.trim(), false))
    } else if let Some((p1, p2)) = cleaned.split_once('_') {
        Some((p1.trim(), p2.trim(), false))
    } else {
        None
    };

    if let Some((p1, p2, has_space)) = candidate_parts {
        if !p1.is_empty() && !p2.is_empty() {
            // Tier 2: 常用歌手词库高频匹配 (0ms 秒级确定方向)
            if is_known_artist(p1) && !is_known_artist(p2) {
                // p1 是已知歌手 (如 周杰伦-晴天, 林俊杰-江南)
                (p1.to_string(), p2.to_string())
            } else if is_known_artist(p2) && !is_known_artist(p1) {
                // p2 是已知歌手 (如 青春纪念册-可米小子, 童话-光良, 莫斯科没有眼泪-Twins, 2002年的第一场雪-刀郎)
                (p2.to_string(), p1.to_string())
            } else if has_space {
                // 标准规范的 "歌手 - 歌名"
                (p1.to_string(), p2.to_string())
            } else {
                // 无空格连字符默认将后段作为候选歌手
                (p2.to_string(), p1.to_string())
            }
        } else {
            ("".to_string(), cleaned.trim().to_string())
        }
    } else {
        ("".to_string(), cleaned.trim().to_string())
    }
}

/// 使用 lofty 从音频文件中提取 ID3 / FLAC / MP4 内嵌封面与标签元数据（零网络，纯本地毫秒级）
pub fn extract_music_metadata(path: &Path) -> MusicMetadata {
    let (clean_artist, clean_title) = sanitize_music_title(
        path.file_name().and_then(|n| n.to_str()).unwrap_or("")
    );

    let mut meta = MusicMetadata {
        title: clean_title,
        artist: clean_artist,
        album: String::new(),
        has_embedded_cover: false,
        embedded_cover_bytes: None,
        embedded_cover_mime: None,
    };

    if let Ok(tagged_file) = read_from_path(path) {
        if let Some(tag) = tagged_file.primary_tag().or_else(|| tagged_file.first_tag()) {
            if let Some(t) = tag.title() {
                let s = t.trim();
                if !s.is_empty() {
                    if s.contains('-') || s.contains('—') || s.contains('_') {
                        let (tag_artist, tag_title) = sanitize_music_title(s);
                        if !tag_title.is_empty() {
                            meta.title = tag_title;
                        } else {
                            meta.title = s.to_string();
                        }
                        if meta.artist.is_empty() && !tag_artist.is_empty() {
                            meta.artist = tag_artist;
                        }
                    } else {
                        meta.title = s.to_string();
                    }
                }
            }
            if let Some(a) = tag.artist() {
                let s = a.trim();
                if !s.is_empty() {
                    meta.artist = s.to_string();
                }
            }
            if let Some(al) = tag.album() {
                let s = al.trim();
                if !s.is_empty() {
                    meta.album = s.to_string();
                }
            }
            let pictures = tag.pictures();
            if let Some(pic) = pictures.first() {
                meta.has_embedded_cover = true;
                meta.embedded_cover_bytes = Some(pic.data().to_vec());
                meta.embedded_cover_mime = Some(
                    pic.mime_type()
                        .map(|m| m.as_str().to_string())
                        .unwrap_or_else(|| "image/jpeg".to_string()),
                );
            }
        }
    }

    meta
}

/// 探查音频文件同级目录是否存在匹配的 .lrc 歌词文件
pub fn find_adjacent_lrc(audio_path: &Path) -> Option<PathBuf> {
    let parent = audio_path.parent()?;
    let stem = audio_path.file_stem()?.to_string_lossy().to_lowercase();

    // 1. 同名直接精确匹配: {stem}.lrc
    let exact_lrc = audio_path.with_extension("lrc");
    if exact_lrc.exists() {
        return Some(exact_lrc);
    }

    // 2. 遍历同级目录做大小写和模糊探查
    if let Ok(entries) = std::fs::read_dir(parent) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("lrc"))
                .unwrap_or(false)
            {
                if let Some(s) = p.file_stem().and_then(|s| s.to_str()) {
                    let s_lower = s.to_lowercase();
                    if s_lower == stem || s_lower.contains(&stem) || stem.contains(&s_lower) {
                        return Some(p);
                    }
                }
            }
        }
    }

    None
}

/// 将内嵌或网络下载的封面字节流以统一的高质量 WebP 格式（256x256，使用 Lanczos3 抗锯齿）保存至缩略图目录缓存
pub fn save_cover_as_thumbnail(cover_bytes: &[u8], file_hash: &str, thumb_dir: &Path) -> Result<String> {
    let out_name = format!("{}.webp", file_hash);
    let out_path = thumb_dir.join(&out_name);

    if out_path.exists() {
        return Ok(out_name);
    }

    let _ = std::fs::create_dir_all(thumb_dir);

    // 使用 image 库缩放到最大 256x256 并使用高质量 Lanczos3 算法平滑抗锯齿缩放，编码为 WebP
    if let Ok(img) = image::load_from_memory(cover_bytes) {
        let (w, h) = (img.width(), img.height());
        // 尺寸定为标准 256x256，使用最高品质 Lanczos3 抗锯齿滤波，使用时只做缩小不做放大，彻底消除锯齿且极度轻量
        let thumb = if w > 256 || h > 256 {
            img.resize(256, 256, image::imageops::FilterType::Lanczos3)
        } else {
            img
        };
        let mut file = std::fs::File::create(&out_path)?;
        thumb.write_to(&mut file, image::ImageFormat::WebP)?;
        return Ok(out_name);
    }

    // 格式降级：若非标准位图直接写入原始字节
    std::fs::write(&out_path, cover_bytes)?;
    Ok(out_name)
}

/// 解析缩略图持久化存储目录
pub fn resolve_thumbnail_dir(conn: &rusqlite::Connection) -> Option<PathBuf> {
    if let Ok(Some(d)) = crate::MeshDatabase::get_setting(conn, "thumbnail_dir") {
        return Some(PathBuf::from(d));
    }
    dirs::data_local_dir().map(|d| d.join("LanMesh").join("thumbnails"))
}

/// 扫描与索引时对音频文件执行快速处理：
/// 1. 毫秒级提取本地内嵌封面，写入缩略图缓存并更新数据库；
/// 2. 检查本地同级 .lrc 歌词；
/// 3. 若本地缺失封面或歌词，采集入队待处理任务表，交由后台单 Worker 串行限速消费。
pub fn process_audio_file_on_index(
    conn: &rusqlite::Connection,
    path: &Path,
    path_str: &str,
    file_name: &str,
    file_hash: &str,
    thumb_dir: Option<&Path>,
) {
    if !is_audio_file(path) {
        return;
    }

    // 1. 本地提取 ID3 / FLAC 内嵌元数据与封面 (Tier-1: 纯本地毫秒级)
    let meta = extract_music_metadata(path);
    let mut has_cover = false;

    if let (Some(bytes), Some(td)) = (&meta.embedded_cover_bytes, thumb_dir) {
        if let Ok(thumb_name) = save_cover_as_thumbnail(bytes, file_hash, td) {
            let _ = conn.execute(
                "UPDATE files SET thumbnail_file = ?1 WHERE file_path = ?2",
                rusqlite::params![thumb_name, path_str],
            );
            has_cover = true;
        }
    }

    // 2. 本地检查同级目录下是否存在关联的 .lrc 歌词文件
    let has_lyrics = find_adjacent_lrc(path).is_some();

    // 3. 快速短路：若本地内嵌封面已有 且 本地歌词已有，则已 100% 完备，无需进入网络搜索任务表！
    if has_cover && has_lyrics {
        return;
    }

    // 4. 若缺少封面或缺少歌词，写入待处理数据表
    let needs_cover = !has_cover;
    let needs_lyrics = !has_lyrics;

    let _ = crate::MeshDatabase::enqueue_music_enrich_task(
        conn,
        path_str,
        file_hash,
        file_name,
        &meta.artist,
        &meta.title,
        needs_cover,
        needs_lyrics,
        0, // 常规批处理优先级
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_known_artist_disambiguation() {
        // 歌名-歌手
        let (artist1, title1) = sanitize_music_title("青春纪念册-可米小子.flac");
        assert_eq!(artist1, "可米小子");
        assert_eq!(title1, "青春纪念册");

        let (artist2, title2) = sanitize_music_title("莫斯科没有眼泪-Twins.flac");
        assert_eq!(artist2, "Twins");
        assert_eq!(title2, "莫斯科没有眼泪");

        let (artist3, title3) = sanitize_music_title("童话-光良.flac");
        assert_eq!(artist3, "光良");
        assert_eq!(title3, "童话");

        let (artist4, title4) = sanitize_music_title("2002年的第一场雪-刀郎.flac");
        assert_eq!(artist4, "刀郎");
        assert_eq!(title4, "2002年的第一场雪");

        // 歌手-歌名
        let (artist5, title5) = sanitize_music_title("周杰伦-晴天.flac");
        assert_eq!(artist5, "周杰伦");
        assert_eq!(title5, "晴天");

        // 规范 "歌手 - 歌名"
        let (artist6, title6) = sanitize_music_title("陈奕迅 - 十年 [FLAC_96kHz].flac");
        assert_eq!(artist6, "陈奕迅");
        assert_eq!(title6, "十年");
    }
}
