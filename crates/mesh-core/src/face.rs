use anyhow::{anyhow, Context, Result};
use image::{DynamicImage, GenericImageView, RgbImage};
use ndarray::Array4;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

static FACE_ORT_ENV: OnceLock<Arc<Environment>> = OnceLock::new();

/// 注入进程级共享的 ONNX Runtime Environment（与 mesh-ocr 共用，避免重复初始化报错）
pub fn set_shared_ort_environment(env: Arc<Environment>) {
    let _ = FACE_ORT_ENV.set(env);
}

const ARCFACE_DST: [[f32; 2]; 5] = [
    [38.2946, 51.6963], // Left eye
    [73.5318, 51.5014], // Right eye
    [56.0252, 71.7366], // Nose
    [41.5493, 92.3655], // Left mouth
    [70.7299, 92.2041], // Right mouth
];

#[derive(Debug, Clone)]
pub struct FaceDetection {
    pub bbox: [f32; 4], // [x1, y1, x2, y2]
    pub score: f32,
    pub kps: [[f32; 2]; 5],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceFeature {
    pub bbox: Vec<i32>,
    pub age: i32,
    pub gender: String,
    pub score: f32,
    pub embedding: Vec<f32>,
}

/// 按需懒加载本地离线人脸识别引擎（未注册重点人物时永不初始化，零内存占用）
pub struct FaceEngine {
    det_session: Session,
    rec_session: Session,
    ga_session: Option<Session>,
}

impl FaceEngine {
    /// 查找 SCRFD + ArcFace 模型并使用内置静态 ONNX Runtime 初始化本地人脸引擎（与 mesh-ocr 共用同一运行时，无需外部 DLL）
    pub fn try_init() -> Result<Self> {
        let models_dir = find_models_dir()
            .ok_or_else(|| anyhow!("未找到人脸模型目录 models/face（需包含 det_10g.onnx 与 w600k_r50.onnx）"))?;

        tracing::info!("[FaceEngine] Found Face models directory at: {:?}", models_dir);

        let env = if let Some(existing) = FACE_ORT_ENV.get() {
            Arc::clone(existing)
        } else {
            let built = ort::init()
                .build()
                .map_err(|e| anyhow!("初始化内置 ONNX Runtime 失败: {}", e))?;
            let arc = Arc::new(built);
            let _ = FACE_ORT_ENV.set(Arc::clone(&arc));
            arc
        };

        let det_path = models_dir.join("det_10g.onnx");
        let rec_path = models_dir.join("w600k_r50.onnx");
        let ga_path = models_dir.join("genderage.onnx");

        if !det_path.exists() {
            return Err(anyhow!("缺少人脸检测模型 det_10g.onnx: {:?}", det_path));
        }
        if !rec_path.exists() {
            return Err(anyhow!("缺少人脸特征模型 w600k_r50.onnx: {:?}", rec_path));
        }

        let det_session = Session::builder(&env)
            .context("Failed creating det SessionBuilder")?
            .commit_from_file(&det_path)
            .context("Failed loading det_10g.onnx")?;

        let rec_session = Session::builder(&env)
            .context("Failed creating rec SessionBuilder")?
            .commit_from_file(&rec_path)
            .context("Failed loading w600k_r50.onnx")?;

        let ga_session = if ga_path.exists() {
            Session::builder(&env)
                .ok()
                .and_then(|mut b| b.commit_from_file(&ga_path).ok())
        } else {
            None
        };

        tracing::info!("[FaceEngine] Native Rust FaceEngine initialized successfully!");
        Ok(Self {
            det_session,
            rec_session,
            ga_session,
        })
    }

