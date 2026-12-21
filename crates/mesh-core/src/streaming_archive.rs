use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use tracing::{debug, warn};
use walkdir::WalkDir;

/// 待流式传输目录的元数据概览
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderStreamMeta {
    pub folder_name: String,
    pub total_files: usize,
    pub total_dirs: usize,
    pub uncompressed_bytes: u64,
}

/// 快速扫描待打包目录的元数据（毫秒级，仅读取元数据，不载入文件内容）
pub fn scan_folder_for_stream(root_path: &Path) -> Result<FolderStreamMeta> {
    if !root_path.exists() {
        return Err(anyhow!("源目录不存在: {:?}", root_path));
    }
    if !root_path.is_dir() {
        return Err(anyhow!("指定路径不是有效文件夹: {:?}", root_path));
    }

    let folder_name = root_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "folder".to_string());

    let mut total_files = 0;
    let mut total_dirs = 0;
    let mut uncompressed_bytes = 0u64;

    for entry in WalkDir::new(root_path).into_iter().filter_map(|e| e.ok()) {
        let p = entry.path();
        if let Some(file_name) = p.file_name().and_then(|n| n.to_str()) {
            // 跳过系统隐藏保护文件和回收站
            if file_name.starts_with('$')
                || file_name == "System Volume Information"
                || file_name == "desktop.ini"
                || file_name == "Thumbs.db"
            {
                continue;
            }
        }

        if entry.file_type().is_file() {
            total_files += 1;
            if let Ok(meta) = entry.metadata() {
                uncompressed_bytes += meta.len();
            }
        } else if entry.file_type().is_dir() && p != root_path {
            total_dirs += 1;
        }
    }

    Ok(FolderStreamMeta {
        folder_name,
        total_files,
        total_dirs,
        uncompressed_bytes,
    })
}

/// 将物理目录流式打包并进行 Zstd 高速轻量压缩（Level 1），边读边输出至目标 Writer
/// 整个过程零物理临时文件产生，内存严格受控
pub fn pack_folder_to_stream<W, F>(
    root_path: &Path,
    writer: W,
    on_progress: Option<F>,
) -> Result<u64>
where
    W: Write,
    F: Fn(usize, u64),
{
    // 使用 Zstd Level 1：压缩吞吐率达 400MB/s+，极轻 CPU 开销，跑满局域网线速
    let zstd_encoder = zstd::stream::write::Encoder::new(writer, 1)
        .context("初始化 Zstd 流式编码器失败")?;
    let mut tar_builder = tar::Builder::new(zstd_encoder);

    let mut files_processed = 0usize;
    let mut bytes_processed = 0u64;

    for entry in WalkDir::new(root_path).into_iter().filter_map(|e| e.ok()) {
        let p = entry.path();
        if p == root_path {
            continue;
        }

        let rel_path = match p.strip_prefix(root_path) {
            Ok(rel) => rel,
            Err(_) => continue,
        };

        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name.starts_with('$') || name == "System Volume Information" || name == "desktop.ini" {
                continue;
            }
        }

        let file_type = entry.file_type();
        if file_type.is_dir() {
            let _ = tar_builder.append_dir(rel_path, p);
        } else if file_type.is_file() {
            let mut file = match File::open(p) {
                Ok(f) => f,
                Err(e) => {
                    warn!("跳过无法打开的文件 {:?}: {}", p, e);
                    continue;
                }
            };

            let file_size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if let Err(e) = tar_builder.append_file(rel_path, &mut file) {
                warn!("打包文件 {:?} 失败: {}", rel_path, e);
                continue;
            }

            files_processed += 1;
            bytes_processed += file_size;
            if let Some(ref cb) = on_progress {
                cb(files_processed, bytes_processed);
            }
        } else if file_type.is_symlink() {
            // 支持打包符号链接
            let _ = tar_builder.append_path_with_name(p, rel_path);
        }
    }

    // 完成 Tar 封装并刷新 Zstd 编码尾部
    let zstd_encoder = tar_builder.into_inner().context("完成 Tar 归档封装失败")?;
    let _ = zstd_encoder.finish().context("完成 Zstd 流式压缩失败")?;

    Ok(bytes_processed)
}

