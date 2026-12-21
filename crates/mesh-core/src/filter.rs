use mesh_protocol::rest::ShareFilterConfig;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct CompiledRule {
    pub pattern: String,
    pub is_negated: bool,
    pub dir_only: bool,
    pub regex: Regex,
}

/// 预编译路径过滤器（只在配置变更或进入请求时编译一次，避免循环遍历内频繁 Regex 编译与内存分配）
/// 支持基于树形拓扑的“父级推断与作用域剪枝（Scope Pruning）”
#[derive(Debug, Clone)]
pub struct CompiledPathFilter {
    pub custom_rules: Vec<CompiledRule>,
    /// 所有的被忽略子目录自身及子树（用于第一关：当前打开目录是否在黑名单子树内）
    pub ignored_subtrees: Vec<String>,
    /// 按直接父级建立的哈希索引：Parent Rel Path (小写) -> 该父级下被排除的直属子文件夹名集合 (小写)
    /// 比如："found.000" 的父级是 ""（根目录），子项是 "found.000"；
    /// 比如："files/temp" 的父级是 "files"，子项是 "temp"；
    pub direct_ignored_children_by_parent: HashMap<String, HashSet<String>>,
    pub filter_hidden: bool,
    pub filter_system: bool,
    pub filter_dev_build: bool,
    pub filter_temp: bool,
    /// 快速判断是否存在任何通用规则（若无 custom_rules 且所有 filter_* 都为 false，则通用检查彻底为 0 耗时）
    pub has_universal_rules: bool,
}

/// 针对特定打开目录的高性能剪枝上下文
pub struct DirFilterContext<'a> {
    filter: &'a CompiledPathFilter,
    /// 相对于共享根目录的当前路径（小写，根目录为 ""）
    curr_rel: String,
    /// 当前目录下需要被排除的直属子目录名称集合（如果当前目录不是任何排除项的直接父级，则为 None，100% 剪枝短路）
    direct_excluded_subdirs: Option<&'a HashSet<String>>,
    /// 是否需要对子项执行常规枚举与自定义通配符检查
    has_universal_rules: bool,
}

impl CompiledPathFilter {
    pub fn new(config: &ShareFilterConfig) -> Self {
        let custom_rules = PathFilterMatcher::compile_custom_rules(&config.custom_rules);
        let mut ignored_subtrees = Vec::new();
        let mut direct_ignored_children_by_parent: HashMap<String, HashSet<String>> = HashMap::new();

        for s in &config.ignored_subdirs {
            let clean = s.trim().replace('\\', "/").trim_matches('/').to_lowercase();
            if clean.is_empty() {
                continue;
            }
            ignored_subtrees.push(clean.clone());

            // 依据路径切分推导其直接父级与直属子项名
            if let Some(idx) = clean.rfind('/') {
                let parent_rel = clean[..idx].to_string();
                let child_name = clean[idx + 1..].to_string();
                direct_ignored_children_by_parent
                    .entry(parent_rel)
                    .or_default()
                    .insert(child_name);
            } else {
                // 没有 '/'，说明直接位于共享根目录下，父级相对路径为 ""
                direct_ignored_children_by_parent
                    .entry(String::new())
                    .or_default()
                    .insert(clean);
            }
        }

        let mut filter_hidden = false;
        let mut filter_system = false;
        let mut filter_dev_build = false;
        let mut filter_temp = false;

        for e in &config.ignored_enums {
            match e.as_str() {
                "hidden" => filter_hidden = true,
                "system" => filter_system = true,
                "dev_build" => filter_dev_build = true,
                "temp" => filter_temp = true,
                _ => {}
            }
        }

        let has_universal_rules = !custom_rules.is_empty()
            || filter_hidden
            || filter_system
            || filter_dev_build
            || filter_temp;

        Self {
            custom_rules,
            ignored_subtrees,
            direct_ignored_children_by_parent,
            filter_hidden,
            filter_system,
            filter_dev_build,
            filter_temp,
            has_universal_rules,
        }
    }