    /// SCRFD (det_10g.onnx) 人脸框与 5 点关键点检测
    pub fn detect(&mut self, img: &DynamicImage, det_thresh: f32) -> Result<Vec<FaceDetection>> {
        let (orig_w, orig_h) = img.dimensions();
        if orig_w == 0 || orig_h == 0 {
            return Ok(Vec::new());
        }

        let im_ratio = orig_h as f32 / orig_w as f32;
        let (new_w, new_h) = if im_ratio > 1.0 {
            let h = 640;
            let w = ((h as f32 / im_ratio).round() as u32).clamp(1, 640);
            (w, h)
        } else {
            let w = 640;
            let h = ((w as f32 * im_ratio).round() as u32).clamp(1, 640);
            (w, h)
        };

        let det_scale = new_h as f32 / orig_h as f32;
        let resized = img.resize_exact(new_w, new_h, image::imageops::FilterType::Triangle);
        let rgb_resized = resized.to_rgb8();

        let mut input_arr = Array4::<f32>::zeros((1, 3, 640, 640));
        for y in 0..new_h {
            for x in 0..new_w {
                let pixel = rgb_resized.get_pixel(x, y);
                input_arr[[0, 0, y as usize, x as usize]] = (pixel[0] as f32 - 127.5) / 128.0;
                input_arr[[0, 1, y as usize, x as usize]] = (pixel[1] as f32 - 127.5) / 128.0;
                input_arr[[0, 2, y as usize, x as usize]] = (pixel[2] as f32 - 127.5) / 128.0;
            }
        }

        let input_val = Tensor::from_array(input_arr)?;
        let outputs = self.det_session.run(ort::inputs!["input.1" => input_val])?;

        let strides = [8, 16, 32];
        let score_names = ["448", "471", "494"];
        let bbox_names = ["451", "474", "497"];
        let kps_names = ["454", "477", "500"];

        let mut candidates = Vec::new();

        for idx in 0..3 {
            let stride = strides[idx];
            let height = 640 / stride;
            let width = 640 / stride;

            let scores_t = outputs[score_names[idx]].try_extract_tensor::<f32>()?;
            let scores = scores_t.1;

            let bboxes_t = outputs[bbox_names[idx]].try_extract_tensor::<f32>()?;
            let bboxes = bboxes_t.1;

            let kps_t = outputs[kps_names[idx]].try_extract_tensor::<f32>()?;
            let kps = kps_t.1;

            let mut anchor_idx = 0;
            for y in 0..height {
                for x in 0..width {
                    for _anchor in 0..2 {
                        let score = scores[anchor_idx];
                        if score >= det_thresh {
                            let ax = x as f32 * stride as f32;
                            let ay = y as f32 * stride as f32;

                            let b_off = anchor_idx * 4;
                            let l = bboxes[b_off] * stride as f32;
                            let t = bboxes[b_off + 1] * stride as f32;
                            let r = bboxes[b_off + 2] * stride as f32;
                            let b = bboxes[b_off + 3] * stride as f32;

                            let x1 = ((ax - l) / det_scale).clamp(0.0, orig_w as f32);
                            let y1 = ((ay - t) / det_scale).clamp(0.0, orig_h as f32);
                            let x2 = ((ax + r) / det_scale).clamp(0.0, orig_w as f32);
                            let y2 = ((ay + b) / det_scale).clamp(0.0, orig_h as f32);

                            let k_off = anchor_idx * 10;
                            let mut landmarks = [[0.0f32; 2]; 5];
                            for p in 0..5 {
                                landmarks[p][0] =
                                    (ax + kps[k_off + p * 2] * stride as f32) / det_scale;
                                landmarks[p][1] =
                                    (ay + kps[k_off + p * 2 + 1] * stride as f32) / det_scale;
                            }

                            candidates.push(FaceDetection {
                                bbox: [x1, y1, x2, y2],
                                score,
                                kps: landmarks,
                            });
                        }
                        anchor_idx += 1;
                    }
                }
            }
        }

        candidates.sort_by(|a, b| b.score.total_cmp(&a.score));

        let mut keep: Vec<FaceDetection> = Vec::new();
        for cand in candidates {
            let mut suppressed = false;
            for existing in &keep {
                if iou(&cand.bbox, &existing.bbox) > 0.4 {
                    suppressed = true;
                    break;
                }
            }
            if !suppressed {
                keep.push(cand);
            }
        }

        Ok(keep)
    }

