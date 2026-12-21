use crate::det::{detect_text_regions, DetectedRegion};
use crate::{OcrError, OcrModelConfig, OcrResult, OcrTextBlock, Point2D, Result};
use image::DynamicImage;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Instant;
use tracing::info;

/// 官方标准的 PaddleOCR 识别高度（固定为 48 像素，杜绝被动态 -1 误算成 1 像素）
const REC_HEIGHT: u32 = 48;

static ORT_ENVIRONMENT: OnceLock<Arc<Environment>> = OnceLock::new();

pub fn get_shared_ort_environment() -> Result<Arc<Environment>> {
    if let Some(env) = ORT_ENVIRONMENT.get() {
        return Ok(Arc::clone(env));
    }
    let env = Arc::new(ort::init().build().map_err(|e| OcrError::ModelError(e.to_string()))?);
    let _ = ORT_ENVIRONMENT.set(Arc::clone(&env));
    Ok(env)
}

fn get_environment() -> Result<Arc<Environment>> {
    get_shared_ort_environment()
}

/// 高精度 PaddleOCR 离线引擎 (纯原生 ONNX Runtime)
pub struct PaddleOcrEngine {
    det_session: Mutex<Session>,
    rec_session: Mutex<Session>,
    keys: Vec<String>,
}

impl PaddleOcrEngine {
    /// 从模型配置加载模型
    pub fn new(config: &OcrModelConfig) -> Result<Self> {
        info!(
            "[mesh-ocr] Loading models: det={:?}, rec={:?}, keys={:?}",
            config.det_model_path, config.rec_model_path, config.keys_path
        );

        if !config.det_model_path.exists() {
            return Err(OcrError::ModelError(format!(
                "Detection model not found: {:?}",
                config.det_model_path
            )));
        }
        if !config.rec_model_path.exists() {
            return Err(OcrError::ModelError(format!(
                "Recognition model not found: {:?}",
                config.rec_model_path
            )));
        }
        if !config.keys_path.exists() {
            return Err(OcrError::ModelError(format!(
                "Keys dictionary not found: {:?}",
                config.keys_path
            )));
        }

        let keys_str = fs::read_to_string(&config.keys_path)?;
        let keys: Vec<String> = keys_str.lines().map(|s| s.to_string()).collect();

        let env = get_environment()?;

        let det_session = Session::builder(&env)
            .map_err(|e| OcrError::ModelError(e.to_string()))?
            .commit_from_file(&config.det_model_path)
            .map_err(|e| OcrError::ModelError(e.to_string()))?;

        let rec_session = Session::builder(&env)
            .map_err(|e| OcrError::ModelError(e.to_string()))?
            .commit_from_file(&config.rec_model_path)
            .map_err(|e| OcrError::ModelError(e.to_string()))?;

        info!(
            "[mesh-ocr] Native PaddleOCR v4 Mobile Engine successfully loaded (Keys count: {})",
            keys.len()
        );

        Ok(Self {
            det_session: Mutex::new(det_session),
            rec_session: Mutex::new(rec_session),
            keys,
        })
    }

