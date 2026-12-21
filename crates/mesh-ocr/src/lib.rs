//! # mesh-ocr
//!
//! LanMesh 高精度离线 OCR 模块，基于 PaddleOCR Server 级模型与 ONNX Runtime。
//! 供截图工具 (`mesh-screenshot`)、分布式文档分析 (`mesh-compute`) 及 API 服务共同使用。

pub mod det;
pub mod engine;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

pub use engine::{
    get_global_engine, init_global_engine, is_engine_ready, recognize_file, recognize_image,
    PaddleOcrEngine,
};

#[derive(Error, Debug)]
pub enum OcrError {
    #[error("Image error: {0}")]
    ImageError(#[from] image::ImageError),

    #[error("Model load error: {0}")]
    ModelError(String),

    #[error("Inference error: {0}")]
    InferenceError(String),

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("Engine not initialized: models need to be downloaded or initialized")]
    NotInitialized,
}

pub type Result<T> = std::result::Result<T, OcrError>;

/// 2D 坐标点
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f32,
    pub y: f32,
}

impl Point2D {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// 识别文本块的外包围四边形（4个点：左上、右上、右下、左下）
pub type Polygon4 = [Point2D; 4];

/// 单个识别文本块
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrTextBlock {
    /// 识别出的文本内容
    pub text: String,
    /// 置信度 (0.0 ~ 1.0)
    pub confidence: f32,
    /// 文本在图像中的定位四边形坐标
    pub box_points: Polygon4,
}

/// OCR 识别完整结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OcrResult {
    /// 自然合并后的全文内容（带换行）
    pub full_text: String,
    /// 各行/各块详细信息与坐标位置
    pub blocks: Vec<OcrTextBlock>,
    /// 推理总耗时（毫秒）
    pub elapsed_ms: u64,
}

/// 模型路径配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrModelConfig {
    /// 文本检测模型 (DBNet Server)
    pub det_model_path: PathBuf,
    /// 文本分类纠偏模型 (Cls, 可选)
    pub cls_model_path: Option<PathBuf>,
    /// 文本识别大模型 (CRNN/SVTR Rec Server)
    pub rec_model_path: PathBuf,
    /// 字典文件 (ppocr_keys_v1.txt)
    pub keys_path: PathBuf,
    /// 线程数 (CPU 推理)
    pub num_threads: usize,
}

impl Default for OcrModelConfig {
    fn default() -> Self {
        // 自适应嗅探可能的模型目录（覆盖工程根目录、target编译输出目录、AppData及发布安装目录）
        let mut candidate_dirs: Vec<PathBuf> = Vec::new();

        // 1. 显式环境变量覆盖
        if let Ok(env_path) = std::env::var("MESH_OCR_DIR") {
            candidate_dirs.push(PathBuf::from(env_path));
        }
        if let Ok(env_path) = std::env::var("LANMESH_MODELS_DIR") {
            candidate_dirs.push(PathBuf::from(env_path).join("ocr"));
        }

        // 2. 当前工作目录及其逐级父目录探测 (例如从 target/debug 或 apps/tauri 向上寻找 models/ocr)
        if let Ok(cwd) = std::env::current_dir() {
            let mut curr: Option<&Path> = Some(&cwd);
            while let Some(dir) = curr {
                candidate_dirs.push(dir.join("models").join("ocr"));
                curr = dir.parent();
            }
        }

        // 3. 当前可执行文件所在目录及其逐级父目录探测
        if let Ok(exe_path) = std::env::current_exe() {
            let mut curr = exe_path.parent();
            while let Some(dir) = curr {
                candidate_dirs.push(dir.join("models").join("ocr"));
                curr = dir.parent();
            }
        }

        // 4. 用户及系统持久化数据目录 (AppData / ~/.lanmesh)
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            candidate_dirs.push(PathBuf::from(local_app_data).join("LanMesh").join("models").join("ocr"));
        }
        if let Ok(home) = std::env::var("USERPROFILE") {
            candidate_dirs.push(PathBuf::from(home).join(".lanmesh").join("models").join("ocr"));
        }
        if let Ok(home) = std::env::var("HOME") {
            candidate_dirs.push(PathBuf::from(home).join(".lanmesh").join("models").join("ocr"));
        }

        // 5. 常见固定相对路径兜底
        candidate_dirs.push(PathBuf::from("models").join("ocr"));
        candidate_dirs.push(PathBuf::from("..").join("models").join("ocr"));
        candidate_dirs.push(PathBuf::from("../..").join("models").join("ocr"));

        let base = candidate_dirs
            .iter()
            .find(|dir| dir.join("ch_PP-OCRv4_det_mobile.onnx").exists())
            .cloned()
            .unwrap_or_else(|| PathBuf::from("models").join("ocr"));

        tracing::info!("[mesh-ocr] Selected models directory: {:?}", base);

        // 统一采用高效轻量的 Mobile 蒸馏模型（推理仅 ~200ms，体积仅 ~16MB）
        Self {
            det_model_path: base.join("ch_PP-OCRv4_det_mobile.onnx"),
            cls_model_path: Some(base.join("ch_ppocr_mobile_v2.0_cls.onnx")),
            rec_model_path: base.join("ch_PP-OCRv4_rec_mobile.onnx"),
            keys_path: base.join("ppocr_keys_v1.txt"),
            num_threads: 4,
        }
    }
}

impl OcrModelConfig {
    /// 检查所需的核心模型文件是否存在
    pub fn models_exist(&self) -> bool {
        self.det_model_path.exists() && self.rec_model_path.exists() && self.keys_path.exists()
    }
}

/// 通用 OCR 引擎抽象接口
pub trait OcrEngine: Send + Sync {
    /// 识别内存图像
    fn recognize(&self, img: &image::DynamicImage) -> Result<OcrResult>;

    /// 识别图片文件
    fn recognize_file<P: AsRef<Path>>(&self, path: P) -> Result<OcrResult> {
        let img = image::open(path)?;
        self.recognize(&img)
    }
}

impl OcrEngine for PaddleOcrEngine {
    fn recognize(&self, img: &image::DynamicImage) -> Result<OcrResult> {
        self.recognize(img)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config_models_found() {
        let cfg = OcrModelConfig::default();
        println!("Resolved det model: {:?}", cfg.det_model_path);
        println!("Resolved rec model: {:?}", cfg.rec_model_path);
        println!("Resolved keys: {:?}", cfg.keys_path);
        assert!(cfg.models_exist(), "Default OCR models should be found!");
    }
}