    /// 2D 相似变换对齐人脸并提取 512 维 L2 归一化 ArcFace 特征向量 (w600k_r50.onnx)
    pub fn extract_embedding(&mut self, img: &DynamicImage, kps: &[[f32; 2]; 5]) -> Result<Vec<f32>> {
        let (a, b, tx, ty) = fit_similarity_transform(kps, &ARCFACE_DST);

        let s2 = a * a + b * b;
        if s2 < 1e-8 {
            return Err(anyhow!("Singular similarity transform"));
        }
        let inv_a = a / s2;
        let inv_b = -b / s2;
        let inv_tx = (-a * tx - b * ty) / s2;
        let inv_ty = (b * tx - a * ty) / s2;

        let rgb_img = img.to_rgb8();
        let (w, h) = (rgb_img.width() as f32, rgb_img.height() as f32);

        let mut input_arr = Array4::<f32>::zeros((1, 3, 112, 112));
        for yd in 0..112 {
            for xd in 0..112 {
                let xs = inv_a * xd as f32 - inv_b * yd as f32 + inv_tx;
                let ys = inv_b * xd as f32 + inv_a * yd as f32 + inv_ty;

                let (r, g, b_val) = sample_bilinear(&rgb_img, xs, ys, w, h);
                input_arr[[0, 0, yd, xd]] = (r - 127.5) / 127.5;
                input_arr[[0, 1, yd, xd]] = (g - 127.5) / 127.5;
                input_arr[[0, 2, yd, xd]] = (b_val - 127.5) / 127.5;
            }
        }

        let input_val = Tensor::from_array(input_arr)?;
        let outputs = self.rec_session.run(ort::inputs!["input.1" => input_val])?;
        let emb_tensor = outputs["683"].try_extract_tensor::<f32>()?;
        let mut emb = emb_tensor.1.to_vec();

        let norm: f32 = emb.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm > 1e-6 {
            for v in &mut emb {
                *v /= norm;
            }
        }
        Ok(emb)
    }

    /// 可选性别与年龄估算 (genderage.onnx)
    pub fn extract_gender_age(&mut self, img: &DynamicImage, bbox: &[f32; 4]) -> (String, i32) {
        let Some(ref mut ga_session) = self.ga_session else {
            return (String::new(), 0);
        };

        let (orig_w, orig_h) = (img.width() as f32, img.height() as f32);
        let bw = (bbox[2] - bbox[0]).max(1.0);
        let bh = (bbox[3] - bbox[1]).max(1.0);
        let cx = (bbox[0] + bbox[2]) * 0.5;
        let cy = (bbox[1] + bbox[3]) * 0.5;
        let scale = (bw.max(bh) * 1.5).max(1.0);

        let x1 = (cx - scale * 0.5).clamp(0.0, (orig_w - 1.0).max(0.0)) as u32;
        let y1 = (cy - scale * 0.5).clamp(0.0, (orig_h - 1.0).max(0.0)) as u32;
        let x2 = (cx + scale * 0.5).clamp(0.0, orig_w) as u32;
        let y2 = (cy + scale * 0.5).clamp(0.0, orig_h) as u32;

        let crop = img.crop_imm(x1, y1, (x2 - x1).max(1), (y2 - y1).max(1));
        let resized = crop.resize_exact(96, 96, image::imageops::FilterType::Triangle);
        let rgb_resized = resized.to_rgb8();

        let mut input_arr = Array4::<f32>::zeros((1, 3, 96, 96));
        for y in 0..96 {
            for x in 0..96 {
                let pixel = rgb_resized.get_pixel(x, y);
                input_arr[[0, 0, y as usize, x as usize]] = (pixel[0] as f32 - 127.5) / 128.0;
                input_arr[[0, 1, y as usize, x as usize]] = (pixel[1] as f32 - 127.5) / 128.0;
                input_arr[[0, 2, y as usize, x as usize]] = (pixel[2] as f32 - 127.5) / 128.0;
            }
        }

        if let Ok(input_val) = Tensor::from_array(input_arr) {
            if let Ok(outputs) = ga_session.run(ort::inputs!["data" => input_val]) {
                if let Ok(ga_tensor) = outputs["fc1"].try_extract_tensor::<f32>() {
                    let ga = ga_tensor.1;
                    let gender = if ga[0] > ga[1] {
                        "F".to_string()
                    } else {
                        "M".to_string()
                    };
                    let age = (ga[2] * 100.0).round().max(0.0) as i32;
                    return (gender, age);
                }
            }
        }
        (String::new(), 0)
    }

