use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::OnceLock;

static SCENE_TAGS: OnceLock<HashSet<String>> = OnceLock::new();
static CHINESE_GROUPS: OnceLock<HashSet<String>> = OnceLock::new();

fn get_scene_tags() -> &'static HashSet<String> {
    SCENE_TAGS.get_or_init(|| {
        let raw = include_str!("scene_tags.json");
        let list: Vec<String> = serde_json::from_str(raw).unwrap_or_default();
        list.into_iter().map(|s| s.to_lowercase()).collect()
    })
}

fn get_chinese_groups() -> &'static HashSet<String> {
    CHINESE_GROUPS.get_or_init(|| {
        let raw = include_str!("chinese_groups.txt");
        raw.lines()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty())
            .collect()
    })
}

/// 清洗后的影视元数据信息
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanedMediaMeta {
    pub raw_name: String,
    pub clean_title: String,
    pub year: Option<u32>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub is_tv: bool,
}

pub struct MediaNameCleaner;

impl MediaNameCleaner {
    /// 执行文件名清洗
    pub fn clean(filename: &str) -> CleanedMediaMeta {
        let scene_tags = get_scene_tags();
        let chinese_groups = get_chinese_groups();

        // 1. 去除扩展名
        let mut name = filename.trim();
        if let Some(pos) = name.rfind('.') {
            let ext = &name[pos + 1..].to_lowercase();
            if matches!(
                ext.as_str(),
                "mkv"
                    | "mp4"
                    | "avi"
                    | "mov"
                    | "wmv"
                    | "rmvb"
                    | "flv"
                    | "ts"
                    | "iso"
                    | "m4v"
                    | "webm"
            ) {
                name = &name[..pos];
            }
        }

        // 2. 剥离前缀/后缀广告与定界符中的 URL / 广告词
        let mut cleaned_str = Self::strip_bracketed_ads(name, chinese_groups);

        // 3. 提取季集信息 (如 S01E05, S1E3, EP05, 第1季第2集)
        let (season, episode, has_tv_info, season_pos) = Self::extract_season_episode(&cleaned_str);
        let is_tv = has_tv_info;

        // 4. 提取年份 (如 1999, 2024)，年代通常是电影分界线
        let (extracted_year, year_pos) = Self::extract_year(&cleaned_str);

        // 5. 分割标题候选区与技术参数区
        // 如果是剧集且有 SxxExx 位置，优先以季集标记作为截断点
        if let Some(pos) = season_pos {
            if cleaned_str.is_char_boundary(pos) {
                cleaned_str = cleaned_str[..pos].to_string();
            }
        } else if let Some(pos) = year_pos {
            // 如果是电影且有年份，以年份作为截断点
            if cleaned_str.is_char_boundary(pos) {
                cleaned_str = cleaned_str[..pos].to_string();
            }
        } else {
            // 无年代标记的电影，检查是否以下划线或减号分割且后半段为压制规格（如 海洋奇缘_BD国英双语中英双字）
            for sep in ['_', '-'] {
                if let Some(idx) = cleaned_str.find(sep) {
                    let suffix = &cleaned_str[idx + 1..];
                    if Self::is_chinese_rip_spec_token(suffix) {
                        cleaned_str = cleaned_str[..idx].to_string();
                        break;
                    }
                }
            }
        }

        // 6. 统一将标点符号（. _ - +）归一化为空格
        let normalized = cleaned_str
            .chars()
            .map(|c| match c {
                '.' | '_' | '+' | '-' => ' ',
                '【' | '】' | '[' | ']' | '(' | ')' | '{' | '}' => ' ',
                _ => c,
            })
            .collect::<String>();

        // 7. 分词过滤工业词与字幕组词
        let words = normalized.split_whitespace();
        let mut final_tokens = Vec::new();

        for word in words {
            let lower = word.to_lowercase();

            // 如果是季集标记（如 S01E02、EP01 等），跳过
            if Self::is_season_episode_token(&lower) {
                continue;
            }

            // 如果匹配 Scene 工业标签或广告组或中文压制规格，跳过
            if scene_tags.contains(&lower)
                || chinese_groups.contains(&lower)
                || Self::is_chinese_rip_spec_token(word)
            {
                continue;
            }

            // 过滤类似 www.xxx.com
            if lower.contains("www.")
                || lower.ends_with(".com")
                || lower.ends_with(".net")
                || lower.ends_with(".tv")
            {
                continue;
            }

            final_tokens.push(word);
        }

        let clean_title = if final_tokens.is_empty() {
            // 兜底：如果全都被过滤掉了，退回原始主干
            name.to_string()
        } else {
            final_tokens.join(" ")
        };

        CleanedMediaMeta {
            raw_name: filename.to_string(),
            clean_title,
            year: extracted_year,
            season,
            episode,
            is_tv,
        }
    }