    /// 执行图像文字检测、识别与排版合并
    pub fn recognize(&self, img: &DynamicImage) -> Result<OcrResult> {
        let start = Instant::now();

        // 1. 文本区域检测 (DBNet)
        let regions: Vec<DetectedRegion> = {
            let mut det_sess = self
                .det_session
                .lock()
                .map_err(|e| OcrError::InferenceError(e.to_string()))?;
            detect_text_regions(&mut det_sess, img)?
        };

        info!("[mesh-ocr] Detected {} text regions", regions.len());

        let mut blocks = Vec::with_capacity(regions.len());

        if regions.is_empty() {
            // 如果未检出独立区域，尝试整图识别兜底
            if let Some(block) = self.recognize_crop(img, 0, 0, img.width(), img.height())? {
                blocks.push(block);
            }
        } else {
            // 依次裁剪识别各文本行
            for r in &regions {
                let min_x = r.bbox.iter().map(|p| p.x).fold(f32::INFINITY, f32::min).max(0.0) as u32;
                let max_x = r.bbox.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max).min(img.width() as f32) as u32;
                let min_y = r.bbox.iter().map(|p| p.y).fold(f32::INFINITY, f32::min).max(0.0) as u32;
                let max_y = r.bbox.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max).min(img.height() as f32) as u32;

                let w = max_x.saturating_sub(min_x);
                let h = max_y.saturating_sub(min_y);

                if w < 4 || h < 4 {
                    continue;
                }

                if let Some(mut block) = self.recognize_crop(img, min_x, min_y, w, h)? {
                    block.box_points = r.bbox;
                    blocks.push(block);
                }
            }
        }

        // 自然段落拼接与排版
        let full_text = merge_text_blocks(&blocks);
        let elapsed_ms = start.elapsed().as_millis() as u64;

        info!(
            "[mesh-ocr] Recognized {} blocks ({} chars) in {} ms",
            blocks.len(),
            full_text.chars().count(),
            elapsed_ms
        );

        Ok(OcrResult {
            full_text,
            blocks,
            elapsed_ms,
        })
    }

    /// 针对特定矩形切片执行高精度 Rec 模型推理与 CTC 解码
    fn recognize_crop(
        &self,
        img: &DynamicImage,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
    ) -> Result<Option<OcrTextBlock>> {
        let crop = img.crop_imm(x, y, w, h);
        let target_h = REC_HEIGHT;
        let ratio = crop.width() as f32 / crop.height().max(1) as f32;
        let target_w = (target_h as f32 * ratio).round().max(4.0) as u32;

        let resized = crop.resize_exact(target_w, target_h, image::imageops::FilterType::Triangle);
        let rgb = resized.to_rgb8();

        // 构造 NCHW 归一化输入: (val / 255.0 - 0.5) / 0.5
        let mut data = Vec::with_capacity((3 * target_h * target_w) as usize);
        for c in 0..3 {
            for py in 0..target_h {
                for px in 0..target_w {
                    let pixel = rgb.get_pixel(px, py);
                    let val = pixel[c] as f32 / 255.0;
                    data.push((val - 0.5) / 0.5);
                }
            }
        }

        let input_tensor = Tensor::from_array((
            [1i64, 3, target_h as i64, target_w as i64],
            data,
        ))
        .map_err(|e| OcrError::InferenceError(e.to_string()))?;

        let mut session = self.rec_session.lock().map_err(|e| OcrError::InferenceError(e.to_string()))?;
        let output_name = session.outputs()[0].name().to_string();

        let outputs = session
            .run(ort::inputs!["x" => input_tensor])
            .map_err(|e| OcrError::InferenceError(e.to_string()))?;

        let (shape, slice) = outputs[output_name.as_str()]
            .try_extract_tensor::<f32>()
            .map_err(|e| OcrError::InferenceError(e.to_string()))?;

        let timesteps = shape[1] as usize;
        let num_classes = shape[2] as usize;

        // CTC 贪心解码
        let mut text = String::new();
        let mut prev_idx = 0usize;
        let mut total_score = 0.0f32;
        let mut char_count = 0usize;

        for t in 0..timesteps {
            let base = t * num_classes;
            let mut max_idx = 0usize;
            let mut max_val = f32::MIN;
            for c in 0..num_classes {
                let val = slice[base + c];
                if val > max_val {
                    max_val = val;
                    max_idx = c;
                }
            }

            if max_idx != 0 && max_idx != prev_idx {
                if max_idx - 1 < self.keys.len() {
                    text.push_str(&self.keys[max_idx - 1]);
                    total_score += max_val;
                    char_count += 1;
                }
            }
            prev_idx = max_idx;
        }

        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }

        let confidence = if char_count > 0 {
            total_score / char_count as f32
        } else {
            0.0
        };

        let p0 = Point2D::new(x as f32, y as f32);
        let p1 = Point2D::new((x + w) as f32, y as f32);
        let p2 = Point2D::new((x + w) as f32, (y + h) as f32);
        let p3 = Point2D::new(x as f32, (y + h) as f32);

        Ok(Some(OcrTextBlock {
            text: text.to_string(),
            confidence,
            box_points: [p0, p1, p2, p3],
        }))
    }
}