    /// 端到端提取单张图片（或故事板）中全部人脸的归一化 512 维特征
    pub fn process_image(&mut self, img: &DynamicImage) -> Result<Vec<FaceFeature>> {
        let detections = self.detect(img, 0.5)?;
        let mut results = Vec::new();

        for det in detections {
            let (gender, age) = self.extract_gender_age(img, &det.bbox);
            let embedding = self.extract_embedding(img, &det.kps)?;
            let bbox_i32 = vec![
                det.bbox[0].round() as i32,
                det.bbox[1].round() as i32,
                det.bbox[2].round() as i32,
                det.bbox[3].round() as i32,
            ];
            results.push(FaceFeature {
                bbox: bbox_i32,
                age,
                gender,
                score: det.score,
                embedding,
            });
        }
        Ok(results)
    }

    /// 直接从磁盘图片路径提取人脸特征
    pub fn process_image_file(&mut self, path: &std::path::Path) -> Result<Vec<FaceFeature>> {
        let img = image::open(path).context("无法解码图片")?;
        self.process_image(&img)
    }

    /// 直接从磁盘图片路径匹配已注册重点人物姓名
    pub fn match_registered_names_in_file(
        &mut self,
        path: &std::path::Path,
        registered: &[(String, Vec<f32>)],
        threshold: f32,
    ) -> Vec<String> {
        let Ok(img) = image::open(path) else {
            return Vec::new();
        };
        self.match_registered_names(&img, registered, threshold)
    }

    /// 在给定图片中匹配已注册的重点人物列表（余弦相似度 >= threshold）
    pub fn match_registered_names(
        &mut self,
        img: &DynamicImage,
        registered: &[(String, Vec<f32>)],
        threshold: f32,
    ) -> Vec<String> {
        if registered.is_empty() {
            return Vec::new();
        }
        let Ok(features) = self.process_image(img) else {
            return Vec::new();
        };
        let mut matched = Vec::new();
        for rf in features {
            let mut best_name: Option<&str> = None;
            let mut best_sim: f32 = threshold;
            for (name, ref_emb) in registered {
                if rf.embedding.len() == ref_emb.len() && !ref_emb.is_empty() {
                    let sim: f32 = rf
                        .embedding
                        .iter()
                        .zip(ref_emb.iter())
                        .map(|(a, b)| a * b)
                        .sum();
                    if sim >= best_sim {
                        best_sim = sim;
                        best_name = Some(name.as_str());
                    }
                }
            }
            if let Some(name) = best_name {
                if !matched.iter().any(|m| m == name) {
                    matched.push(name.to_string());
                }
            }
        }
        matched
    }