    /// 第一关（入口守门）：检查进入的目标目录自身是否位于被排除的子树内（403 检查）
    pub fn is_current_dir_excluded(&self, share_root: &Path, target_dir: &Path) -> bool {
        let norm_rel = match PathFilterMatcher::get_relative_path(share_root, target_dir) {
            Some(r) => r,
            None => return false,
        };
        if norm_rel.is_empty() {
            return false; // 共享根目录本身绝对不拦截
        }
        let lower_rel = norm_rel.to_lowercase();
        for tree in &self.ignored_subtrees {
            if lower_rel == *tree || lower_rel.starts_with(&format!("{}/", tree)) {
                return true;
            }
        }
        false
    }

    /// 为当前打开的目录创建剪枝上下文：一次性锁定当前目录层级的直属排除规则
    pub fn create_dir_context<'a>(&'a self, share_root: &Path, target_dir: &Path) -> DirFilterContext<'a> {
        let curr_rel = PathFilterMatcher::get_relative_path(share_root, target_dir)
            .map(|s| s.to_lowercase())
            .unwrap_or_default();

        let direct_excluded_subdirs = self.direct_ignored_children_by_parent.get(&curr_rel);

        DirFilterContext {
            filter: self,
            curr_rel,
            direct_excluded_subdirs,
            has_universal_rules: self.has_universal_rules,
        }
    }

    /// 检查通用规则（常规枚举与自定义通配符规则）
    pub fn check_universal_rules(&self, parent_rel: &str, child_lower: &str, is_dir: bool) -> bool {
        // (a) 隐藏项: "hidden"
        if self.filter_hidden {
            if child_lower.starts_with('.') || child_lower.starts_with('$') || child_lower.starts_with("~$") {
                return true;
            }
        }

        // (b) 系统保护项: "system"
        if self.filter_system {
            if child_lower == "system volume information"
                || child_lower == "$recycle.bin"
                || child_lower == "recovery"
                || child_lower == "desktop.ini"
                || child_lower == "thumbs.db"
                || child_lower == "dumpstack.log"
                || child_lower == "pagefile.sys"
                || child_lower == "hiberfil.sys"
                || child_lower == "swapfile.sys"
                || child_lower.starts_with("mesh.sqlite")
                || child_lower.ends_with(".sqlite")
                || child_lower.ends_with(".sqlite-wal")
                || child_lower.ends_with(".sqlite-shm")
            {
                return true;
            }
            if child_lower.starts_with("found.") {
                if let Some(suffix) = child_lower.strip_prefix("found.") {
                    if suffix.chars().all(|c| c.is_ascii_digit()) {
                        return true;
                    }
                }
            }
        }

        // (c) 开发构建产物: "dev_build"
        if self.filter_dev_build {
            if child_lower == "node_modules"
                || child_lower == "target"
                || child_lower == "build"
                || child_lower == "dist"
                || child_lower == "out"
                || child_lower == "bin"
                || child_lower == "obj"
                || child_lower == ".git"
                || child_lower == ".dart_tool"
                || child_lower == ".gradle"
                || child_lower == ".idea"
                || child_lower == ".vscode"
                || child_lower == ".pnpm-store"
                || child_lower == "__pycache__"
                || child_lower == "venv"
                || child_lower == ".venv"
            {
                return true;
            }
        }

        // (d) 临时文件: "temp"
        if self.filter_temp && !is_dir {
            if child_lower == "daemon.port"
                || child_lower == "daemon_info.json"
                || child_lower == "window_state.json"
                || child_lower.ends_with(".tmp")
                || child_lower.ends_with(".temp")
                || child_lower.ends_with(".part")
                || child_lower.ends_with(".crdownload")
                || child_lower.ends_with(".lock")
            {
                return true;
            }
        }

        // (e) 自定义类 Syncthing 规则
        if !self.custom_rules.is_empty() {
            let full_rel = if parent_rel.is_empty() {
                child_lower.to_string()
            } else {
                format!("{}/{}", parent_rel, child_lower)
            };

            for rule in &self.custom_rules {
                if rule.dir_only && !is_dir {
                    continue;
                }
                if rule.regex.is_match(&full_rel) {
                    if rule.is_negated {
                        return false; // ! 白名单保留
                    } else {
                        return true; // 命中普通规则
                    }
                }
            }
        }

        false
    }

    /// 高性能过滤判定：全路径通用接口（兼容性保证）
    pub fn is_ignored(&self, share_root: &Path, target_path: &Path, is_dir: bool) -> bool {
        // 1. 获取相对于共享根目录的路径（斜杠统一为 '/'）
        let norm_rel = match PathFilterMatcher::get_relative_path(share_root, target_path) {
            Some(r) => r,
            None => return false,
        };

        if norm_rel.is_empty() {
            return false; // 共享根目录本身绝对不忽略
        }

        let lower_rel = norm_rel.to_lowercase();

        // 0. 数据存储目录与内部缓存目录、操作系统级内核独占保护文件（强制全局忽略）
        if lower_rel.split('/').any(|c| {
            c == "lanmesh"
                || c == ".lanmesh"
                || c == "lan-mesh"
                || c == ".lan-mesh"
                || c == "thumbnails"
                || c == "clipboard"
        }) {
            return true;
        }

        let eff_data = crate::config::resolve_effective_data_dir();
        let def_data = crate::config::resolve_default_data_dir();
        if target_path.starts_with(&eff_data) || target_path.starts_with(&def_data) {
            return true;
        }

        let target_name = lower_rel.split('/').last().unwrap_or("");
        if target_name == "system volume information"
            || target_name == "$recycle.bin"
            || target_name.starts_with('$')
            || target_name.ends_with(".sys")
            || target_name.starts_with("dumpstack.log")
            || target_name == "bootmgr"
            || target_name == "bootnxt"
        {
            return true;
        }

        // 2. 检查自定义类 Syncthing 规则
        for rule in &self.custom_rules {
            if rule.dir_only && !is_dir {
                continue;
            }
            if rule.regex.is_match(&lower_rel) {
                if rule.is_negated {
                    return false;
                } else {
                    return true;
                }
            }
        }

        // 3. 检查通过 TreeSelect 勾选的被忽略子目录
        for lower_sub in &self.ignored_subtrees {
            if lower_rel == *lower_sub || lower_rel.starts_with(&format!("{}/", lower_sub)) {
                return true;
            }
        }

        // 4. 检查常规过滤枚举
        let rel_segments: Vec<&str> = lower_rel.split('/').collect();
        let target_file_name = rel_segments.last().copied().unwrap_or("");

        if self.filter_hidden {
            for comp in &rel_segments {
                if comp.starts_with('.') || comp.starts_with('$') || comp.starts_with("~$") {
                    return true;
                }
            }
        }

        if self.filter_system {
            for comp in &rel_segments {
                if *comp == "system volume information"
                    || *comp == "$recycle.bin"
                    || *comp == "recovery"
                    || *comp == "desktop.ini"
                    || *comp == "thumbs.db"
                    || *comp == "dumpstack.log"
                    || *comp == "pagefile.sys"
                    || *comp == "hiberfil.sys"
                    || *comp == "swapfile.sys"
                    || comp.starts_with("mesh.sqlite")
                    || comp.ends_with(".sqlite")
                    || comp.ends_with(".sqlite-wal")
                    || comp.ends_with(".sqlite-shm")
                {
                    return true;
                }
                if comp.starts_with("found.") {
                    if let Some(suffix) = comp.strip_prefix("found.") {
                        if suffix.chars().all(|c| c.is_ascii_digit()) {
                            return true;
                        }
                    }
                }
            }
        }

        if self.filter_dev_build {
            for comp in &rel_segments {
                if *comp == "node_modules"
                    || *comp == "target"
                    || *comp == "build"
                    || *comp == "dist"
                    || *comp == "out"
                    || *comp == "bin"
                    || *comp == "obj"
                    || *comp == ".git"
                    || *comp == ".dart_tool"
                    || *comp == ".gradle"
                    || *comp == ".idea"
                    || *comp == ".vscode"
                    || *comp == ".pnpm-store"
                    || *comp == "__pycache__"
                    || *comp == "venv"
                    || *comp == ".venv"
                {
                    return true;
                }
            }
        }

        if self.filter_temp {
            if target_file_name == "daemon.port"
                || target_file_name == "daemon_info.json"
                || target_file_name == "window_state.json"
                || target_file_name.ends_with(".tmp")
                || target_file_name.ends_with(".temp")
                || target_file_name.ends_with(".part")
                || target_file_name.ends_with(".crdownload")
                || target_file_name.ends_with(".lock")
            {
                return true;
            }
        }

        false
    }
}

