//! 内置趣味设备名称生成器
//! 适用于局域网零门槛人际沟通（类似 LocalSend / 游戏随机名机制）

const ADJECTIVES_ZH: &[&str] = &[
    "机智的", "敏捷的", "快乐的", "安静的", "愤怒的", "好奇的", "热情的", "淡定的",
    "早起的", "奔跑的", "神秘的", "勇敢的", "温柔的", "认真的", "酷酷的", "阳光的",
    "呆萌的", "灵巧的", "勤劳的", "随和的", "优雅的", "顽皮的", "佛系的", "闪光的",
    "自信的", "憨厚的", "专注的", "潇洒的", "活泼的", "聪明的", "暖心的", "谦逊的",
    "沉稳的", "元气的", "甜甜的", "自由的", "坚强的", "友善的", "耐心的", "豪爽的",
    "从容的", "开朗的", "大方的", "可爱的", "稳重的", "纯真的", "风趣的", "博学的",
    "探索的", "灵动的", "幽默的", "坚韧的", "热血的", "自在的", "灵敏的", "清爽的",
    "漫步的", "奇妙的", "飞扬的", "逍遥的", "蓬勃的", "悠闲的", "闪烁的", "聪颖的",
];

const NOUNS_ZH: &[&str] = &[
    "桃子", "柴犬", "海獭", "蓝鲸", "青苹果", "向日葵", "松鼠", "咖啡豆", "大熊猫", "小竹子",
    "奇异果", "考拉", "柠檬", "布偶猫", "金毛", "西瓜", "草莓", "海豚", "企鹅", "刺猬",
    "车厘子", "银杏叶", "小橘猫", "火龙果", "小浣熊", "斑马", "羊驼", "小海豹", "葡萄",
    "小仓鼠", "波斯猫", "红富士", "多肉", "小雏菊", "金丝雀", "小鹿", "蒲公英", "小兔子", "蜜桃",
    "小八哥", "大叶榕", "树懒", "绿萝", "猕猴桃", "小狐狸", "芒果", "海鸥", "小青柑",
    "雪纳瑞", "小柯基", "郁金香", "小山雀", "蓝莓", "开心果", "小熊猫", "小水豚", "薄荷叶", "小恐龙",
    "甜甜圈", "小黄鸭", "水蜜桃", "小海龟", "金枪鱼", "小天鹅", "雪貂", "小雪狐",
];

const ADJECTIVES_EN: &[&str] = &[
    "Clever", "Swift", "Happy", "Quiet", "Spicy", "Curious", "Warm", "Calm",
    "Early", "Dashing", "Misty", "Brave", "Gentle", "Focused", "Cool", "Sunny",
    "Goofy", "Nimble", "Busy", "Chill", "Graceful", "Playful", "Zen", "Sparkling",
    "Bold", "Honest", "Steady", "Breezy", "Lively", "Bright", "Cozy", "Humble",
    "Composed", "Peppy", "Sweet", "Free", "Sturdy", "Friendly", "Patient", "Hearty",
    "Serene", "Cheerful", "Generous", "Cute", "Mellow", "Pure", "Witty", "Wise",
    "Roaming", "Agile", "Jolly", "Resilient", "Spirited", "Easygoing", "Alert", "Fresh",
    "Strolling", "Wondrous", "Soaring", "Carefree", "Vibrant", "Leisurely", "Twinkling", "Sharp",
];

const NOUNS_EN: &[&str] = &[
    "Peach", "Shiba", "Otter", "Whale", "Apple", "Sunflower", "Squirrel", "CoffeeBean", "Panda", "Bamboo",
    "Kiwi", "Koala", "Lemon", "Ragdoll", "Retriever", "Melon", "Berry", "Dolphin", "Penguin", "Hedgehog",
    "Cherry", "Ginkgo", "Tabby", "Dragonfruit", "Raccoon", "Zebra", "Alpaca", "Seal", "Grape",
    "Hamster", "Persian", "Fuji", "Succulent", "Daisy", "Canary", "Deer", "Dandelion", "Bunny", "Nectarine",
    "Myna", "Banyan", "Sloth", "Pothos", "Kiwifruit", "Fox", "Mango", "Seagull", "Tangerine",
    "Schnauzer", "Corgi", "Tulip", "Chickadee", "Blueberry", "Pistachio", "RedPanda", "Capybara", "Mint", "Dino",
    "Donut", "Duckling", "HoneyPeach", "Turtle", "Tuna", "Swan", "Ferret", "SnowFox",
];