    /// 剥离方括号、圆括号中的广告词或网址
    fn strip_bracketed_ads(input: &str, groups: &HashSet<String>) -> String {
        let mut result = String::new();
        let mut chars = input.chars().peekable();

        while let Some(c) = chars.next() {
            if c == '[' || c == '【' || c == '(' || c == '{' {
                let close_char = match c {
                    '[' => ']',
                    '【' => '】',
                    '(' => ')',
                    '{' => '}',
                    _ => ']',
                };

                let mut bracket_content = String::new();
                for inner in chars.by_ref() {
                    if inner == close_char {
                        break;
                    }
                    bracket_content.push(inner);
                }

                let lower_content = bracket_content.to_lowercase();
                // 判断括号内是否是广告、网址或发布组
                let is_ad = lower_content.contains("www.")
                    || lower_content.contains(".com")
                    || lower_content.contains(".net")
                    || lower_content.contains(".tv")
                    || lower_content.contains(".org")
                    || groups.iter().any(|g| lower_content.contains(g))
                    || get_scene_tags().iter().any(|t| lower_content == *t);

                // 如果包含 4 位年份，则保留年份并提取
                if let (Some(y), _) = Self::extract_year(&bracket_content) {
                    result.push(' ');
                    result.push_str(&y.to_string());
                    result.push(' ');
                } else if !is_ad {
                    // 如果不是纯广告或纯参数（如正片中文译名），保留内部内容
                    result.push(' ');
                    result.push_str(&bracket_content);
                    result.push(' ');
                }
            } else {
                result.push(c);
            }
        }

        result
    }

    /// 提取年份（范围限定在 1900..=2099），严密防范非 UTF-8 字符边界
    fn extract_year(input: &str) -> (Option<u32>, Option<usize>) {
        let bytes = input.as_bytes();
        if bytes.len() < 4 {
            return (None, None);
        }

        for i in 0..=(bytes.len() - 4) {
            // 直接在字节级检查 4 连续 ASCII 数字，不跨字符切片，绝不 panic
            if bytes[i].is_ascii_digit()
                && bytes[i + 1].is_ascii_digit()
                && bytes[i + 2].is_ascii_digit()
                && bytes[i + 3].is_ascii_digit()
            {
                let prev_is_digit = i > 0 && bytes[i - 1].is_ascii_digit();
                let next_is_digit = i + 4 < bytes.len() && bytes[i + 4].is_ascii_digit();

                if !prev_is_digit && !next_is_digit {
                    if let Ok(slice) = std::str::from_utf8(&bytes[i..i + 4]) {
                        if let Ok(year) = slice.parse::<u32>() {
                            if (1900..=2099).contains(&year) {
                                return (Some(year), Some(i));
                            }
                        }
                    }
                }
            }
        }

        (None, None)
    }

    /// 提取季集信息 (如 S01E02 / EP03)，同时返回其在原串中的字节起始位置
    fn extract_season_episode(input: &str) -> (Option<u32>, Option<u32>, bool, Option<usize>) {
        let bytes = input.as_bytes();
        let len = bytes.len();

        for i in 0..len {
            let b = bytes[i];
            // 找独立 's' 或 'S'（前面不能是普通英文字母，避免 thrones、series 中的 s 误判）
            if (b == b's' || b == b'S') && (i == 0 || !bytes[i - 1].is_ascii_alphabetic()) {
                let mut j = i + 1;
                while j < len && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                let season_digits = j - (i + 1);
                // 季数通常为 1~2 位数字 (S1 或 S08)
                if (1..=2).contains(&season_digits) && j < len && (bytes[j] == b'e' || bytes[j] == b'E') {
                    let mut k = j + 1;
                    while k < len && bytes[k].is_ascii_digit() {
                        k += 1;
                    }
                    let ep_digits = k - (j + 1);
                    // 集数通常为 1~4 位数字 (E1, E01, E1080 等)
                    if (1..=4).contains(&ep_digits) {
                        let s_str = std::str::from_utf8(&bytes[i + 1..j]).unwrap_or_default();
                        let e_str = std::str::from_utf8(&bytes[j + 1..k]).unwrap_or_default();
                        if let (Ok(s), Ok(e)) = (s_str.parse::<u32>(), e_str.parse::<u32>()) {
                            return (Some(s), Some(e), true, Some(i));
                        }
                    }
                }
            }

            // 找 'ep' 或 'EP' (如 EP03)
            if (b == b'e' || b == b'E')
                && i + 1 < len
                && (bytes[i + 1] == b'p' || bytes[i + 1] == b'P')
                && (i == 0 || !bytes[i - 1].is_ascii_alphabetic())
            {
                let mut k = i + 2;
                while k < len && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if k > i + 2 {
                    let e_str = std::str::from_utf8(&bytes[i + 2..k]).unwrap_or_default();
                    if let Ok(e) = e_str.parse::<u32>() {
                        return (None, Some(e), true, Some(i));
                    }
                }
            }
        }

        (None, None, false, None)
    }