impl<'a> DirFilterContext<'a> {
    /// 直属子项过滤判定：运用“父级短路剪枝”核心算法
    /// - 若当前目录根本不是任何被排除子目录的直接父级，直接跳过排除子目录比对（0 次字符串比较，0 次哈希 lookup）
    /// - 若当前目录恰好是直接父级，执行单次 O(1) 的 HashSet lookup
    #[inline]
    pub fn is_child_ignored(&self, child_name: &str, is_dir: bool) -> bool {
        let child_lower = child_name.to_lowercase();

        // 1. 父级拓扑剪枝检查：当前目录是否有被排除的直属子目录
        if is_dir {
            if let Some(excluded_set) = self.direct_excluded_subdirs {
                if excluded_set.contains(&child_lower) {
                    return true;
                }
            }
        }

        // 2. 通用规则检查（常规枚举与自定义通配符规则）
        if !self.has_universal_rules {
            return false;
        }

        self.filter.check_universal_rules(&self.curr_rel, &child_lower, is_dir)
    }
}

pub struct PathFilterMatcher;

impl PathFilterMatcher {
    /// 标准化提取相对于共享根目录的路径（统一斜杠为 '/'，大小写保持原样，根目录自身返回 ""）
    pub fn get_relative_path(share_root: &Path, target_path: &Path) -> Option<String> {
        let norm_root = share_root.to_string_lossy().replace('/', "\\");
        let root_clean = norm_root.trim_end_matches('\\').to_string();
        let root_lower = root_clean.to_lowercase();

        let norm_target = target_path.to_string_lossy().replace('/', "\\");
        let target_clean = norm_target.trim_end_matches('\\').to_string();
        let target_lower = target_clean.to_lowercase();

        // 目标路径就是共享根目录自身
        if target_lower == root_lower {
            return Some(String::new());
        }

        // 检查 target 是否位于 root 之下
        let prefix_lower = format!("{}\\", root_lower);
        if target_lower.starts_with(&prefix_lower) {
            let rel = &norm_target[prefix_lower.len()..];
            return Some(rel.replace('\\', "/").trim_matches('/').to_string());
        }

        // 兜底尝试标准 strip_prefix
        target_path.strip_prefix(share_root).ok().map(|p| {
            p.to_string_lossy()
                .replace('\\', "/")
                .trim_matches('/')
                .to_string()
        })
    }

