use mesh_ocr::{OcrModelConfig, PaddleOcrEngine};

#[test]
fn test_paddle_ocr_mobile() {
    let current_dir = std::env::current_dir().unwrap();
    let root = if current_dir.ends_with("mesh-ocr") {
        current_dir.parent().unwrap().parent().unwrap().to_path_buf()
    } else {
        current_dir
    };

    let base = root.join("models").join("ocr");
    let img_path = root.join("test_user_img.png");
    let img = image::open(&img_path).expect("Open test image failed");
    println!("Test image size: {}x{}", img.width(), img.height());

    // 1. Mobile 模型
    let mobile_config = OcrModelConfig {
        det_model_path: base.join("ch_PP-OCRv4_det_mobile.onnx"),
        cls_model_path: Some(base.join("ch_ppocr_mobile_v2.0_cls.onnx")),
        rec_model_path: base.join("ch_PP-OCRv4_rec_mobile.onnx"),
        keys_path: base.join("ppocr_keys_v1.txt"),
        num_threads: 4,
    };

    if mobile_config.models_exist() {
        println!(">>> Testing PP-OCRv4 Mobile...");
        let start_init = std::time::Instant::now();
        let engine = PaddleOcrEngine::new(&mobile_config).expect("Engine init failed");
        println!("Init Mobile Engine Time: {} ms", start_init.elapsed().as_millis());

        let result = engine.recognize(&img).expect("Recognition failed");
        println!(">>> [Mobile] Recognition Time: {} ms", result.elapsed_ms);
        println!(">>> [Mobile] Recognized Full Text:\n{}", result.full_text);
        println!(">>> [Mobile] Blocks count: {}", result.blocks.len());
    } else {
        println!("Mobile models not found!");
    }
}