/// 将接收到的 Zstd + Tar 压缩字节流边解压边直接还原到目标物理目录
/// 全程零物理压缩包落地，遇到符号链接提供优雅的跨平台兼容降级
pub fn unpack_stream_to_folder<R, F>(
    reader: R,
    dest_dir: &Path,
    on_progress: Option<F>,
) -> Result<(usize, u64)>
where
    R: Read,
    F: Fn(usize, u64),
{
    std::fs::create_dir_all(dest_dir)
        .with_context(|| format!("创建目标目录失败: {:?}", dest_dir))?;

    let zstd_decoder = zstd::stream::read::Decoder::new(reader)
        .context("初始化 Zstd 流式解码器失败")?;
    let mut archive = tar::Archive::new(zstd_decoder);

    let mut files_unpacked = 0usize;
    let mut bytes_unpacked = 0u64;

    for entry_res in archive.entries().context("读取 Tar 归档项失败")? {
        let mut entry = match entry_res {
            Ok(e) => e,
            Err(err) => {
                warn!("解析归档单项错误: {}", err);
                continue;
            }
        };

        let path = entry.path().context("解析项相对路径失败")?.into_owned();

        // 安全防护：彻底防范 Zip/Tar Slip 越界逃逸攻击（拒绝 .. 和绝对路径）
        if path.is_absolute() || path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            warn!("拦截潜在越权解包路径: {:?}", path);
            continue;
        }

        let target_filepath = dest_dir.join(&path);

        if let Some(parent) = target_filepath.parent() {
            if !parent.exists() {
                let _ = std::fs::create_dir_all(parent);
            }
        }

        let entry_type = entry.header().entry_type();
        if entry_type.is_dir() {
            let _ = std::fs::create_dir_all(&target_filepath);
        } else if entry_type.is_file() {
            match entry.unpack(&target_filepath) {
                Ok(_) => {
                    files_unpacked += 1;
                    let file_size = entry.header().size().unwrap_or(0);
                    bytes_unpacked += file_size;
                    if let Some(ref cb) = on_progress {
                        cb(files_unpacked, bytes_unpacked);
                    }
                }
                Err(e) => {
                    warn!("解压文件 {:?} 失败: {}", target_filepath, e);
                }
            }
        } else if entry_type.is_symlink() {
            // 针对 Windows 平台下符号链接可能因为权限不足抛出异常的问题做容错降级
            if let Err(e) = entry.unpack(&target_filepath) {
                debug!("创建符号链接 {:?} 失败(可能由于无管理员提权)，尝试优雅跳过: {}", target_filepath, e);
            }
        }
    }

    Ok((files_unpacked, bytes_unpacked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_streaming_pack_and_unpack_in_memory() {
        let temp_base = std::env::temp_dir().join(format!("lanmesh_test_{}", uuid::Uuid::new_v4()));
        let src_dir = temp_base.join("source_folder");
        let sub_dir = src_dir.join("sub_node_modules").join("core");
        std::fs::create_dir_all(&sub_dir).unwrap();

        std::fs::write(src_dir.join("package.json"), b"{\"name\": \"test\"}").unwrap();
        std::fs::write(sub_dir.join("index.js"), b"console.log('hello streaming');").unwrap();

        let meta = scan_folder_for_stream(&src_dir).unwrap();
        assert_eq!(meta.total_files, 2);

        // 1. Pack to memory buffer
        let mut buffer = Vec::new();
        let packed_bytes = pack_folder_to_stream(&src_dir, &mut buffer, None::<fn(usize, u64)>).unwrap();
        assert!(packed_bytes > 0);
        assert!(!buffer.is_empty());

        // 2. Unpack directly to dest_dir
        let dest_dir = temp_base.join("dest_folder");
        let (unpacked_files, unpacked_bytes) = unpack_stream_to_folder(
            &buffer[..],
            &dest_dir,
            None::<fn(usize, u64)>,
        ).unwrap();

        assert_eq!(unpacked_files, 2);
        assert_eq!(unpacked_bytes, packed_bytes);
        assert!(dest_dir.join("package.json").exists());
        assert!(dest_dir.join("sub_node_modules/core/index.js").exists());

        let _ = std::fs::remove_dir_all(&temp_base);
    }
}