    /// 编译类 Syncthing 规则列表
    pub fn compile_custom_rules(rules: &[String]) -> Vec<CompiledRule> {
        let mut compiled = Vec::new();
        for raw in rules {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
                continue;
            }

            let (is_negated, rest) = if let Some(stripped) = trimmed.strip_prefix('!') {
                (true, stripped.trim())
            } else {
                (false, trimmed)
            };

            if rest.is_empty() {
                continue;
            }

            let (dir_only, rest) = if let Some(stripped) = rest.strip_suffix('/') {
                (true, stripped.trim())
            } else {
                (false, rest)
            };

            let is_root_anchored = rest.starts_with('/');
            let clean_pattern = rest.trim_start_matches('/');

            if let Some(re) = Self::glob_to_regex(clean_pattern, is_root_anchored) {
                compiled.push(CompiledRule {
                    pattern: trimmed.to_string(),
                    is_negated,
                    dir_only,
                    regex: re,
                });
            }
        }
        compiled
    }

    /// 将 glob 通配符转换为 Regex
    fn glob_to_regex(pattern: &str, root_anchored: bool) -> Option<Regex> {
        let mut regex_str = String::from("^");
        if !root_anchored {
            regex_str.push_str("(?:.*/)?");
        }

        let mut chars = pattern.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '*' => {
                    if chars.peek() == Some(&'*') {
                        chars.next();
                        if chars.peek() == Some(&'/') {
                            chars.next();
                            regex_str.push_str("(?:.*/)?");
                        } else {
                            regex_str.push_str(".*");
                        }
                    } else {
                        regex_str.push_str("[^/]*");
                    }
                }
                '?' => {
                    regex_str.push_str("[^/]");
                }
                '.' | '+' | '(' | ')' | '{' | '}' | '[' | ']' | '^' | '$' | '|' | '\\' => {
                    regex_str.push('\\');
                    regex_str.push(c);
                }
                _ => {
                    regex_str.push(c);
                }
            }
        }

        regex_str.push_str("(?:/.*)?$");
        Regex::new(&format!("(?i){}", regex_str)).ok()
    }

    /// 核心匹配函数：判断指定路径是否应该被过滤忽略
    pub fn is_ignored(
        share_root: &Path,
        target_path: &Path,
        is_dir: bool,
        config: &ShareFilterConfig,
    ) -> bool {
        // 1. 获取相对于共享根目录的路径（斜杠统一为 '/'）
        let norm_rel = match Self::get_relative_path(share_root, target_path) {
            Some(r) => r,
            None => return false,
        };

        if norm_rel.is_empty() {
            return false; // 共享根目录本身绝对不忽略
        }

        let lower_rel = norm_rel.to_lowercase();

        // 0. 数据存储目录与内部缓存目录、操作系统级内核独占保护文件（强制全局忽略）
        if lower_rel.split('/').any(|c| {
            c == "lanmesh"
                || c == ".lanmesh"
                || c == "lan-mesh"
                || c == ".lan-mesh"
                || c == "thumbnails"
                || c == "clipboard"
        }) {
            return true;
        }

        let eff_data = crate::config::resolve_effective_data_dir();
        let def_data = crate::config::resolve_default_data_dir();
        if target_path.starts_with(&eff_data) || target_path.starts_with(&def_data) {
            return true;
        }

        let target_name = lower_rel.split('/').last().unwrap_or("");
        if target_name == "system volume information"
            || target_name == "$recycle.bin"
            || target_name.starts_with('$')
            || target_name.ends_with(".sys")
            || target_name.starts_with("dumpstack.log")
            || target_name == "bootmgr"
            || target_name == "bootnxt"
        {
            return true;
        }

        // 2. 检查自定义类 Syncthing 规则（支持 ! 白名单保留规则）
        if !config.custom_rules.is_empty() {
            let compiled_rules = Self::compile_custom_rules(&config.custom_rules);
            for rule in &compiled_rules {
                if rule.dir_only && !is_dir {
                    continue;
                }
                if rule.regex.is_match(&lower_rel) {
                    if rule.is_negated {
                        return false; // ! 白名单保留规则生效
                    } else {
                        return true; // 普通规则命中过滤
                    }
                }
            }
        }

        // 3. 检查通过 TreeSelect 勾选的被忽略子目录
        for sub in &config.ignored_subdirs {
            let clean_sub = sub.trim().replace('\\', "/").trim_matches('/').to_string();
            if clean_sub.is_empty() {
                continue;
            }
            let lower_sub = clean_sub.to_lowercase();
            if lower_rel == lower_sub || lower_rel.starts_with(&format!("{}/", lower_sub)) {
                return true;
            }
        }

        // 4. 检查常规过滤枚举（严格仅检查相对路径各层级与直属文件名，绝不检查 share_root 祖先）
        let enums = &config.ignored_enums;
        let rel_segments: Vec<&str> = lower_rel.split('/').collect();
        let target_file_name = rel_segments.last().copied().unwrap_or("");

        // (a) 隐藏项: "hidden"
        if enums.iter().any(|e| e == "hidden") {
            for comp in &rel_segments {
                if comp.starts_with('.') || comp.starts_with('$') || comp.starts_with("~$") {
                    return true;
                }
            }
        }

        // (b) 系统保护项: "system"
        if enums.iter().any(|e| e == "system") {
            for comp in &rel_segments {
                if *comp == "system volume information"
                    || *comp == "$recycle.bin"
                    || *comp == "recovery"
                    || *comp == "desktop.ini"
                    || *comp == "thumbs.db"
                    || *comp == "dumpstack.log"
                    || *comp == "pagefile.sys"
                    || *comp == "hiberfil.sys"
                    || *comp == "swapfile.sys"
                    || comp.starts_with("mesh.sqlite")
                    || comp.ends_with(".sqlite")
                    || comp.ends_with(".sqlite-wal")
                    || comp.ends_with(".sqlite-shm")
                {
                    return true;
                }
                if comp.starts_with("found.") {
                    if let Some(suffix) = comp.strip_prefix("found.") {
                        if suffix.chars().all(|c| c.is_ascii_digit()) {
                            return true;
                        }
                    }
                }
            }
        }

        // (c) 开发构建产物: "dev_build"
        if enums.iter().any(|e| e == "dev_build") {
            for comp in &rel_segments {
                if *comp == "node_modules"
                    || *comp == "target"
                    || *comp == "build"
                    || *comp == "dist"
                    || *comp == "out"
                    || *comp == "bin"
                    || *comp == "obj"
                    || *comp == ".git"
                    || *comp == ".dart_tool"
                    || *comp == ".gradle"
                    || *comp == ".idea"
                    || *comp == ".vscode"
                    || *comp == ".pnpm-store"
                    || *comp == "__pycache__"
                    || *comp == "venv"
                    || *comp == ".venv"
                {
                    return true;
                }
            }
        }

        // (d) 临时文件: "temp"
        if enums.iter().any(|e| e == "temp") {
            if target_file_name.ends_with(".tmp")
                || target_file_name.ends_with(".temp")
                || target_file_name.ends_with(".part")
                || target_file_name.ends_with(".crdownload")
                || target_file_name.ends_with(".lock")
                || target_file_name.ends_with(".swp")
                || target_file_name.ends_with(".bak")
                || target_file_name == "daemon.port"
                || target_file_name == "daemon_info.json"
                || target_file_name == "window_state.json"
            {
                return true;
            }
        }

        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_ignored_subdirs() {
        let root = PathBuf::from("D:/Work");
        let mut config = ShareFilterConfig::default();
        config.ignored_subdirs = vec!["secret".to_string(), "temp/cache".to_string()];

        assert!(PathFilterMatcher::is_ignored(&root, &root.join("secret"), true, &config));
        assert!(PathFilterMatcher::is_ignored(&root, &root.join("secret/file.txt"), false, &config));
        assert!(PathFilterMatcher::is_ignored(&root, &root.join("temp/cache/sub"), true, &config));
        assert!(!PathFilterMatcher::is_ignored(&root, &root.join("public"), true, &config));
        assert!(!PathFilterMatcher::is_ignored(&root, &root.join("temp/other"), true, &config));
    }

    #[test]
    fn test_custom_rules_syncthing_style() {
        let root = PathBuf::from("D:/Work");
        let mut config = ShareFilterConfig::default();
        config.custom_rules = vec![
            "!important.log".to_string(),
            "*.log".to_string(),
            "/build".to_string(),
            "cache/".to_string(),
        ];

        // !important.log 命中白名单不被忽略
        assert!(!PathFilterMatcher::is_ignored(&root, &root.join("important.log"), false, &config));
        // other.log 命中 *.log 被忽略
        assert!(PathFilterMatcher::is_ignored(&root, &root.join("other.log"), false, &config));
        assert!(PathFilterMatcher::is_ignored(&root, &root.join("sub/test.log"), false, &config));
        // 根目录下的 build 被忽略
        assert!(PathFilterMatcher::is_ignored(&root, &root.join("build"), true, &config));
        // cache/ 目录匹配
        assert!(PathFilterMatcher::is_ignored(&root, &root.join("cache"), true, &config));
    }

    #[test]
    fn test_windows_drive_root_compatibility() {
        let root1 = PathBuf::from("E:");
        let root2 = PathBuf::from("E:\\");
        let target_root1 = PathBuf::from("E:\\");
        let target_root2 = PathBuf::from("E:");
        let config = ShareFilterConfig::default();

        // 共享根目录自身无论带不带斜杠，绝不忽略
        assert!(!PathFilterMatcher::is_ignored(&root1, &target_root1, true, &config));
        assert!(!PathFilterMatcher::is_ignored(&root1, &target_root2, true, &config));
        assert!(!PathFilterMatcher::is_ignored(&root2, &target_root1, true, &config));
        assert!(!PathFilterMatcher::is_ignored(&root2, &target_root2, true, &config));

        // 根目录下的常规子目录
        let normal_sub = PathBuf::from("E:\\control_ba_zhong");
        assert!(!PathFilterMatcher::is_ignored(&root1, &normal_sub, true, &config));
        assert!(!PathFilterMatcher::is_ignored(&root2, &normal_sub, true, &config));

        // 根目录下的系统保留项命中系统过滤
        let sys_sub = PathBuf::from("E:\\System Volume Information");
        assert!(PathFilterMatcher::is_ignored(&root1, &sys_sub, true, &config));
        assert!(PathFilterMatcher::is_ignored(&root2, &sys_sub, true, &config));

        let found_sub = PathBuf::from("E:\\found.000");
        assert!(PathFilterMatcher::is_ignored(&root1, &found_sub, true, &config));
    }

    #[test]
    fn test_scope_pruning_and_parent_inference() {
        let root = PathBuf::from("E:\\");
        let mut config = ShareFilterConfig::default();
        // 勾选排除了根目录下的 found.000，以及子目录 files/temp
        config.ignored_subdirs = vec!["found.000".to_string(), "files/temp".to_string()];

        let filter = CompiledPathFilter::new(&config);

        // 1. 验证直接父级索引结构是否正确构建
        assert_eq!(filter.direct_ignored_children_by_parent.get("").unwrap().contains("found.000"), true);
        assert_eq!(filter.direct_ignored_children_by_parent.get("files").unwrap().contains("temp"), true);
        assert_eq!(filter.direct_ignored_children_by_parent.get("photos"), None);

        // 2. 场景 A：打开根目录 E:\ (其相对路径为 "") -> 是 found.000 的直接父级
        let root_ctx = filter.create_dir_context(&root, &root);
        assert!(root_ctx.direct_excluded_subdirs.is_some());
        assert!(root_ctx.is_child_ignored("found.000", true));
        assert!(!root_ctx.is_child_ignored("files", true));
        assert!(!root_ctx.is_child_ignored("photos", true));

        // 3. 场景 B：打开不相关的子目录 E:\photos -> 根本不是任何排除项的父级，100% 剪枝短路
        let photos_dir = root.join("photos");
        let photos_ctx = filter.create_dir_context(&root, &photos_dir);
        assert!(photos_ctx.direct_excluded_subdirs.is_none()); // 确认已剪枝短路
        assert!(!photos_ctx.is_child_ignored("vacation", true));
        assert!(!photos_ctx.is_child_ignored("temp", true)); // photos 下的 temp 绝不受 files/temp 影响

        // 4. 场景 C：打开 E:\files -> 是 files/temp 的直接父级
        let files_dir = root.join("files");
        let files_ctx = filter.create_dir_context(&root, &files_dir);
        assert!(files_ctx.direct_excluded_subdirs.is_some());
        assert!(files_ctx.is_child_ignored("temp", true)); // 命中排除
        assert!(!files_ctx.is_child_ignored("src", true));

        // 5. 场景 D：入口第一关守门 403 检查
        assert!(!filter.is_current_dir_excluded(&root, &root));
        assert!(!filter.is_current_dir_excluded(&root, &files_dir));
        assert!(filter.is_current_dir_excluded(&root, &root.join("found.000")));
        assert!(filter.is_current_dir_excluded(&root, &root.join("files/temp")));
        assert!(filter.is_current_dir_excluded(&root, &root.join("files/temp/sub")));
    }
}