/// 智能文本合并：将识别出的独立词块按照垂直行距合并为符合人类阅读习惯的自然段落
fn merge_text_blocks(blocks: &[OcrTextBlock]) -> String {
    if blocks.is_empty() {
        return String::new();
    }

    let mut result = String::new();
    let mut prev_bottom: Option<f32> = None;
    let mut prev_height: f32 = 20.0;

    for (i, block) in blocks.iter().enumerate() {
        let current_top = block.box_points[0].y;
        let current_height = (block.box_points[2].y - block.box_points[0].y).abs();

        if i > 0 {
            if let Some(p_bottom) = prev_bottom {
                let vertical_gap = current_top - p_bottom;
                // 如果当前行与上一行的垂直间距超过行高的 0.7 倍，视为换行/新段落
                if vertical_gap > prev_height * 0.7 {
                    result.push('\n');
                } else {
                    let last_char = result.chars().last().unwrap_or(' ');
                    let first_char = block.text.chars().next().unwrap_or(' ');
                    if is_latin_or_digit(last_char) && is_latin_or_digit(first_char) {
                        result.push(' ');
                    }
                }
            }
        }

        result.push_str(&block.text);
        prev_bottom = Some(block.box_points[2].y);
        prev_height = current_height.max(10.0);
    }

    result
}

fn is_latin_or_digit(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

// -----------------------------------------------------------------------------
// 全局单例与懒加载管理
// -----------------------------------------------------------------------------

static GLOBAL_ENGINE: OnceLock<RwLock<Option<Arc<PaddleOcrEngine>>>> = OnceLock::new();

fn get_storage() -> &'static RwLock<Option<Arc<PaddleOcrEngine>>> {
    GLOBAL_ENGINE.get_or_init(|| RwLock::new(None))
}

/// 显式初始化全局 OCR 引擎
pub fn init_global_engine(config: &OcrModelConfig) -> Result<()> {
    let engine = Arc::new(PaddleOcrEngine::new(config)?);
    let mut lock = get_storage()
        .write()
        .map_err(|e| OcrError::ModelError(format!("Lock poison: {}", e)))?;
    *lock = Some(engine);
    Ok(())
}

/// 检查全局引擎是否已准备就绪
pub fn is_engine_ready() -> bool {
    if let Ok(lock) = get_storage().read() {
        lock.is_some()
    } else {
        false
    }
}

/// 尝试获取全局引擎句柄（若未初始化，尝试按默认配置自动加载）
pub fn get_global_engine() -> Result<Arc<PaddleOcrEngine>> {
    {
        let lock = get_storage()
            .read()
            .map_err(|e| OcrError::ModelError(format!("Lock poison: {}", e)))?;
        if let Some(engine) = lock.as_ref() {
            return Ok(Arc::clone(engine));
        }
    }

    let default_cfg = OcrModelConfig::default();
    if default_cfg.models_exist() {
        info!("[mesh-ocr] Auto initializing global OCR engine with default config...");
        let engine = Arc::new(PaddleOcrEngine::new(&default_cfg)?);
        let mut lock = get_storage()
            .write()
            .map_err(|e| OcrError::ModelError(format!("Lock poison: {}", e)))?;
        *lock = Some(Arc::clone(&engine));
        return Ok(engine);
    }

    Err(OcrError::NotInitialized)
}

/// 对内存图片执行全局快速识别
pub fn recognize_image(img: &DynamicImage) -> Result<OcrResult> {
    let engine = get_global_engine()?;
    engine.recognize(img)
}

/// 对图片文件路径执行全局快速识别
pub fn recognize_file<P: AsRef<Path>>(path: P) -> Result<OcrResult> {
    let img = image::open(path)?;
    recognize_image(&img)
}
