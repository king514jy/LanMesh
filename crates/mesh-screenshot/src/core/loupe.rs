use crate::core::geometry::{Point, Rect};
use crate::pal::traits::{Color, ScreenBuffer};

pub struct Loupe;

impl Loupe {
    pub const CARD_WIDTH: i32 = 184;
    pub const CARD_HEIGHT: i32 = 182;

    /// 计算放大镜在屏幕上的合适显示矩形（避免遮挡光标且不超出屏幕）
    pub fn calculate_loupe_rect(
        cursor: Point,
        screen_w: i32,
        screen_h: i32,
        loupe_w: i32,
        loupe_h: i32,
    ) -> Rect {
        let offset = 22;
        let mut x = cursor.x + offset;
        let mut y = cursor.y + offset;

        // 右侧超界则翻转到光标左侧
        if x + loupe_w > screen_w - 8 {
            x = cursor.x - offset - loupe_w;
        }
        // 下方超界则翻转到光标上方
        if y + loupe_h > screen_h - 8 {
            y = cursor.y - offset - loupe_h;
        }

        Rect::new(x.max(4), y.max(4), loupe_w, loupe_h)
    }

    /// 提取光标中心像素颜色信息
    pub fn sample_center_color(screen: &ScreenBuffer, cursor: Point) -> (Color, String) {
        let color = screen.get_pixel(cursor.x, cursor.y);
        let hex = color.to_hex();
        (color, hex)
    }
}