/// 判断语言标识是否为中文（如 "zh-CN", "zh_TW", "zh"）
pub fn is_chinese_locale(locale: &str) -> bool {
    locale.trim().to_ascii_lowercase().starts_with("zh")
}

/// 探测当前系统/运行环境语言标识（优先读取环境变量 `LANMESH_LOCALE`，其次系统区域设置，默认 `"en-US"`）
pub fn detect_system_locale() -> String {
    if let Ok(loc) = std::env::var("LANMESH_LOCALE") {
        let trimmed = loc.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(desktop) = hkcu.open_subkey("Control Panel\\Desktop") {
            if let Ok(langs) = desktop.get_value::<Vec<String>, _>("PreferredUILanguages") {
                if let Some(first) = langs.into_iter().find(|s| !s.trim().is_empty()) {
                    return first.trim().to_string();
                }
            }
        }
        if let Ok(intl) = hkcu.open_subkey("Control Panel\\International") {
            if let Ok(loc) = intl.get_value::<String, _>("LocaleName") {
                let trimmed = loc.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(key) {
                let trimmed = val.trim();
                if !trimmed.is_empty()
                    && !trimmed.eq_ignore_ascii_case("C")
                    && !trimmed.eq_ignore_ascii_case("POSIX")
                    && !trimmed.starts_with("C.")
                {
                    return trimmed.split('.').next().unwrap_or(trimmed).to_string();
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Ok(output) = std::process::Command::new("defaults")
                .args(["read", "-g", "AppleLocale"])
                .output()
            {
                if output.status.success() {
                    let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if !s.is_empty() {
                        return s;
                    }
                }
            }
        }
    }

    "en-US".to_string()
}

/// 按指定语言随机生成一个自然趣味的设备昵称（中文如“愤怒的桃子”，英文如“Sunny Otter”）
pub fn generate_random_nickname_for_locale(locale: &str) -> String {
    let u = uuid::Uuid::new_v4();
    let bytes = u.as_bytes();

    if is_chinese_locale(locale) {
        let adj_idx = (((bytes[0] as usize) << 8) | (bytes[1] as usize)) % ADJECTIVES_ZH.len();
        let noun_idx = (((bytes[2] as usize) << 8) | (bytes[3] as usize)) % NOUNS_ZH.len();
        format!("{}{}", ADJECTIVES_ZH[adj_idx], NOUNS_ZH[noun_idx])
    } else {
        let adj_idx = (((bytes[0] as usize) << 8) | (bytes[1] as usize)) % ADJECTIVES_EN.len();
        let noun_idx = (((bytes[2] as usize) << 8) | (bytes[3] as usize)) % NOUNS_EN.len();
        format!("{} {}", ADJECTIVES_EN[adj_idx], NOUNS_EN[noun_idx])
    }
}

/// 按当前系统语言随机生成一个自然趣味的设备昵称
pub fn generate_random_nickname() -> String {
    generate_random_nickname_for_locale(&detect_system_locale())
}

/// 判断名称是否为内置中文随机昵称
pub fn is_auto_generated_zh_nickname(name: &str) -> bool {
    let trimmed = name.trim();
    for adj in ADJECTIVES_ZH {
        if let Some(rest) = trimmed.strip_prefix(adj) {
            if NOUNS_ZH.contains(&rest) {
                return true;
            }
        }
    }
    false
}

/// 判断名称是否为内置英文随机昵称
pub fn is_auto_generated_en_nickname(name: &str) -> bool {
    let trimmed = name.trim();
    let Some((adj, noun)) = trimmed.split_once(' ') else {
        return false;
    };
    ADJECTIVES_EN.contains(&adj) && NOUNS_EN.contains(&noun)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_nickname() {
        let name = generate_random_nickname();
        assert!(!name.is_empty());
        println!("Sample generated nickname: {}", name);
    }

    #[test]
    fn test_generate_nickname_for_locale() {
        let zh = generate_random_nickname_for_locale("zh-CN");
        assert!(is_auto_generated_zh_nickname(&zh));
        assert!(!is_auto_generated_en_nickname(&zh));

        let en = generate_random_nickname_for_locale("en-US");
        assert!(is_auto_generated_en_nickname(&en));
        assert!(!is_auto_generated_zh_nickname(&en));
        assert!(en.contains(' '));
    }

    #[test]
    fn test_is_auto_generated_nickname_rejects_custom() {
        assert!(!is_auto_generated_zh_nickname("我的工作电脑"));
        assert!(!is_auto_generated_en_nickname("My Workstation"));
        assert!(!is_auto_generated_en_nickname("SunnyOtter"));
    }
}