    fn is_season_episode_token(token: &str) -> bool {
        let (s, e, tv, _) = Self::extract_season_episode(token);
        tv && (s.is_some() || e.is_some())
    }

    /// 识别中文压制组音轨/画质/字幕复合后缀（如 BD国英双语中英双字、BD法语中字 等）
    fn is_chinese_rip_spec_token(token: &str) -> bool {
        let lower = token.to_lowercase();
        let has_lang_or_sub = lower.contains("双字")
            || lower.contains("中字")
            || lower.contains("双语")
            || lower.contains("国英")
            || lower.contains("国粤")
            || lower.contains("中英")
            || lower.contains("3语")
            || lower.contains("三语")
            || lower.contains("国语")
            || lower.contains("粤语")
            || lower.contains("法语")
            || lower.contains("日语")
            || lower.contains("韩语")
            || lower.contains("无字幕")
            || lower.contains("简繁")
            || lower.contains("字幕")
            || lower.contains("音轨");

        let has_quality = lower.contains("bd")
            || lower.contains("hd")
            || lower.contains("4k")
            || lower.contains("1080")
            || lower.contains("720")
            || lower.contains("蓝光")
            || lower.contains("超清")
            || lower.contains("高清")
            || lower.contains("web")
            || lower.contains("dvd")
            || lower.contains("rip")
            || lower.contains("remux");

        if has_lang_or_sub
            && (has_quality
                || lower.starts_with("bd")
                || lower.starts_with("hd")
                || lower.ends_with("字")
                || lower.ends_with("语")
                || lower.ends_with("双字")
                || lower.ends_with("中字"))
        {
            return true;
        }

        // 单独的纯画质词
        matches!(
            lower.as_str(),
            "bd" | "hd" | "blu-ray" | "bluray" | "蓝光" | "4k" | "1080p" | "720p"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_chinese_rip_movies() {
        assert_eq!(MediaNameCleaner::clean("海洋奇缘_BD国英双语中英双字.mp4").clean_title, "海洋奇缘");
        assert_eq!(MediaNameCleaner::clean("机械心_BD法语中字.mp4").clean_title, "机械心");
        assert_eq!(MediaNameCleaner::clean("恐龙当家_BD国粤英3语双字.mp4").clean_title, "恐龙当家");
        assert_eq!(MediaNameCleaner::clean("无敌破坏王_BD国粤英3语双字.mp4").clean_title, "无敌破坏王");
    }

    #[test]
    fn test_clean_movie_matrix() {
        let raw = "The.Matrix.1999.2160p.UHD.BluRay.x265.TrueHD.7.1.Atmos-SWTYBLZ.mkv";
        let res = MediaNameCleaner::clean(raw);
        assert_eq!(res.clean_title, "The Matrix");
        assert_eq!(res.year, Some(1999));
        assert!(!res.is_tv);
    }

    #[test]
    fn test_clean_chinese_ad_movie() {
        let raw = "[阳光电影www.ygdy8.com].流浪地球2.2023.HD.1080p.国语中字.mkv";
        let res = MediaNameCleaner::clean(raw);
        assert_eq!(res.clean_title, "流浪地球2");
        assert_eq!(res.year, Some(2023));
        assert!(!res.is_tv);
    }

    #[test]
    fn test_clean_tv_series() {
        let raw = "[人人影视]权力的游戏.Game.of.Thrones.S08E01.1080p.mkv";
        let res = MediaNameCleaner::clean(raw);
        assert_eq!(res.season, Some(8));
        assert_eq!(res.episode, Some(1));
        assert!(res.is_tv);
        assert!(res.clean_title.contains("权力的游戏"));
    }

    #[test]
    fn test_clean_oppenheimer() {
        let raw = "Oppenheimer.2023.IMAX.2160p.UHD.HDR.mkv";
        let res = MediaNameCleaner::clean(raw);
        assert_eq!(res.clean_title, "Oppenheimer");
        assert_eq!(res.year, Some(2023));
    }
}
