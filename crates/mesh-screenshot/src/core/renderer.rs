use crate::core::annotation::AnnotationTool;
use crate::core::geometry::{Point, Rect};
use crate::core::icon::{get_icons, RgbaIcon};
use crate::core::toolbar::{
    PropertyBar, PropertyBarAction, PropertyBarButton, RecordBarAction, RecordBarButton,
    ToolbarAction, ToolbarButton,
};
use crate::pal::traits::{Color, ScreenBuffer};

pub struct SoftwareRenderer;

impl SoftwareRenderer {
    #[inline(always)]
    pub fn set_pixel_bgra(data: &mut [u8], stride: usize, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 {
            return;
        }
        let offset = ((y as usize) * stride + (x as usize)) * 4;
        if offset + 3 < data.len() {
            if color.a == 255 {
                data[offset] = color.b;
                data[offset + 1] = color.g;
                data[offset + 2] = color.r;
                data[offset + 3] = 255;
            } else if color.a > 0 {
                // Alpha blend
                let a = color.a as u32;
                let inv_a = 255 - a;
                let bg_b = data[offset] as u32;
                let bg_g = data[offset + 1] as u32;
                let bg_r = data[offset + 2] as u32;

                data[offset] = ((color.b as u32 * a + bg_b * inv_a) / 255) as u8;
                data[offset + 1] = ((color.g as u32 * a + bg_g * inv_a) / 255) as u8;
                data[offset + 2] = ((color.r as u32 * a + bg_r * inv_a) / 255) as u8;
                data[offset + 3] = 255;
            }
        }
    }

    /// 在原图上覆盖一层半透明黑蒙版（精准镂空 selection 选区，保证像素级边缘与边框严格对齐，右边与下边绝无溢出）
    pub fn render_dimmed_mask(
        target: &mut [u8],
        width: u32,
        height: u32,
        selection: Option<Rect>,
    ) {
        let stride = width as usize;
        let dim_alpha = 100u32; // 约 40% 变暗
        let keep_alpha = 255 - dim_alpha;

        let (sel_x1, sel_y1, sel_x2, sel_y2) = match selection {
            Some(sel) if !sel.is_empty() => (
                sel.x.max(0),
                sel.y.max(0),
                sel.right().max(0).min(width as i32),
                sel.bottom().max(0).min(height as i32),
            ),
            _ => (0, 0, 0, 0),
        };

        for y in 0..height as i32 {
            let row_offset = (y as usize) * stride * 4;
            let in_y = y >= sel_y1 && y < sel_y2;

            for x in 0..width as i32 {
                if in_y && x >= sel_x1 && x < sel_x2 {
                    continue;
                }
                let offset = row_offset + (x as usize) * 4;
                if offset + 3 < target.len() {
                    let b = target[offset] as u32;
                    let g = target[offset + 1] as u32;
                    let r = target[offset + 2] as u32;

                    target[offset] = ((b * keep_alpha) / 255) as u8;
                    target[offset + 1] = ((g * keep_alpha) / 255) as u8;
                    target[offset + 2] = ((r * keep_alpha) / 255) as u8;
                }
            }
        }
    }

    /// 绘制选区高亮边界线（微信蓝绿色调，3px 增强清晰度）
    pub fn draw_selection_border(target: &mut [u8], width: u32, height: u32, rect: Rect) {
        let border_color = Color::rgb(0, 190, 180);
        Self::draw_rect_outline(target, width, height, rect, border_color, 3);
    }

    /// 绘制智能窗口嗅探悬停提示边框（外层青绿高亮，内层半透微白，在任意背景下皆清晰可见）
    pub fn draw_hover_window_border(target: &mut [u8], width: u32, height: u32, rect: Rect) {
        let outer_color = Color::rgb(0, 190, 180);
        Self::draw_rect_outline(target, width, height, rect, outer_color, 3);
        if rect.width > 6 && rect.height > 6 {
            let inner = Rect::new(rect.x + 1, rect.y + 1, rect.width - 2, rect.height - 2);
            Self::draw_rect_outline(target, width, height, inner, Color::rgba(255, 255, 255, 140), 1);
        }
    }

    /// 绘制 8 个缩放拉伸小方块手柄（8x8 像素加大尺寸，便于精准抓取）
    pub fn draw_handles(target: &mut [u8], width: u32, height: u32, rect: Rect) {
        let handle_size = 8;
        let border_color = Color::rgb(0, 190, 180);
        let fill_color = Color::WHITE;

        for (_, pt) in rect.get_handles() {
            let handle_rect = Rect::new(
                pt.x - handle_size / 2,
                pt.y - handle_size / 2,
                handle_size,
                handle_size,
            );
            Self::draw_filled_rect(target, width, height, handle_rect, fill_color);
            Self::draw_rect_outline(target, width, height, handle_rect, border_color, 1);
        }
    }

    /// 绘制涂鸦图元的选中装饰层（虚线外包围框 + 圆形控制手柄）
    pub fn draw_shape_adorners(
        target: &mut [u8],
        width: u32,
        height: u32,
        shape: &crate::core::annotation::Shape,
        text_measurer: impl Fn(&str, u32) -> (i32, i32),
    ) {
        use crate::core::annotation::Shape;
        use crate::core::editor::AnnotationEditor;

        let theme_blue = Color::rgb(30, 144, 255);
        let handle_fill = Color::WHITE;
        let stride = width as usize;

        match shape {
            Shape::Arrow { start, end, .. } => {
                // 箭头两端绘制两个圆形控制手柄
                let radius = 5.0;
                Self::draw_filled_circle(target, stride, start.x, start.y, radius, handle_fill);
                Self::draw_circle_outline(target, stride, start.x, start.y, radius, theme_blue, 1.5);
                Self::draw_filled_circle(target, stride, end.x, end.y, radius, handle_fill);
                Self::draw_circle_outline(target, stride, end.x, end.y, radius, theme_blue, 1.5);
            }
            _ => {
                let bbox = AnnotationEditor::calculate_bounding_box(shape, text_measurer);
                let adorn_rect = Rect::new(bbox.x - 3, bbox.y - 3, bbox.width + 6, bbox.height + 6);
                // 绘制虚线包围框
                Self::draw_dashed_rect(target, width, height, adorn_rect, theme_blue, 4, 3);
                // 绘制 8 个抗锯齿控制圆形手柄
                for (_, pt) in adorn_rect.get_handles() {
                    let radius = 4.5;
                    Self::draw_filled_circle(target, stride, pt.x, pt.y, radius, handle_fill);
                    Self::draw_circle_outline(target, stride, pt.x, pt.y, radius, theme_blue, 1.5);
                }
            }
        }
    }

    /// 矩形边框绘制
    pub fn draw_rect_outline(
        target: &mut [u8],
        width: u32,
        _height: u32,
        rect: Rect,
        color: Color,
        line_width: u32,
    ) {
        let stride = width as usize;
        let lw = line_width as i32;

        // 顶边和底边
        for dy in 0..lw {
            let y1 = rect.y + dy;
            let y2 = rect.bottom() - 1 - dy;
            for x in rect.x..rect.right() {
                Self::set_pixel_bgra(target, stride, x, y1, color);
                Self::set_pixel_bgra(target, stride, x, y2, color);
            }
        }
        // 左边和右边
        for dx in 0..lw {
            let x1 = rect.x + dx;
            let x2 = rect.right() - 1 - dx;
            for y in rect.y..rect.bottom() {
                Self::set_pixel_bgra(target, stride, x1, y, color);
                Self::set_pixel_bgra(target, stride, x2, y, color);
            }
        }
    }

