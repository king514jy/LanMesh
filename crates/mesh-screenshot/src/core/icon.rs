use image::imageops::FilterType;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct RgbaIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct IconStore {
    pub rect: RgbaIcon,
    pub ellipse: RgbaIcon,
    pub arrow: RgbaIcon,
    pub pen: RgbaIcon,
    pub mosaic: RgbaIcon,
    pub text: RgbaIcon,
    pub ocr: RgbaIcon,
    pub translate: RgbaIcon,
    pub undo: RgbaIcon,
    pub pin: RgbaIcon,
    pub record: RgbaIcon,
    pub save: RgbaIcon,
    pub cancel: RgbaIcon,
    pub done: RgbaIcon,
}

const BYTES_RECT: &[u8] = include_bytes!("../../assets/icons/rect.png");
const BYTES_ELLIPSE: &[u8] = include_bytes!("../../assets/icons/ellipse.png");
const BYTES_ARROW: &[u8] = include_bytes!("../../assets/icons/arrow.png");
const BYTES_PEN: &[u8] = include_bytes!("../../assets/icons/pen.png");
const BYTES_MOSAIC: &[u8] = include_bytes!("../../assets/icons/mosaic.png");
const BYTES_TEXT: &[u8] = include_bytes!("../../assets/icons/text.png");
const BYTES_OCR: &[u8] = include_bytes!("../../assets/icons/ocr.png");
const BYTES_TRANSLATE: &[u8] = include_bytes!("../../assets/icons/translate.png");
const BYTES_UNDO: &[u8] = include_bytes!("../../assets/icons/undo.png");
const BYTES_PIN: &[u8] = include_bytes!("../../assets/icons/pin.png");
const BYTES_RECORD: &[u8] = include_bytes!("../../assets/icons/record.png");
const BYTES_SAVE: &[u8] = include_bytes!("../../assets/icons/save.png");
const BYTES_CANCEL: &[u8] = include_bytes!("../../assets/icons/cancel.png");
const BYTES_DONE: &[u8] = include_bytes!("../../assets/icons/done.png");

fn load_icon(bytes: &[u8], target_size: u32) -> RgbaIcon {
    let img = image::load_from_memory(bytes).expect("Failed to load icon PNG");
    let resized = img.resize(target_size, target_size, FilterType::Lanczos3);
    let rgba = resized.to_rgba8();
    RgbaIcon {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    }
}

static ICONS: OnceLock<IconStore> = OnceLock::new();

pub fn get_icons() -> &'static IconStore {
    ICONS.get_or_init(|| {
        let size = 20;
        IconStore {
            rect: load_icon(BYTES_RECT, size),
            ellipse: load_icon(BYTES_ELLIPSE, size),
            arrow: load_icon(BYTES_ARROW, size),
            pen: load_icon(BYTES_PEN, size),
            mosaic: load_icon(BYTES_MOSAIC, size),
            text: load_icon(BYTES_TEXT, size),
            ocr: load_icon(BYTES_OCR, size),
            translate: load_icon(BYTES_TRANSLATE, size),
            undo: load_icon(BYTES_UNDO, size),
            pin: load_icon(BYTES_PIN, size),
            record: load_icon(BYTES_RECORD, size),
            save: load_icon(BYTES_SAVE, size),
            cancel: load_icon(BYTES_CANCEL, size),
            done: load_icon(BYTES_DONE, size),
        }
    })
}