    /// 从内存图片字节中检测全部人脸并生成带留白的裁剪头像 JPEG（按人脸面积从大到小排序）
    pub fn detect_faces_with_crops_from_bytes(&mut self, img_bytes: &[u8]) -> Result<Vec<DetectedFaceCrop>> {
        let img = image::load_from_memory(img_bytes).context("无法解析上传的图片格式")?;
        let (orig_w, orig_h) = img.dimensions();
        let mut features = self.process_image(&img)?;

        // 按人脸框面积降序排列，主人物排最前面
        features.sort_by(|a, b| {
            let area_a = ((a.bbox[2] - a.bbox[0]).max(1) as i64) * ((a.bbox[3] - a.bbox[1]).max(1) as i64);
            let area_b = ((b.bbox[2] - b.bbox[0]).max(1) as i64) * ((b.bbox[3] - b.bbox[1]).max(1) as i64);
            area_b.cmp(&area_a)
        });

        let mut results = Vec::with_capacity(features.len());
        for f in features {
            let x1 = f.bbox[0].max(0) as u32;
            let y1 = f.bbox[1].max(0) as u32;
            let x2 = (f.bbox[2].max(0) as u32).min(orig_w);
            let y2 = (f.bbox[3].max(0) as u32).min(orig_h);
            let bw = x2.saturating_sub(x1).max(1);
            let bh = y2.saturating_sub(y1).max(1);

            // 以人脸中心为原点向外扩展 40% 作为正方形头像框，视觉自然美观
            let side = ((bw.max(bh) as f32) * 1.65).round() as u32;
            let cx = x1 + bw / 2;
            let cy = y1 + bh / 2;
            let half = side / 2;
            let crop_x = cx.saturating_sub(half);
            let crop_y = cy.saturating_sub(half);
            let crop_w = side.min(orig_w.saturating_sub(crop_x)).max(1);
            let crop_h = side.min(orig_h.saturating_sub(crop_y)).max(1);

            let cropped = img.crop_imm(crop_x, crop_y, crop_w, crop_h);
            let resized = cropped.resize_to_fill(220, 220, image::imageops::FilterType::Triangle);

            let mut jpeg_buf = std::io::Cursor::new(Vec::new());
            resized
                .write_to(&mut jpeg_buf, image::ImageFormat::Jpeg)
                .context("编码人脸裁剪头像失败")?;

            results.push(DetectedFaceCrop {
                bbox: f.bbox,
                score: f.score,
                embedding: f.embedding,
                crop_jpeg: jpeg_buf.into_inner(),
            });
        }
        Ok(results)
    }
}

#[derive(Debug, Clone)]
pub struct DetectedFaceCrop {
    pub bbox: Vec<i32>,
    pub score: f32,
    pub embedding: Vec<f32>,
    pub crop_jpeg: Vec<u8>,
}

/// 轻量检测人脸模型是否就绪（不加载模型，毫秒级返回；ONNX Runtime 已静态内置）
pub fn check_face_engine_ready() -> (bool, Option<PathBuf>, Option<PathBuf>) {
    let dir = find_models_dir();
    let ready = match &dir {
        Some(d) => d.join("det_10g.onnx").exists() && d.join("w600k_r50.onnx").exists(),
        None => false,
    };
    (ready, None, dir)
}

pub fn find_onnx_dll() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("ORT_DYLIB_PATH") {
        let p = PathBuf::from(env_path);
        if p.exists() {
            return Some(p);
        }
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            for rel in [
                "onnxruntime.dll",
                "bin/onnxruntime.dll",
                "assets/onnxruntime.dll",
                "_up_/_up_/_up_/bin/onnxruntime.dll",
                "resources/bin/onnxruntime.dll",
            ] {
                let p = exe_dir.join(rel);
                if p.exists() {
                    return Some(p);
                }
            }
            if let Some(parent) = exe_dir.parent() {
                for rel in ["onnxruntime.dll", "bin/onnxruntime.dll"] {
                    let p = parent.join(rel);
                    if p.exists() {
                        return Some(p);
                    }
                }
            }
        }
    }

    let default_data = crate::config::resolve_default_data_dir();
    let search_candidates = [
        default_data.join("bin").join("onnxruntime.dll"),
        default_data.join("models").join("onnxruntime.dll"),
        PathBuf::from("onnxruntime.dll"),
        PathBuf::from("bin/onnxruntime.dll"),
        PathBuf::from("models/onnxruntime.dll"),
        PathBuf::from("assets/onnxruntime.dll"),
        PathBuf::from("target/debug/onnxruntime.dll"),
        PathBuf::from("target/release/onnxruntime.dll"),
        PathBuf::from(r"E:\files\app\phone-nas\assets\onnxruntime.dll"),
    ];

    for c in &search_candidates {
        if c.exists() {
            return Some(c.clone());
        }
    }
    None
}

pub fn find_models_dir() -> Option<PathBuf> {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            for rel in [
                "models/face",
                "assets/models/face",
                "_up_/_up_/_up_/models/face",
                "resources/models/face",
            ] {
                let p = exe_dir.join(rel);
                if p.exists() {
                    return Some(p);
                }
            }
            if let Some(parent) = exe_dir.parent() {
                let p = parent.join("models/face");
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }

    let effective_data = crate::config::resolve_effective_data_dir();
    let default_data = crate::config::resolve_default_data_dir();
    let search_candidates = [
        effective_data.join("models").join("face"),
        default_data.join("models").join("face"),
        PathBuf::from("models/face"),
        PathBuf::from("assets/models/face"),
        PathBuf::from("../models/face"),
        PathBuf::from(r"E:\files\app\phone-nas\assets\models\face"),
    ];

    for c in &search_candidates {
        if c.exists() {
            return Some(c.clone());
        }
    }
    None
}