    /// 绘制虚线矩形边框（用于文本编辑框虚线指引，4px 虚线 + 3px 空隙）
    pub fn draw_dashed_rect(
        target: &mut [u8],
        width: u32,
        height: u32,
        rect: Rect,
        color: Color,
        dash_len: i32,
        gap_len: i32,
    ) {
        let stride = width as usize;
        let pattern_len = (dash_len + gap_len).max(2);

        let x1 = rect.x.max(0);
        let x2 = (rect.right() - 1).min(width as i32 - 1);
        let y1 = rect.y.max(0);
        let y2 = (rect.bottom() - 1).min(height as i32 - 1);

        if x1 > x2 || y1 > y2 {
            return;
        }

        // 顶边和底边
        for x in x1..=x2 {
            let offset = (x - rect.x).abs();
            if (offset % pattern_len) < dash_len {
                if rect.y >= 0 && rect.y < height as i32 {
                    Self::set_pixel_bgra(target, stride, x, rect.y, color);
                }
                let by = rect.bottom() - 1;
                if by >= 0 && by < height as i32 {
                    Self::set_pixel_bgra(target, stride, x, by, color);
                }
            }
        }

        // 左边和右边
        for y in y1..=y2 {
            let offset = (y - rect.y).abs();
            if (offset % pattern_len) < dash_len {
                if rect.x >= 0 && rect.x < width as i32 {
                    Self::set_pixel_bgra(target, stride, rect.x, y, color);
                }
                let rx = rect.right() - 1;
                if rx >= 0 && rx < width as i32 {
                    Self::set_pixel_bgra(target, stride, rx, y, color);
                }
            }
        }
    }

