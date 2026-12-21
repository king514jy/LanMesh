use content_inspector::{inspect, ContentType};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::path::Path;
use std::sync::OnceLock;

/// GitHub 官方标准与通用开发环境 Ignore 规则预设表
/// 覆盖主流语言（Node、Rust、Python、Java、Go、C++ 等）、开发工具、操作系统与运行时缓存
pub const DEFAULT_GITIGNORE_PRESETS: &[&str] = &[
    // --- 1. 日志与转储文件 ---
    "*.log",
    "*.log.*",
    "npm-debug.log*",
    "yarn-debug.log*",
    "yarn-error.log*",
    "pnpm-debug.log*",
    "lerna-debug.log*",
    "dumpstack.log*",
    "*.stackdump",
    "core.*",
    "*.pid",
    "*.seed",
    "*.pid.lock",

    // --- 2. 依赖管理与版本锁定元数据 ---
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "Cargo.lock",
    "composer.lock",
    "Pipfile.lock",
    "poetry.lock",
    "Gemfile.lock",
    "mix.lock",
    "packages.lock.json",

    // --- 3. 常见开发语言构建输出与中间物 ---
    "target/",
    "node_modules/",
    "dist/",
    "build/",
    "out/",
    "bin/",
    "obj/",
    "*.out",
    "*.o",
    "*.obj",
    "*.dll",
    "*.dylib",
    "*.so",
    "*.a",
    "*.lib",
    "*.class",
    "*.jar",
    "*.war",
    "*.ear",
    "*.pyc",
    "*.pyo",
    "__pycache__/",
    "*.tsbuildinfo",
    "*.d.ts",
    "*.d.ts.map",
    "*.map",
    "*.min.js",
    "*.min.css",

    // --- 4. 操作系统与资源管理器噪音 ---
    ".DS_Store",
    ".DS_Store?",
    "._*",
    ".Spotlight-V100",
    ".Trashes",
    "ehthumbs.db",
    "Thumbs.db",
    "desktop.ini",
    "$RECYCLE.BIN/",
    "System Volume Information/",
    "found.???/",
    "*.sys",

    // --- 5. 常见 IDE 与编辑器临时状态 ---
    ".idea/",
    ".vscode/",
    ".vs/",
    "*.suo",
    "*.ntvs*",
    "*.njsproj",
    "*.sln.docstates",
    "*.user",
    "*.userosscache",
    "*.sublime-workspace",
    ".project",
    ".classpath",
    ".settings/",

    // --- 6. 临时文件与崩溃恢复缓存 ---
    "*.tmp",
    "*.temp",
    "*.swp",
    "*.swo",
    "*~",
    "*.bak",
    "*.crdownload",
    "*.part",
    "*.cache",

    // --- 7. 版本控制内部目录 ---
    ".git/",
    ".svn/",
    ".hg/",

    // --- 8. 虚拟环境与包缓存 ---
    ".venv/",
    "venv/",
    "env/",
    ".env.local",
    ".pytest_cache/",
    ".mypy_cache/",
    ".ruff_cache/",
    ".cargo/",
    ".npm/",
    ".pnpm-store/",
    ".parcel-cache/",
    ".turbo/",
    ".next/",
    ".nuxt/",
    ".cache/",
    ".dart_tool/",
    ".gradle/",

    // --- 9. SQLite 数据库日志与服务运行态私有文件 ---
    "*.sqlite-wal",
    "*.sqlite-shm",
    "*.db-wal",
    "*.db-shm",
    "*.db-journal",
    "*.sqlite-journal",
    "daemon.port",
    "daemon_info.json",
    "window_state.json",
];

/// 工业级统一 Ignore 规则匹配引擎
pub struct GlobalIgnoreEngine {
    gitignore: Gitignore,
}

static GLOBAL_ENGINE: OnceLock<GlobalIgnoreEngine> = OnceLock::new();