fn fit_similarity_transform(src: &[[f32; 2]; 5], dst: &[[f32; 2]; 5]) -> (f32, f32, f32, f32) {
    let mut ata = [[0.0f64; 4]; 4];
    let mut aty = [0.0f64; 4];

    for i in 0..5 {
        let x = src[i][0] as f64;
        let y = src[i][1] as f64;
        let dx = dst[i][0] as f64;
        let dy = dst[i][1] as f64;

        let r1 = [x, -y, 1.0, 0.0];
        for r in 0..4 {
            for c in 0..4 {
                ata[r][c] += r1[r] * r1[c];
            }
            aty[r] += r1[r] * dx;
        }

        let r2 = [y, x, 0.0, 1.0];
        for r in 0..4 {
            for c in 0..4 {
                ata[r][c] += r2[r] * r2[c];
            }
            aty[r] += r2[r] * dy;
        }
    }

    let p = solve_4x4(ata, aty);
    (p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32)
}

fn solve_4x4(mut a: [[f64; 4]; 4], mut b: [f64; 4]) -> [f64; 4] {
    for i in 0..4 {
        let mut max_row = i;
        for k in (i + 1)..4 {
            if a[k][i].abs() > a[max_row][i].abs() {
                max_row = k;
            }
        }
        a.swap(i, max_row);
        b.swap(i, max_row);

        let pivot = a[i][i];
        if pivot.abs() < 1e-12 {
            continue;
        }
        for j in i..4 {
            a[i][j] /= pivot;
        }
        b[i] /= pivot;

        for k in 0..4 {
            if k != i {
                let factor = a[k][i];
                for j in i..4 {
                    a[k][j] -= factor * a[i][j];
                }
                b[k] -= factor * b[i];
            }
        }
    }
    b
}

fn sample_bilinear(img: &RgbImage, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32) {
    if x < 0.0 || x >= w - 1.0 || y < 0.0 || y >= h - 1.0 {
        let cx = x.clamp(0.0, (w - 1.0).max(0.0)) as u32;
        let cy = y.clamp(0.0, (h - 1.0).max(0.0)) as u32;
        let p = img.get_pixel(cx, cy);
        return (p[0] as f32, p[1] as f32, p[2] as f32);
    }

    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(img.width() - 1);
    let y1 = (y0 + 1).min(img.height() - 1);

    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let ifx = 1.0 - fx;
    let ify = 1.0 - fy;

    let p00 = img.get_pixel(x0, y0);
    let p10 = img.get_pixel(x1, y0);
    let p01 = img.get_pixel(x0, y1);
    let p11 = img.get_pixel(x1, y1);

    let r = (p00[0] as f32 * ifx + p10[0] as f32 * fx) * ify
        + (p01[0] as f32 * ifx + p11[0] as f32 * fx) * fy;
    let g = (p00[1] as f32 * ifx + p10[1] as f32 * fx) * ify
        + (p01[1] as f32 * ifx + p11[1] as f32 * fx) * fy;
    let b = (p00[2] as f32 * ifx + p10[2] as f32 * fx) * ify
        + (p01[2] as f32 * ifx + p11[2] as f32 * fx) * fy;

    (r, g, b)
}

fn iou(box_a: &[f32; 4], box_b: &[f32; 4]) -> f32 {
    let x1 = box_a[0].max(box_b[0]);
    let y1 = box_a[1].max(box_b[1]);
    let x2 = box_a[2].min(box_b[2]);
    let y2 = box_a[3].min(box_b[3]);

    let inter_w = (x2 - x1).max(0.0);
    let inter_h = (y2 - y1).max(0.0);
    let inter_area = inter_w * inter_h;

    let area_a = (box_a[2] - box_a[0]).max(0.0) * (box_a[3] - box_a[1]).max(0.0);
    let area_b = (box_b[2] - box_b[0]).max(0.0) * (box_b[3] - box_b[1]).max(0.0);

    let union_area = area_a + area_b - inter_area;
    if union_area <= 0.0 {
        0.0
    } else {
        inter_area / union_area
    }
}