    /// 实心矩形填充
    pub fn draw_filled_rect(
        target: &mut [u8],
        width: u32,
        _height: u32,
        rect: Rect,
        color: Color,
    ) {
        let stride = width as usize;
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                Self::set_pixel_bgra(target, stride, x, y, color);
            }
        }
    }

    /// 实心椭圆填充 (基于 Taubin 亚像素距离场的高精度抗锯齿渲染，边缘 100% 平滑零锯齿)
    pub fn draw_filled_ellipse(
        target: &mut [u8],
        width: u32,
        height: u32,
        rect: Rect,
        color: Color,
    ) {
        if color.a == 0 || rect.width <= 0 || rect.height <= 0 {
            return;
        }
        let stride = width as usize;
        let a = (rect.width as f64) / 2.0;
        let b = (rect.height as f64) / 2.0;
        let xc = rect.x as f64 + a;
        let yc = rect.y as f64 + b;

        // 特殊优化：纯圆直接走高精度圆渲染
        if (a - b).abs() <= 1.0 {
            Self::draw_filled_circle(
                target,
                stride,
                xc.round() as i32,
                yc.round() as i32,
                a.min(b) as f32,
                color,
            );
            return;
        }

        let a2 = a * a;
        let b2 = b * b;
        let a4 = a2 * a2;
        let b4 = b2 * b2;

        let y_min = (yc - b - 1.5).floor().max(0.0) as i32;
        let y_max = (yc + b + 1.5).ceil().min((height - 1) as f64) as i32;
        let x_min = (xc - a - 1.5).floor().max(0.0) as i32;
        let x_max = (xc + a + 1.5).ceil().min((width - 1) as f64) as i32;

        for py in y_min..=y_max {
            let dy = (py as f64) + 0.5 - yc;
            let dy_sq = dy * dy;
            let term = 1.0 - (dy_sq / b2);
            if term < -0.15 {
                continue;
            }
            for px in x_min..=x_max {
                let dx = (px as f64) + 0.5 - xc;
                let dx_sq = dx * dx;

                let f_val = (dx_sq / a2) + (dy_sq / b2) - 1.0;
                let grad_sq = (4.0 * dx_sq / a4) + (4.0 * dy_sq / b4);
                if grad_sq > 1e-8 {
                    let s = f_val / grad_sq.sqrt();
                    let coverage = (0.5 - s).clamp(0.0, 1.0) as f32;
                    if coverage > 0.0 {
                        let alpha = ((color.a as f32) * coverage).clamp(0.0, 255.0) as u8;
                        if alpha > 0 {
                            let mut c = color;
                            c.a = alpha;
                            Self::set_pixel_bgra(target, stride, px, py, c);
                        }
                    }
                }
            }
        }
    }

    /// 绘制实心平滑纯圆 (亚像素抗锯齿平滑渲染，边缘零锯齿)
    pub fn draw_filled_circle(
        target: &mut [u8],
        stride: usize,
        cx: i32,
        cy: i32,
        radius: f32,
        color: Color,
    ) {
        if radius <= 0.0 || color.a == 0 {
            return;
        }
        let r_bound = (radius + 1.5).ceil() as i32;
        let r_inner = (radius - 0.5).max(0.0);
        let r_outer = radius + 0.5;

        for dy in -r_bound..=r_bound {
            let py = cy + dy;
            if py < 0 {
                continue;
            }
            let dy_f = dy as f32;
            for dx in -r_bound..=r_bound {
                let px = cx + dx;
                if px < 0 {
                    continue;
                }
                let dx_f = dx as f32;
                let dist = (dx_f * dx_f + dy_f * dy_f).sqrt();

                if dist <= r_inner {
                    Self::set_pixel_bgra(target, stride, px, py, color);
                } else if dist < r_outer {
                    let coverage = r_outer - dist;
                    let blended_alpha = ((color.a as f32) * coverage).clamp(0.0, 255.0) as u8;
                    if blended_alpha > 0 {
                        let mut c = color;
                        c.a = blended_alpha;
                        Self::set_pixel_bgra(target, stride, px, py, c);
                    }
                }
            }
        }
    }

    /// 绘制平滑圆形描边 (亚像素抗锯齿平滑外环，边缘零锯齿)
    pub fn draw_circle_outline(
        target: &mut [u8],
        stride: usize,
        cx: i32,
        cy: i32,
        radius: f32,
        color: Color,
        line_width: f32,
    ) {
        if radius <= 0.0 || line_width <= 0.0 || color.a == 0 {
            return;
        }
        let half_w = line_width / 2.0;
        let r_bound = (radius + half_w + 1.5).ceil() as i32;

        for dy in -r_bound..=r_bound {
            let py = cy + dy;
            if py < 0 {
                continue;
            }
            let dy_f = dy as f32;
            for dx in -r_bound..=r_bound {
                let px = cx + dx;
                if px < 0 {
                    continue;
                }
                let dx_f = dx as f32;
                let dist = (dx_f * dx_f + dy_f * dy_f).sqrt();
                let diff = (dist - radius).abs();

                if diff <= half_w - 0.5 {
                    Self::set_pixel_bgra(target, stride, px, py, color);
                } else if diff < half_w + 0.5 {
                    let coverage = (half_w + 0.5 - diff).clamp(0.0, 1.0);
                    let blended_alpha = ((color.a as f32) * coverage).clamp(0.0, 255.0) as u8;
                    if blended_alpha > 0 {
                        let mut c = color;
                        c.a = blended_alpha;
                        Self::set_pixel_bgra(target, stride, px, py, c);
                    }
                }
            }
        }
    }

    /// 椭圆/圆形边框绘制 (基于 Taubin 亚像素距离场的高精度抗锯齿渲染，各向同性均匀粗细，边缘 100% 平滑零锯齿)
    pub fn draw_ellipse_outline(
        target: &mut [u8],
        width: u32,
        height: u32,
        rect: Rect,
        color: Color,
        line_width: u32,
    ) {
        if color.a == 0 || rect.width <= 0 || rect.height <= 0 || line_width == 0 {
            return;
        }
        let stride = width as usize;
        let lw = (line_width as f64).max(1.0);
        let hw = lw / 2.0;
        let a = (rect.width as f64) / 2.0;
        let b = (rect.height as f64) / 2.0;
        if a <= 0.0 || b <= 0.0 {
            return;
        }

        let xc = rect.x as f64 + a;
        let yc = rect.y as f64 + b;

        // 特殊优化：若宽高极为接近（纯圆），直接使用高精度亚像素抗锯齿圆环渲染
        if (a - b).abs() <= 1.0 {
            let r = (a.min(b) - hw).max(1.0) as f32;
            Self::draw_circle_outline(target, stride, xc.round() as i32, yc.round() as i32, r, color, lw as f32);
            return;
        }

        let a2 = a * a;
        let b2 = b * b;
        let a4 = a2 * a2;
        let b4 = b2 * b2;

        let y_min = (yc - b - hw - 1.5).floor().max(0.0) as i32;
        let y_max = (yc + b + hw + 1.5).ceil().min((height - 1) as f64) as i32;
        let x_min = (xc - a - hw - 1.5).floor().max(0.0) as i32;
        let x_max = (xc + a + hw + 1.5).ceil().min((width - 1) as f64) as i32;

        for py in y_min..=y_max {
            let dy = (py as f64) + 0.5 - yc;
            let dy_sq = dy * dy;
            let term = 1.0 - (dy_sq / b2);
            if term < -0.3 {
                continue;
            }
            for px in x_min..=x_max {
                let dx = (px as f64) + 0.5 - xc;
                let dx_sq = dx * dx;

                let f_val = (dx_sq / a2) + (dy_sq / b2) - 1.0;
                let grad_sq = (4.0 * dx_sq / a4) + (4.0 * dy_sq / b4);
                if grad_sq > 1e-8 {
                    let dist = (f_val.abs()) / grad_sq.sqrt();
                    let coverage = if dist <= hw - 0.5 {
                        1.0
                    } else if dist < hw + 0.5 {
                        hw + 0.5 - dist
                    } else {
                        0.0
                    };

                    if coverage > 0.0 {
                        let alpha = ((color.a as f64) * coverage).clamp(0.0, 255.0) as u8;
                        if alpha > 0 {
                            let mut c = color;
                            c.a = alpha;
                            Self::set_pixel_bgra(target, stride, px, py, c);
                        }
                    }
                }
            }
        }
    }

    /// 亚像素抗锯齿高精度线段绘制（SDF 距离场算法，任意倾斜角度边缘绝对平滑零锯齿）
    pub fn draw_line(
        target: &mut [u8],
        width: u32,
        height: u32,
        p1: Point,
        p2: Point,
        color: Color,
        line_width: u32,
    ) {
        if color.a == 0 || line_width == 0 {
            return;
        }

        let stride = width as usize;
        let r = (line_width as f32) / 2.0;

        let x0 = p1.x as f32 + 0.5;
        let y0 = p1.y as f32 + 0.5;
        let x1 = p2.x as f32 + 0.5;
        let y1 = p2.y as f32 + 0.5;

        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;

        if len_sq < 0.0001 {
            Self::draw_filled_circle(target, stride, p1.x, p1.y, r, color);
            return;
        }

        let r_bound = (r + 1.5).ceil() as i32;
        let x_min = (p1.x.min(p2.x) - r_bound).max(0);
        let x_max = (p1.x.max(p2.x) + r_bound).min((width - 1) as i32);
        let y_min = (p1.y.min(p2.y) - r_bound).max(0);
        let y_max = (p1.y.max(p2.y) + r_bound).min((height - 1) as i32);

        let inv_len_sq = 1.0 / len_sq;

        for py in y_min..=y_max {
            let py_f = py as f32 + 0.5;
            for px in x_min..=x_max {
                let px_f = px as f32 + 0.5;

                let ux = px_f - x0;
                let uy = py_f - y0;

                let t = ((ux * vx + uy * vy) * inv_len_sq).clamp(0.0, 1.0);
                let cx = x0 + t * vx;
                let cy = y0 + t * vy;

                let dx = px_f - cx;
                let dy = py_f - cy;
                let dist = (dx * dx + dy * dy).sqrt();

                if dist <= r - 0.5 {
                    Self::set_pixel_bgra(target, stride, px, py, color);
                } else if dist < r + 0.5 {
                    let coverage = r + 0.5 - dist;
                    let alpha = ((color.a as f32) * coverage).clamp(0.0, 255.0) as u8;
                    if alpha > 0 {
                        let mut c = color;
                        c.a = alpha;
                        Self::set_pixel_bgra(target, stride, px, py, c);
                    }
                }
            }
        }
    }

    /// 渐变粗细带状线段（SDF 距离场亚像素抗锯齿算法，从 r_start 顺滑渐变加粗至 r_end）
    pub fn draw_tapered_segment(
        target: &mut [u8],
        width: u32,
        height: u32,
        p1: Point,
        p2: Point,
        r_start: f32,
        r_end: f32,
        color: Color,
    ) {
        if color.a == 0 {
            return;
        }

        let stride = width as usize;
        let x0 = p1.x as f32 + 0.5;
        let y0 = p1.y as f32 + 0.5;
        let x1 = p2.x as f32 + 0.5;
        let y1 = p2.y as f32 + 0.5;

        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;

        if len_sq < 0.0001 {
            Self::draw_filled_circle(target, stride, p1.x, p1.y, r_start, color);
            return;
        }

        let max_r = r_start.max(r_end);
        let r_bound = (max_r + 1.5).ceil() as i32;
        let x_min = (p1.x.min(p2.x) - r_bound).max(0);
        let x_max = (p1.x.max(p2.x) + r_bound).min((width - 1) as i32);
        let y_min = (p1.y.min(p2.y) - r_bound).max(0);
        let y_max = (p1.y.max(p2.y) + r_bound).min((height - 1) as i32);

        let inv_len_sq = 1.0 / len_sq;

        for py in y_min..=y_max {
            let py_f = py as f32 + 0.5;
            for px in x_min..=x_max {
                let px_f = px as f32 + 0.5;

                let ux = px_f - x0;
                let uy = py_f - y0;

                let t = ((ux * vx + uy * vy) * inv_len_sq).clamp(0.0, 1.0);
                let cx = x0 + t * vx;
                let cy = y0 + t * vy;

                let r_t = r_start + t * (r_end - r_start);

                let dx = px_f - cx;
                let dy = py_f - cy;
                let dist = (dx * dx + dy * dy).sqrt();

                if dist <= r_t - 0.5 {
                    Self::set_pixel_bgra(target, stride, px, py, color);
                } else if dist < r_t + 0.5 {
                    let coverage = r_t + 0.5 - dist;
                    let alpha = ((color.a as f32) * coverage).clamp(0.0, 255.0) as u8;
                    if alpha > 0 {
                        let mut c = color;
                        c.a = alpha;
                        Self::set_pixel_bgra(target, stride, px, py, c);
                    }
                }
            }
        }
    }

    /// 填充实心三角形 (基于 3 边有向距离场的高精度亚像素抗锯齿渲染，边缘 100% 平滑零锯齿)
    pub fn draw_filled_triangle(
        target: &mut [u8],
        width: u32,
        height: u32,
        p1: Point,
        p2: Point,
        p3: Point,
        color: Color,
    ) {
        if color.a == 0 {
            return;
        }
        let stride = width as usize;
        let mut pts = [
            (p1.x as f64, p1.y as f64),
            (p2.x as f64, p2.y as f64),
            (p3.x as f64, p3.y as f64),
        ];

        // 检查逆时针方向，确保内法向量统一朝内
        let cross = (pts[1].0 - pts[0].0) * (pts[2].1 - pts[0].1)
            - (pts[1].1 - pts[0].1) * (pts[2].0 - pts[0].0);
        if cross.abs() < 1e-5 {
            return;
        }
        if cross < 0.0 {
            pts.swap(1, 2);
        }

        // 计算三条边的内指向单位法向量与直线方程常数 C: nx * x + ny * y + C = 0
        let mut edges = [(0.0f64, 0.0f64, 0.0f64); 3];
        for i in 0..3 {
            let a = pts[i];
            let b = pts[(i + 1) % 3];
            let ex = b.0 - a.0;
            let ey = b.1 - a.1;
            let elen = (ex * ex + ey * ey).sqrt();
            if elen < 1e-5 {
                return;
            }
            let nx = -ey / elen;
            let ny = ex / elen;
            let c = -(nx * a.0 + ny * a.1);
            edges[i] = (nx, ny, c);
        }

        let min_x = pts[0].0.min(pts[1].0).min(pts[2].0);
        let max_x = pts[0].0.max(pts[1].0).max(pts[2].0);
        let min_y = pts[0].1.min(pts[1].1).min(pts[2].1);
        let max_y = pts[0].1.max(pts[1].1).max(pts[2].1);

        let x_start = (min_x - 1.5).floor().max(0.0) as i32;
        let x_end = (max_x + 1.5).ceil().min((width - 1) as f64) as i32;
        let y_start = (min_y - 1.5).floor().max(0.0) as i32;
        let y_end = (max_y + 1.5).ceil().min((height - 1) as f64) as i32;

        for py in y_start..=y_end {
            let py_f = py as f64 + 0.5;
            for px in x_start..=x_end {
                let px_f = px as f64 + 0.5;

                // 到三角形内部的最小有向距离
                let mut d_min = f64::MAX;
                for &(nx, ny, c) in &edges {
                    let d = nx * px_f + ny * py_f + c;
                    if d < d_min {
                        d_min = d;
                    }
                }

                let coverage = (d_min + 0.5).clamp(0.0, 1.0) as f32;
                if coverage > 0.0 {
                    let alpha = ((color.a as f32) * coverage).clamp(0.0, 255.0) as u8;
                    if alpha > 0 {
                        let mut c = color;
                        c.a = alpha;
                        Self::set_pixel_bgra(target, stride, px, py, c);
                    }
                }
            }
        }
    }

    /// 绘制微信同款精致渐变粗细实心箭头（起点最细，顺向逐渐变粗，箭头位置很粗，全亚像素抗锯齿无锯齿）
    pub fn draw_arrow(
        target: &mut [u8],
        width: u32,
        height: u32,
        start: Point,
        end: Point,
        color: Color,
        line_width: u32,
    ) {
        let dx = (end.x - start.x) as f64;
        let dy = (end.y - start.y) as f64;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 4.0 {
            return;
        }

        let udx = dx / len;
        let udy = dy / len;

        // 垂直单位法向量
        let vx = -udy;
        let vy = udx;

        // 根据粗细档位匹配微信同款箭身与箭头比例
        // 细(3px)：起点极细 1.0px，箭身端部 6px，箭头长 26px，箭头宽 18px
        // 中(5px, 默认)：起点极细 1.3px，箭身端部 11px，箭头长 38px，箭头宽 28px
        // 粗(8px)：起点极细 1.8px，箭身端部 16px，箭头长 48px，箭头宽 36px
        let (mut r_start, mut r_end, mut head_len, mut head_half_w) = match line_width {
            0..=3 => (0.8, 3.0, 26.0, 9.0),
            4..=6 => (1.3, 5.5, 38.0, 14.0),
            _ => (1.8, 8.0, 48.0, 18.0),
        };

        // 针对短距离拖拽智能等比缩放头部与粗细，防止箭头过大遮盖
        let max_head = len * 0.45;
        if head_len > max_head {
            let scale = max_head / head_len;
            head_len = max_head;
            head_half_w *= scale;
            r_end = (r_end * scale).max(2.0);
            r_start = (r_start * scale).max(0.6);
        }

        // 微信同款箭头：
        // 1. 箭头尖端位于 end
        let p_tip = end;

        // 2. 箭头底座中心位于 end - u * head_len
        let bx = (end.x as f64) - udx * head_len;
        let by = (end.y as f64) - udy * head_len;

        // 3. 左右两侧翼展顶点垂直于轴线，底座平直利落
        let p_left = Point::new(
            (bx + vx * head_half_w).round() as i32,
            (by + vy * head_half_w).round() as i32,
        );
        let p_right = Point::new(
            (bx - vx * head_half_w).round() as i32,
            (by - vy * head_half_w).round() as i32,
        );

        // 4. 渐变粗细箭身：从起点顺滑加粗到箭头底座，并稍深入箭头内部 2px 确保无缝贴合
        let stem_end = Point::new(
            (bx + udx * 2.0).round() as i32,
            (by + udy * 2.0).round() as i32,
        );
        Self::draw_tapered_segment(
            target,
            width,
            height,
            start,
            stem_end,
            r_start as f32,
            r_end as f32,
            color,
        );

        // 5. 采用 100% 亚像素 Signed Distance Field (SDF) 渲染实心三角头部，边缘全平滑零锯齿
        Self::draw_filled_triangle(target, width, height, p_tip, p_left, p_right, color);
    }

    /// 马赛克打码（指定矩形内像素块均值化）
    pub fn draw_mosaic(target: &mut [u8], width: u32, height: u32, rect: Rect, block_size: u32) {
        let stride = width as usize;
        let bs = block_size.max(4) as i32;

        let rx_end = rect.right().min(width as i32);
        let ry_end = rect.bottom().min(height as i32);

        let mut by = rect.y;
        while by < ry_end {
            let mut bx = rect.x;
            while bx < rx_end {
                let cur_w = bs.min(rx_end - bx);
                let cur_h = bs.min(ry_end - by);

                // 统计均值
                let mut sum_b = 0u64;
                let mut sum_g = 0u64;
                let mut sum_r = 0u64;
                let count = (cur_w * cur_h) as u64;

                for py in by..(by + cur_h) {
                    for px in bx..(bx + cur_w) {
                        let offset = ((py as usize) * stride + (px as usize)) * 4;
                        if offset + 3 < target.len() {
                            sum_b += target[offset] as u64;
                            sum_g += target[offset + 1] as u64;
                            sum_r += target[offset + 2] as u64;
                        }
                    }
                }

                let avg_b = (sum_b / count) as u8;
                let avg_g = (sum_g / count) as u8;
                let avg_r = (sum_r / count) as u8;

                // 均值刷回该块
                for py in by..(by + cur_h) {
                    for px in bx..(bx + cur_w) {
                        let offset = ((py as usize) * stride + (px as usize)) * 4;
                        if offset + 3 < target.len() {
                            target[offset] = avg_b;
                            target[offset + 1] = avg_g;
                            target[offset + 2] = avg_r;
                        }
                    }
                }

                bx += bs;
            }
            by += bs;
        }
    }

    /// 绘制抗锯齿平滑圆角矩形填充 (基于超高精度 Signed Distance Field，完美亚像素抗锯齿)
    pub fn draw_rounded_rect(
        target: &mut [u8],
        width: u32,
        height: u32,
        rect: Rect,
        radius: i32,
        color: Color,
    ) {
        if color.a == 0 || rect.width <= 0 || rect.height <= 0 {
            return;
        }
        let stride = width as usize;
        let x1 = rect.x.max(0);
        let y1 = rect.y.max(0);
        let x2 = (rect.right()).min(width as i32);
        let y2 = (rect.bottom()).min(height as i32);

        let hx = rect.width as f32 * 0.5;
        let hy = rect.height as f32 * 0.5;
        let cx = rect.x as f32 + hx;
        let cy = rect.y as f32 + hy;
        let r_f = (radius as f32).max(0.0).min(hx).min(hy);

        for y in y1..y2 {
            let py = y as f32 + 0.5;
            let qy = (py - cy).abs() - (hy - r_f);
            for x in x1..x2 {
                let px = x as f32 + 0.5;
                let qx = (px - cx).abs() - (hx - r_f);

                let dist = if qx > 0.0 && qy > 0.0 {
                    (qx * qx + qy * qy).sqrt() - r_f
                } else {
                    qx.max(qy) - r_f
                };

                // dist <= -0.5 时 100% 处于形状内部；dist >= 0.5 时完全在形状外部
                if dist < 0.5 {
                    if dist <= -0.5 {
                        Self::set_pixel_bgra(target, stride, x, y, color);
                    } else {
                        let alpha_factor = (0.5 - dist).clamp(0.0, 1.0);
                        if alpha_factor > 0.01 {
                            let mut blended = color;
                            blended.a = ((color.a as f32) * alpha_factor) as u8;
                            Self::set_pixel_bgra(target, stride, x, y, blended);
                        }
                    }
                }
            }
        }
    }

    /// 绘制 1px 平滑圆角矩形内描边 (基于 SDF 精确抗锯齿，拐角与直边绝对匀称无断点)
    pub fn draw_rounded_rect_outline(
        target: &mut [u8],
        width: u32,
        height: u32,
        rect: Rect,
        radius: i32,
        color: Color,
    ) {
        if color.a == 0 || rect.width <= 0 || rect.height <= 0 {
            return;
        }
        let stride = width as usize;
        let x1 = rect.x.max(0);
        let y1 = rect.y.max(0);
        let x2 = (rect.right()).min(width as i32);
        let y2 = (rect.bottom()).min(height as i32);

        let hx = rect.width as f32 * 0.5;
        let hy = rect.height as f32 * 0.5;
        let cx = rect.x as f32 + hx;
        let cy = rect.y as f32 + hy;
        let r_f = (radius as f32).max(0.0).min(hx).min(hy);

        for y in y1..y2 {
            let py = y as f32 + 0.5;
            let qy = (py - cy).abs() - (hy - r_f);
            for x in x1..x2 {
                let px = x as f32 + 0.5;
                let qx = (px - cx).abs() - (hx - r_f);

                let dist = if qx > 0.0 && qy > 0.0 {
                    (qx * qx + qy * qy).sqrt() - r_f
                } else {
                    qx.max(qy) - r_f
                };

                // 1px 内描边：中心线位于 dist = -0.5，有效笔刷宽度 1.0px
                let alpha_factor = (1.0 - (dist + 0.5).abs()).clamp(0.0, 1.0);
                if alpha_factor > 0.01 {
                    let mut c = color;
                    if alpha_factor < 0.99 {
                        c.a = ((color.a as f32) * alpha_factor) as u8;
                    }
                    Self::set_pixel_bgra(target, stride, x, y, c);
                }
            }
        }
    }

    /// 将 32 位 RGBA 图标通过 Alpha 混合绘制到目标 BGRA 图像中，可选颜色染色 (tint)
    pub fn draw_rgba_icon(
        target: &mut [u8],
        stride: usize,
        dest_x: i32,
        dest_y: i32,
        icon: &RgbaIcon,
        tint: Option<Color>,
    ) {
        let iw = icon.width as i32;
        let ih = icon.height as i32;

        for iy in 0..ih {
            let py = dest_y + iy;
            if py < 0 {
                continue;
            }
            for ix in 0..iw {
                let px = dest_x + ix;
                if px < 0 {
                    continue;
                }

                let src_idx = ((iy as usize) * (icon.width as usize) + (ix as usize)) * 4;
                if src_idx + 3 >= icon.rgba.len() {
                    continue;
                }

                let src_r = icon.rgba[src_idx];
                let src_g = icon.rgba[src_idx + 1];
                let src_b = icon.rgba[src_idx + 2];
                let src_a = icon.rgba[src_idx + 3];

                if src_a == 0 {
                    continue;
                }

                let color = match tint {
                    Some(t) => {
                        let final_a = ((t.a as u32 * src_a as u32) / 255) as u8;
                        Color::rgba(t.r, t.g, t.b, final_a)
                    }
                    None => Color::rgba(src_r, src_g, src_b, src_a),
                };

                Self::set_pixel_bgra(target, stride, px, py, color);
            }
        }
    }

    /// 渲染浮动工具条（柔和圆角乳白悬浮面板，带阴影、分割线与精致高精度 PNG 图标）
    pub fn render_toolbar(
        target: &mut [u8],
        width: u32,
        height: u32,
        container: Rect,
        buttons: &[ToolbarButton],
        active_tool: Option<AnnotationTool>,
        hover_action: Option<ToolbarAction>,
    ) {
        let stride = width as usize;

        // 1. 绘制底层柔和悬浮微阴影
        let shadow_rect1 = Rect::new(container.x, container.y + 2, container.width, container.height);
        Self::draw_rounded_rect(target, width, height, shadow_rect1, 8, Color::rgba(0, 0, 0, 14));
        let shadow_rect2 = Rect::new(container.x, container.y + 1, container.width, container.height);
        Self::draw_rounded_rect(target, width, height, shadow_rect2, 8, Color::rgba(0, 0, 0, 22));

        // 2. 工具条主体：经典温暖乳白色背景 (Milk White: #FAF9F6) 与圆角 8px
        let bg_color = Color::rgb(250, 249, 246);
        let border_color = Color::rgb(222, 224, 228);
        Self::draw_rounded_rect(target, width, height, container, 8, bg_color);
        Self::draw_rounded_rect_outline(target, width, height, container, 8, border_color);

        let icons = get_icons();

        // 3. 逐个渲染按钮与分割线
        for btn in buttons {
            let is_active = match (btn.id, active_tool) {
                (ToolbarAction::SelectTool(t1), Some(t2)) => t1 == t2,
                _ => false,
            };
            let is_hover = hover_action == Some(btn.id);

            // 按钮胶囊背景
            let pill_rect = Rect::new(
                btn.rect.x + 2,
                btn.rect.y + 2,
                btn.rect.width - 4,
                btn.rect.height - 4,
            );

            if is_active {
                // 激活工具项：主题草木绿浅胶囊底
                Self::draw_rounded_rect(
                    target,
                    width,
                    height,
                    pill_rect,
                    5,
                    Color::rgba(46, 111, 64, 38),
                );
            } else if is_hover {
                let hover_color = match btn.id {
                    ToolbarAction::Cancel => Color::rgba(220, 53, 69, 28), // 浅红提示
                    ToolbarAction::Done => Color::rgba(46, 111, 64, 38),   // 浅绿确认
                    _ => Color::rgba(0, 0, 0, 16),                        // 中性浅灰高亮
                };
                Self::draw_rounded_rect(target, width, height, pill_rect, 5, hover_color);
            }

            // 查找对应的高清 PNG 图标
            let icon = match btn.id {
                ToolbarAction::SelectTool(AnnotationTool::Rect) => Some(&icons.rect),
                ToolbarAction::SelectTool(AnnotationTool::Ellipse) => Some(&icons.ellipse),
                ToolbarAction::SelectTool(AnnotationTool::Arrow) => Some(&icons.arrow),
                ToolbarAction::SelectTool(AnnotationTool::Pen) => Some(&icons.pen),
                ToolbarAction::SelectTool(AnnotationTool::Mosaic) => Some(&icons.mosaic),
                ToolbarAction::SelectTool(AnnotationTool::Text) => Some(&icons.text),
                ToolbarAction::Undo => Some(&icons.undo),
                ToolbarAction::Ocr => Some(&icons.ocr),
                ToolbarAction::Translate => Some(&icons.translate),
                ToolbarAction::Pin => Some(&icons.pin),
                ToolbarAction::Record => Some(&icons.record), // 用户提供的录屏专属图标
                ToolbarAction::Save => Some(&icons.save),
                ToolbarAction::Cancel => Some(&icons.cancel),
                ToolbarAction::Done => Some(&icons.done),
            };

            // 图标着色 / 强调色处理
            let tint = if is_active {
                Some(Color::rgb(46, 111, 64)) // 激活态着色为草木绿
            } else if is_hover {
                match btn.id {
                    ToolbarAction::Cancel => Some(Color::rgb(220, 53, 69)), // 取消红
                    ToolbarAction::Done => Some(Color::rgb(46, 111, 64)),   // 确认绿
                    ToolbarAction::Ocr => Some(Color::rgb(46, 111, 64)),    // 识图绿
                    ToolbarAction::Translate => Some(Color::rgb(46, 111, 64)), // 翻译绿
                    ToolbarAction::Record => Some(Color::rgb(220, 53, 69)),  // 录屏活力红
                    _ => None,
                }
            } else {
                None // 保持用户图标原有的高级深灰石墨色 (#515151)
            };

            // 图标居中渲染
            if let Some(icon) = icon {
                let icon_x = btn.rect.x + (btn.rect.width - icon.width as i32) / 2;
                let icon_y = btn.rect.y + (btn.rect.height - icon.height as i32) / 2;
                Self::draw_rgba_icon(target, stride, icon_x, icon_y, icon, tint);
            }

            // 分组逻辑分割线
            if btn.has_separator_after {
                let sep_x = btn.rect.right() + 4;
                let sep_top = container.y + 8;
                let sep_bottom = container.bottom() - 8;
                let sep_color = Color::rgb(226, 228, 232);
                for sy in sep_top..sep_bottom {
                    Self::set_pixel_bgra(target, stride, sep_x, sy, sep_color);
                }
            }
        }
    }

    /// 渲染笔触与颜色属性副工具条（柔和乳白悬浮条，排布粗细圆形、填充模式切换、分割线与 5 种预置柔和色块）
    pub fn render_property_bar(
        target: &mut [u8],
        width: u32,
        height: u32,
        container: Rect,
        buttons: &[PropertyBarButton],
        current_width: u32,
        fill_mode: bool,
        current_color: Color,
        hover_action: Option<PropertyBarAction>,
    ) {
        let stride = width as usize;

        // 1. 绘制底层柔和悬浮微阴影
        let shadow_rect1 = Rect::new(container.x, container.y + 2, container.width, container.height);
        Self::draw_rounded_rect(target, width, height, shadow_rect1, 6, Color::rgba(0, 0, 0, 12));
        let shadow_rect2 = Rect::new(container.x, container.y + 1, container.width, container.height);
        Self::draw_rounded_rect(target, width, height, shadow_rect2, 6, Color::rgba(0, 0, 0, 18));

        // 2. 绘制乳白色主背景卡片
        Self::draw_rounded_rect(target, width, height, container, 6, Color::rgb(250, 249, 246));

        // 3. 绘制 1px 极细微深边缘线
        Self::draw_rounded_rect_outline(target, width, height, container, 6, Color::rgba(0, 0, 0, 25));

        // 4. 逐个绘制各属性按钮与分割线
        for btn in buttons {
            let is_hover = hover_action == Some(btn.id);
            let is_active = match btn.id {
                PropertyBarAction::SetWidth(w) => w == current_width,
                PropertyBarAction::ToggleFill => fill_mode,
                PropertyBarAction::SetColor(c) => c == current_color,
            };

            // 绘制按钮悬浮与选中高亮背景胶囊
            let pill_rect = Rect::new(btn.rect.x, btn.rect.y, btn.rect.width, btn.rect.height);
            if is_active {
                Self::draw_rounded_rect(
                    target,
                    width,
                    height,
                    pill_rect,
                    4,
                    Color::rgba(46, 111, 64, 30),
                );
                Self::draw_rounded_rect_outline(
                    target,
                    width,
                    height,
                    pill_rect,
                    4,
                    Color::rgba(46, 111, 64, 80),
                );
            } else if is_hover {
                Self::draw_rounded_rect(
                    target,
                    width,
                    height,
                    pill_rect,
                    4,
                    Color::rgba(0, 0, 0, 16),
                );
            }

            let cx = btn.rect.x + btn.rect.width / 2;
            let cy = btn.rect.y + btn.rect.height / 2;

            match btn.id {
                PropertyBarAction::SetWidth(w) => {
                    let dot_radius = match w {
                        3 => 2.0,
                        5 => 3.5,
                        _ => 5.5,
                    };
                    let dot_color = if is_active {
                        Color::rgb(46, 111, 64)
                    } else if is_hover {
                        Color::rgb(60, 65, 70)
                    } else {
                        Color::rgb(110, 115, 120)
                    };
                    Self::draw_filled_circle(target, stride, cx, cy, dot_radius, dot_color);
                }
                PropertyBarAction::ToggleFill => {
                    // 外正方形边框 (13x13 像素正方形)
                    let outer_size = 13;
                    let outer_box = Rect::new(cx - outer_size / 2, cy - outer_size / 2, outer_size, outer_size);
                    let border_c = if is_active {
                        Color::rgb(46, 111, 64)
                    } else if is_hover {
                        Color::rgb(60, 65, 70)
                    } else {
                        Color::rgb(120, 125, 130)
                    };
                    Self::draw_rect_outline(target, width, height, outer_box, border_c, 1);

                    // 内部实心正方形色块表示填充 (7x7 像素正方形)
                    let inner_size = 7;
                    let inner_box = Rect::new(cx - inner_size / 2, cy - inner_size / 2, inner_size, inner_size);
                    let inner_c = if is_active {
                        current_color
                    } else {
                        Color::rgba(140, 145, 150, 180)
                    };
                    Self::draw_filled_rect(target, width, height, inner_box, inner_c);
                }
                PropertyBarAction::SetColor(color) => {
                    // 柔和纯圆抗锯齿色块 (半径 6.0，直径 12px 纯圆)
                    Self::draw_filled_circle(target, stride, cx, cy, 6.0, color);

                    if is_active {
                        // 选中时环绕同色柔和聚焦外环 (平滑抗锯齿细环)
                        Self::draw_circle_outline(target, stride, cx, cy, 8.5, color, 1.5);
                    }
                }
            }

            // 若按钮后带有分割线
            if btn.has_separator_after {
                let sep_x = btn.rect.right() + PropertyBar::SEPARATOR_WIDTH / 2;
                let sep_top = container.y + 6;
                let sep_bottom = container.bottom() - 6;
                let sep_color = Color::rgb(226, 228, 232);
                for sy in sep_top..sep_bottom {
                    Self::set_pixel_bgra(target, stride, sep_x, sy, sep_color);
                }
            }
        }
    }

    /// 渲染取色放大镜卡片底座与高精像素网格预览 (乳白色微圆角底座，无边距顶栏图像)
    pub fn render_loupe(
        target: &mut [u8],
        width: u32,
        height: u32,
        loupe_rect: Rect,
        cursor: Point,
        source: &ScreenBuffer,
    ) {
        let stride = width as usize;

        // 1. 卡片外层微阴影（与 toolbar 保持一致）
        let shadow1 = Rect::new(loupe_rect.x, loupe_rect.y + 2, loupe_rect.width, loupe_rect.height);
        Self::draw_rounded_rect(target, width, height, shadow1, 8, Color::rgba(0, 0, 0, 14));
        let shadow2 = Rect::new(loupe_rect.x, loupe_rect.y + 1, loupe_rect.width, loupe_rect.height);
        Self::draw_rounded_rect(target, width, height, shadow2, 8, Color::rgba(0, 0, 0, 22));

        // 2. 8px 圆角卡片主体：与 bar 一致的乳白色背景 (Milk White: #FAF9F6)
        let bg_color = Color::rgb(250, 249, 246);
        let border_color = Color::rgb(222, 224, 228);
        Self::draw_rounded_rect(target, width, height, loupe_rect, 8, bg_color);

        // 3. 上方：鼠标点放大的图像 (占满顶部无边距：23 列 x 13 行，8x8 网格，尺寸 184x104)
        let grid_cols = 23;
        let grid_rows = 13;
        let cell_size = 8;
        let grid_h = grid_rows * cell_size; // 104
        let start_x = loupe_rect.x;
        let start_y = loupe_rect.y;

        let half_w = grid_cols / 2; // 11
        let half_h = grid_rows / 2; // 6
        let radius = 8;

        for ry in 0..grid_rows {
            for rx in 0..grid_cols {
                let cell_x = start_x + rx * cell_size;
                let cell_y = start_y + ry * cell_size;

                let src_x = cursor.x - half_w + rx;
                let src_y = cursor.y - half_h + ry;
                let c = source.get_pixel(src_x, src_y);

                // 逐像素填充单元格，顶部左右两角做 8px 圆角裁剪，使图像无缝嵌合在卡片顶角内
                for cy in 0..cell_size {
                    let py = cell_y + cy;
                    if py < 0 || py >= height as i32 {
                        continue;
                    }
                    for cx in 0..cell_size {
                        let px = cell_x + cx;
                        if px < 0 || px >= width as i32 {
                            continue;
                        }

                        // 左上圆角剔除
                        if px < loupe_rect.x + radius && py < loupe_rect.y + radius {
                            let dx = (loupe_rect.x + radius - 1 - px) as f32;
                            let dy = (loupe_rect.y + radius - 1 - py) as f32;
                            if dx * dx + dy * dy > (radius * radius) as f32 {
                                continue;
                            }
                        }
                        // 右上圆角剔除
                        if px >= loupe_rect.right() - radius && py < loupe_rect.y + radius {
                            let dx = (px - (loupe_rect.right() - radius)) as f32;
                            let dy = (loupe_rect.y + radius - 1 - py) as f32;
                            if dx * dx + dy * dy > (radius * radius) as f32 {
                                continue;
                            }
                        }

                        Self::set_pixel_bgra(target, stride, px, py, c);
                    }
                }
            }
        }

        // 中心采样点：红色准星框与中心采样微点
        let center_box_x = start_x + half_w * cell_size;
        let center_box_y = start_y + half_h * cell_size;
        let center_box = Rect::new(center_box_x, center_box_y, cell_size, cell_size);
        Self::draw_rect_outline(target, width, height, center_box, Color::rgb(239, 68, 68), 1);
        Self::draw_filled_rect(
            target,
            width,
            height,
            Rect::new(center_box_x + 3, center_box_y + 3, 2, 2),
            Color::rgb(239, 68, 68),
        );

        // 图像与下方信息区的水平分割细线
        let sep_y = start_y + grid_h;
        for sx in loupe_rect.x..loupe_rect.right() {
            Self::set_pixel_bgra(target, stride, sx, sep_y, border_color);
        }

        // 4. 下方：颜色值预览色块 (12x12 方块，在颜色文字行的左侧)
        let (center_c, _) = crate::core::loupe::Loupe::sample_center_color(source, cursor);
        let swatch_rect = Rect::new(loupe_rect.x + 12, loupe_rect.y + 135, 12, 12);
        Self::draw_filled_rect(target, width, height, swatch_rect, center_c);
        Self::draw_rect_outline(target, width, height, swatch_rect, Color::rgb(209, 213, 219), 1);

        // 5. 整体卡片外边框 (描画在最上层覆盖边缘)
        Self::draw_rounded_rect_outline(target, width, height, loupe_rect, 8, border_color);
    }

    /// 绘制现代精致矢量摄影机图标 (用于录屏切换按钮)
    pub fn draw_vector_camera_icon(
        target: &mut [u8],
        width: u32,
        cx: i32,
        cy: i32,
        color: Color,
    ) {
        let stride = width as usize;
        // 机身：圆角矩形 12x10
        let body = Rect::new(cx - 7, cy - 5, 11, 10);
        Self::draw_rounded_rect(target, width, width, body, 2, color);

        // 镜头：右侧小梯形/三角
        let x1 = cx + 5;
        let x2 = cx + 9;
        let top_y1 = cy - 3;
        let top_y2 = cy - 5;
        let bot_y1 = cy + 3;
        let bot_y2 = cy + 5;

        for x in x1..=x2 {
            let t = (x - x1) as f32 / (x2 - x1).max(1) as f32;
            let y_start = (top_y1 as f32 * (1.0 - t) + top_y2 as f32 * t).round() as i32;
            let y_end = (bot_y1 as f32 * (1.0 - t) + bot_y2 as f32 * t).round() as i32;
            for y in y_start..=y_end {
                Self::set_pixel_bgra(target, stride, x, y, color);
            }
        }
    }

    /// 渲染录屏准备浮条（乳白质感、药丸按钮底色）
    pub fn render_record_standby_bar(
        target: &mut [u8],
        width: u32,
        height: u32,
        container: Rect,
        buttons: &[RecordBarButton],
        hover_action: Option<RecordBarAction>,
    ) {
        let stride = width as usize;

        // 1. 底层微阴影
        let shadow1 = Rect::new(container.x, container.y + 2, container.width, container.height);
        Self::draw_rounded_rect(target, width, height, shadow1, 8, Color::rgba(0, 0, 0, 14));
        let shadow2 = Rect::new(container.x, container.y + 1, container.width, container.height);
        Self::draw_rounded_rect(target, width, height, shadow2, 8, Color::rgba(0, 0, 0, 22));

        // 2. 乳白色主体卡片
        let bg_color = Color::rgb(250, 249, 246);
        let border_color = Color::rgb(222, 224, 228);
        Self::draw_rounded_rect(target, width, height, container, 8, bg_color);
        Self::draw_rounded_rect_outline(target, width, height, container, 8, border_color);

        // 3. 逐个渲染按钮底胶囊
        for btn in buttons {
            let is_hover = hover_action == Some(btn.id);
            let pill_rect = Rect::new(
                btn.rect.x + 2,
                btn.rect.y + 2,
                btn.rect.width - 4,
                btn.rect.height - 4,
            );

            if btn.id == RecordBarAction::StartRecord {
                // 开始录制大按钮：红色药丸高亮
                let start_bg = if is_hover {
                    Color::rgb(235, 60, 75)
                } else {
                    Color::rgb(220, 53, 69)
                };
                Self::draw_rounded_rect(target, width, height, pill_rect, 6, start_bg);
            } else if btn.is_active {
                // 激活态（如麦克风开、系统音开）：浅草木绿胶囊
                let active_bg = if is_hover {
                    Color::rgba(46, 111, 64, 50)
                } else {
                    Color::rgba(46, 111, 64, 30)
                };
                Self::draw_rounded_rect(target, width, height, pill_rect, 5, active_bg);
            } else if is_hover {
                Self::draw_rounded_rect(target, width, height, pill_rect, 5, Color::rgba(0, 0, 0, 16));
            }

            // 分割线
            if btn.has_separator_after {
                let sep_x = btn.rect.right() + 4;
                let sep_top = container.y + 8;
                let sep_bottom = container.bottom() - 8;
                let sep_color = Color::rgb(226, 228, 232);
                for sy in sep_top..sep_bottom {
                    Self::set_pixel_bgra(target, stride, sep_x, sy, sep_color);
                }
            }
        }
    }

    /// 渲染录屏中微型控制 HUD
    pub fn render_recording_hud(
        target: &mut [u8],
        width: u32,
        height: u32,
        container: Rect,
        buttons: &[RecordBarButton],
        timer_rect: Rect,
        hover_action: Option<RecordBarAction>,
    ) {
        // 1. 底层微阴影
        let shadow = Rect::new(container.x, container.y + 2, container.width, container.height);
        Self::draw_rounded_rect(target, width, height, shadow, 8, Color::rgba(0, 0, 0, 18));

        // 2. 深色沉浸式 HUD 主体背景 (高级灰黑 #202124)
        let hud_bg = Color::rgb(32, 33, 36);
        let border_c = Color::rgb(60, 64, 67);
        Self::draw_rounded_rect(target, width, height, container, 8, hud_bg);
        Self::draw_rounded_rect_outline(target, width, height, container, 8, border_c);

        // 3. 计时器区域（左侧深红圆点指示灯）
        let dot_cx = timer_rect.x + 10;
        let dot_cy = timer_rect.y + timer_rect.height / 2;
        Self::draw_filled_circle(target, width as usize, dot_cx, dot_cy, 3.5, Color::rgb(239, 68, 68));

        // 4. 按钮胶囊渲染
        for btn in buttons {
            let is_hover = hover_action == Some(btn.id);
            let pill_rect = Rect::new(
                btn.rect.x + 1,
                btn.rect.y + 2,
                btn.rect.width - 2,
                btn.rect.height - 4,
            );

            if btn.id == RecordBarAction::StopRecord {
                // 完成停止按钮：绿色打勾胶囊
                let stop_c = if is_hover {
                    Color::rgb(52, 168, 83)
                } else {
                    Color::rgb(46, 140, 72)
                };
                Self::draw_rounded_rect(target, width, height, pill_rect, 5, stop_c);
            } else if is_hover {
                Self::draw_rounded_rect(target, width, height, pill_rect, 5, Color::rgba(255, 255, 255, 30));
            }
        }
    }

    /// 渲染录制中的呼吸闪烁边框 (绘制在选区外侧 3px 包围圈，保证录制区域内零遮挡、导出的视频文件零红边污染)
    pub fn draw_recording_border(
        target: &mut [u8],
        width: u32,
        height: u32,
        rect: Rect,
        is_flash_on: bool,
    ) {
        let border_color = if is_flash_on {
            Color::rgb(239, 68, 68) // 亮红
        } else {
            Color::rgb(180, 40, 40) // 暗红
        };
        let outer_rect = Rect::new(
            (rect.x - 3).max(0),
            (rect.y - 3).max(0),
            (rect.width + 6).min(width as i32),
            (rect.height + 6).min(height as i32),
        );
        Self::draw_rect_outline(target, width, height, outer_rect, border_color, 3);
    }

    /// 渲染倒计时大圆盘与数字指示 (3, 2, 1)
    pub fn render_countdown(
        target: &mut [u8],
        width: u32,
        _height: u32,
        selection: Rect,
    ) {
        let stride = width as usize;
        let cx = selection.x + selection.width / 2;
        let cy = selection.y + selection.height / 2;

        // 半透明黑色遮罩圆盘
        Self::draw_filled_circle(target, stride, cx, cy, 48.0, Color::rgba(0, 0, 0, 160));
        Self::draw_circle_outline(target, stride, cx, cy, 48.0, Color::rgba(255, 255, 255, 200), 2.5);
    }
}