impl GlobalIgnoreEngine {
    /// 获取全局单例过滤引擎
    pub fn global() -> &'static GlobalIgnoreEngine {
        GLOBAL_ENGINE.get_or_init(|| {
            Self::new_with_defaults(Path::new("."))
        })
    }

    /// 使用内置 GitHub 官方通用 Ignore 预设构建规则集
    pub fn new_with_defaults(root: &Path) -> Self {
        let mut builder = GitignoreBuilder::new(root);
        for line in DEFAULT_GITIGNORE_PRESETS {
            let _ = builder.add_line(None, line);
        }
        let gitignore = builder.build().unwrap_or_else(|_| Gitignore::empty());
        Self { gitignore }
    }

    /// 判断指定路径是否应该被全局规则忽略（支持任意绝对路径与相对路径，安全向上检查所有父级目录）
    pub fn is_ignored<P: AsRef<Path>>(&self, path: P, is_dir: bool) -> bool {
        let p = path.as_ref();

        // 1. 直接匹配完整路径
        let m = self.gitignore.matched(p, is_dir);
        if m.is_ignore() {
            return true;
        }

        // 2. 匹配文件名或直属目录名
        if let Some(file_name) = p.file_name() {
            let m = self.gitignore.matched(file_name, is_dir);
            if m.is_ignore() {
                return true;
            }
        }

        // 3. 向上逐级安全检查所有祖先目录（如祖先是否为 node_modules、target、dist 等）
        let mut curr = p.parent();
        while let Some(parent) = curr {
            if let Some(parent_name) = parent.file_name() {
                let m = self.gitignore.matched(parent_name, true);
                if m.is_ignore() {
                    return true;
                }
            }
            let m = self.gitignore.matched(parent, true);
            if m.is_ignore() {
                return true;
            }
            curr = parent.parent();
        }

        false
    }

    /// 静态便捷调用：判断路径是否命中通用 Ignore 规则
    pub fn is_ignored_path<P: AsRef<Path>>(path: P) -> bool {
        let p = path.as_ref();
        let is_dir = p.is_dir();
        // 1. 先匹配标准 Gitignore 规则树
        if Self::global().is_ignored(p, is_dir) {
            return true;
        }

        // 2. 检查文件名本身
        if let Some(file_name) = p.file_name().and_then(|n| n.to_str()) {
            let m = Self::global().gitignore.matched(file_name, is_dir);
            if m.is_ignore() {
                return true;
            }
        }

        false
    }

    /// 轻量文件内容探针：只读取文件前 1024 字节，利用 content_inspector 瞬间判定是否为二进制内容
    pub fn is_binary_file(path: &Path) -> bool {
        use std::io::Read;
        let Ok(mut f) = std::fs::File::open(path) else {
            return false;
        };
        let mut buf = [0u8; 1024];
        let Ok(n) = f.read(&mut buf) else {
            return false;
        };
        if n == 0 {
            return false;
        }
        inspect(&buf[..n]) == ContentType::BINARY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_industrial_ignore_engine() {
        let engine = GlobalIgnoreEngine::global();

        // 常见日志测试
        assert!(engine.is_ignored(Path::new("app.log"), false));
        assert!(engine.is_ignored(Path::new("logs/daemon.log"), false));
        assert!(engine.is_ignored(Path::new("dumpstack.log.tmp"), false));

        // 常见构建锁与包依赖
        assert!(engine.is_ignored(Path::new("package-lock.json"), false));
        assert!(engine.is_ignored(Path::new("Cargo.lock"), false));
        assert!(engine.is_ignored(Path::new("yarn.lock"), false));

        // 常见构建目录与临时文件
        assert!(engine.is_ignored(Path::new("node_modules/express/index.js"), false));
        assert!(engine.is_ignored(Path::new("target/debug/build.rs"), false));
        assert!(engine.is_ignored(Path::new("test.tmp"), false));
        assert!(engine.is_ignored(Path::new(".DS_Store"), false));
        assert!(engine.is_ignored(Path::new("Thumbs.db"), false));
        assert!(engine.is_ignored(Path::new("types.d.ts"), false));
        assert!(engine.is_ignored(Path::new("bundle.min.js"), false));
        assert!(engine.is_ignored(Path::new("bundle.js.map"), false));

        // 正常文档不应被忽略
        assert!(!engine.is_ignored(Path::new("README.md"), false));
        assert!(!engine.is_ignored(Path::new("docs/architecture.docx"), false));
        assert!(!engine.is_ignored(Path::new("contract.pdf"), false));
        assert!(!engine.is_ignored(Path::new("src/main.rs"), false));

        // 任意外部绝对路径（不同驱动器或临时目录）不应崩溃，且应精准匹配
        let abs_log = std::path::PathBuf::from(r"C:\Work\Project\logs\app.log");
        let abs_nm = std::path::PathBuf::from(r"D:\Apps\web\node_modules\lodash\index.js");
        let abs_doc = std::path::PathBuf::from(r"E:\Documents\report.pdf");
        assert!(engine.is_ignored(&abs_log, false));
        assert!(engine.is_ignored(&abs_nm, false));
        assert!(!engine.is_ignored(&abs_doc, false));
    }
}
