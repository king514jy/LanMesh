use crate::core::annotation::Shape;
use crate::core::geometry::{Point, Rect, ResizeHandle};
use crate::pal::traits::Color;

/// 图元控制手柄类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeHandle {
    /// 8 方位拉伸控制点（矩形、椭圆、文本、马赛克、笔画）
    Resize(ResizeHandle),
    /// 箭头起点控制手柄
    ArrowStart,
    /// 箭头终点控制手柄
    ArrowEnd,
    /// 图元整体主体（用于平移拖拽）
    Body,
}

/// 正在执行的图元交互动作
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShapeAction {
    #[default]
    Idle,
    HoveringHandle(ShapeHandle),
    HoveringBody,
    Dragging(ShapeHandle),
}

/// 涂鸦图元独立交互编辑层
#[derive(Debug, Clone, Default)]
pub struct AnnotationEditor {
    /// 当前选中的图元在 shapes 中的索引
    pub selected_index: Option<usize>,
    /// 当前交互动作（悬浮、拖拽、闲置）
    pub action: ShapeAction,
    /// 拖拽起点坐标
    pub drag_start: Point,
    /// 拖拽开始时图元的原始快照（用于增量形变计算）
    pub original_shape: Option<Shape>,
}

impl AnnotationEditor {
    pub fn new() -> Self {
        Self::default()
    }

    /// 清空选中状态
    pub fn deselect(&mut self) {
        self.selected_index = None;
        self.action = ShapeAction::Idle;
        self.original_shape = None;
    }

    /// 选中指定索引的图元
    pub fn select(&mut self, index: usize) {
        self.selected_index = Some(index);
        self.action = ShapeAction::Idle;
        self.original_shape = None;
    }

    /// 判断当前是否选中了某个图元
    pub fn is_selected(&self) -> bool {
        self.selected_index.is_some()
    }

    /// 计算任意图元的外接最小矩形包围盒（Bounding Box）
    pub fn calculate_bounding_box(
        shape: &Shape,
        text_measurer: impl Fn(&str, u32) -> (i32, i32),
    ) -> Rect {
        match shape {
            Shape::Rect { rect, .. } => *rect,
            Shape::Ellipse { rect, .. } => *rect,
            Shape::Mosaic { rect, .. } => *rect,
            Shape::Arrow { start, end, line_width, .. } => {
                let pad = ((*line_width as i32) / 2 + 12).max(10);
                let x = start.x.min(end.x) - pad;
                let y = start.y.min(end.y) - pad;
                let w = (start.x - end.x).abs() + pad * 2;
                let h = (start.y - end.y).abs() + pad * 2;
                Rect::new(x, y, w, h)
            }
            Shape::Pen { points, line_width, .. } => {
                if points.is_empty() {
                    return Rect::default();
                }
                let mut min_x = points[0].x;
                let mut max_x = points[0].x;
                let mut min_y = points[0].y;
                let mut max_y = points[0].y;
                for p in points {
                    min_x = min_x.min(p.x);
                    max_x = max_x.max(p.x);
                    min_y = min_y.min(p.y);
                    max_y = max_y.max(p.y);
                }
                let pad = ((*line_width as i32) / 2 + 4).max(4);
                Rect::new(
                    min_x - pad,
                    min_y - pad,
                    (max_x - min_x) + pad * 2,
                    (max_y - min_y) + pad * 2,
                )
            }
            Shape::Text { position, text, font_size, .. } => {
                let (tw, th) = text_measurer(text, *font_size);
                Rect::new(position.x - 4, position.y - 2, tw + 8, th + 4)
            }
        }
    }

    /// 检测当前选中的图元手柄是否被光标命中
    pub fn hit_test_handle(
        &self,
        shapes: &[Shape],
        cursor: Point,
        radius: i32,
        text_measurer: impl Fn(&str, u32) -> (i32, i32),
    ) -> Option<ShapeHandle> {
        let idx = self.selected_index?;
        let shape = shapes.get(idx)?;
        let radius_sq = (radius as i64) * (radius as i64);

        match shape {
            Shape::Arrow { start, end, .. } => {
                if start.distance_sq(&cursor) <= radius_sq {
                    return Some(ShapeHandle::ArrowStart);
                }
                if end.distance_sq(&cursor) <= radius_sq {
                    return Some(ShapeHandle::ArrowEnd);
                }
            }
            _ => {
                let bbox = Self::calculate_bounding_box(shape, &text_measurer);
                let adorn_rect = Rect::new(bbox.x - 3, bbox.y - 3, bbox.width + 6, bbox.height + 6);
                for (handle, pt) in adorn_rect.get_handles() {
                    if pt.distance_sq(&cursor) <= radius_sq {
                        return Some(ShapeHandle::Resize(handle));
                    }
                }
            }
        }

        // 若未命中周边控点，检测是否命中图元内部（用于整体平移）
        if Self::hit_test_shape(shape, cursor, &text_measurer) {
            return Some(ShapeHandle::Body);
        }

        None
    }

    /// 检测指定点是否命中了某个图元
    pub fn hit_test_shape(
        shape: &Shape,
        p: Point,
        text_measurer: impl Fn(&str, u32) -> (i32, i32),
    ) -> bool {
        match shape {
            Shape::Rect { rect, fill, line_width, .. } => {
                if *fill {
                    rect.contains_point(p)
                } else {
                    let outer = Rect::new(
                        rect.x - (*line_width as i32) - 4,
                        rect.y - (*line_width as i32) - 4,
                        rect.width + (*line_width as i32) * 2 + 8,
                        rect.height + (*line_width as i32) * 2 + 8,
                    );
                    outer.contains_point(p)
                }
            }
            Shape::Ellipse { rect, .. } => {
                let pad = 6;
                let outer = Rect::new(rect.x - pad, rect.y - pad, rect.width + pad * 2, rect.height + pad * 2);
                outer.contains_point(p)
            }
            Shape::Arrow { start, end, .. } => {
                Self::distance_to_segment(p, *start, *end) <= 10.0
            }
            Shape::Pen { points, line_width, .. } => {
                let tol = ((*line_width as f32) / 2.0 + 6.0).max(8.0);
                for window in points.windows(2) {
                    if Self::distance_to_segment(p, window[0], window[1]) <= tol {
                        return true;
                    }
                }
                false
            }
            Shape::Mosaic { rect, .. } => rect.contains_point(p),
            Shape::Text { position, text, font_size, .. } => {
                let (tw, th) = text_measurer(text, *font_size);
                let bbox = Rect::new(position.x - 4, position.y - 2, tw + 8, th + 4);
                bbox.contains_point(p)
            }
        }
    }

    /// 从顶层到底层寻找被光标命中的图元索引
    pub fn find_hit_shape_index(
        shapes: &[Shape],
        cursor: Point,
        text_measurer: impl Fn(&str, u32) -> (i32, i32),
    ) -> Option<usize> {
        for (i, shape) in shapes.iter().enumerate().rev() {
            if Self::hit_test_shape(shape, cursor, &text_measurer) {
                return Some(i);
            }
        }
        None
    }

    /// 计算点到线段的最短欧几里得距离
    pub fn distance_to_segment(p: Point, p1: Point, p2: Point) -> f32 {
        let vx = (p2.x - p1.x) as f32;
        let vy = (p2.y - p1.y) as f32;
        let len_sq = vx * vx + vy * vy;
        if len_sq < 0.0001 {
            let dx = (p.x - p1.x) as f32;
            let dy = (p.y - p1.y) as f32;
            return (dx * dx + dy * dy).sqrt();
        }
        let ux = (p.x - p1.x) as f32;
        let uy = (p.y - p1.y) as f32;
        let t = ((ux * vx + uy * vy) / len_sq).clamp(0.0, 1.0);
        let cx = (p1.x as f32) + t * vx;
        let cy = (p1.y as f32) + t * vy;
        let dx = (p.x as f32) - cx;
        let dy = (p.y as f32) - cy;
        (dx * dx + dy * dy).sqrt()
    }

    /// 开始手柄拖拽形变或整体平移
    pub fn start_dragging(&mut self, handle: ShapeHandle, cursor: Point, shape: Shape) {
        self.action = ShapeAction::Dragging(handle);
        self.drag_start = cursor;
        self.original_shape = Some(shape);
    }

    /// 应用实时拖拽更新（形变或整体平移）
    pub fn apply_drag(
        &self,
        cursor: Point,
        shape: &mut Shape,
        text_measurer: impl Fn(&str, u32) -> (i32, i32),
    ) {
        let orig = match &self.original_shape {
            Some(s) => s,
            None => return,
        };

        let handle = match self.action {
            ShapeAction::Dragging(h) => h,
            _ => return,
        };

        let dx = cursor.x - self.drag_start.x;
        let dy = cursor.y - self.drag_start.y;

        match handle {
            ShapeHandle::Body => {
                // 整体平移
                match (orig, shape) {
                    (Shape::Rect { rect, .. }, Shape::Rect { rect: target, .. }) => {
                        *target = Rect::new(rect.x + dx, rect.y + dy, rect.width, rect.height);
                    }
                    (Shape::Ellipse { rect, .. }, Shape::Ellipse { rect: target, .. }) => {
                        *target = Rect::new(rect.x + dx, rect.y + dy, rect.width, rect.height);
                    }
                    (Shape::Mosaic { rect, .. }, Shape::Mosaic { rect: target, .. }) => {
                        *target = Rect::new(rect.x + dx, rect.y + dy, rect.width, rect.height);
                    }
                    (Shape::Arrow { start, end, .. }, Shape::Arrow { start: ts, end: te, .. }) => {
                        *ts = Point::new(start.x + dx, start.y + dy);
                        *te = Point::new(end.x + dx, end.y + dy);
                    }
                    (Shape::Pen { points, .. }, Shape::Pen { points: target, .. }) => {
                        *target = points.iter().map(|p| Point::new(p.x + dx, p.y + dy)).collect();
                    }
                    (Shape::Text { position, .. }, Shape::Text { position: target, .. }) => {
                        *target = Point::new(position.x + dx, position.y + dy);
                    }
                    _ => {}
                }
            }
            ShapeHandle::ArrowStart => {
                if let Shape::Arrow { start, .. } = shape {
                    *start = cursor;
                }
            }
            ShapeHandle::ArrowEnd => {
                if let Shape::Arrow { end, .. } = shape {
                    *end = cursor;
                }
            }
            ShapeHandle::Resize(resize_handle) => {
                match (orig, shape) {
                    (Shape::Rect { rect, .. }, Shape::Rect { rect: target, .. }) => {
                        *target = rect.resize_by_handle(resize_handle, cursor);
                    }
                    (Shape::Ellipse { rect, .. }, Shape::Ellipse { rect: target, .. }) => {
                        *target = rect.resize_by_handle(resize_handle, cursor);
                    }
                    (Shape::Mosaic { rect, .. }, Shape::Mosaic { rect: target, .. }) => {
                        *target = rect.resize_by_handle(resize_handle, cursor);
                    }
                    (Shape::Text { position, font_size, .. }, Shape::Text { position: target_pos, font_size: target_fs, .. }) => {
                        let (tw, th) = text_measurer(&match orig { Shape::Text { text, .. } => text.clone(), _ => "".into() }, *font_size);
                        let bbox = Rect::new(position.x, position.y, tw, th);
                        let new_bbox = bbox.resize_by_handle(resize_handle, cursor);
                        *target_pos = Point::new(new_bbox.x, new_bbox.y);
                        // 根据拉伸高度自适应缩放字号（16, 24, 34）
                        if new_bbox.height < 20 {
                            *target_fs = 16;
                        } else if new_bbox.height < 30 {
                            *target_fs = 24;
                        } else {
                            *target_fs = 34;
                        }
                    }
                    (Shape::Pen { points, .. }, Shape::Pen { points: target, .. }) => {
                        let bbox = Self::calculate_bounding_box(orig, &text_measurer);
                        if bbox.width > 0 && bbox.height > 0 {
                            let new_bbox = bbox.resize_by_handle(resize_handle, cursor);
                            let scale_x = (new_bbox.width as f32) / (bbox.width as f32);
                            let scale_y = (new_bbox.height as f32) / (bbox.height as f32);
                            *target = points.iter().map(|p| {
                                let nx = new_bbox.x as f32 + ((p.x - bbox.x) as f32) * scale_x;
                                let ny = new_bbox.y as f32 + ((p.y - bbox.y) as f32) * scale_y;
                                Point::new(nx.round() as i32, ny.round() as i32)
                            }).collect();
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// 停止拖拽并提交
    pub fn end_dragging(&mut self) {
        if matches!(self.action, ShapeAction::Dragging(_)) {
            self.action = ShapeAction::Idle;
            self.original_shape = None;
        }
    }

    /// 从图元中提取出当前的属性信息（颜色、线宽/字号、填充模式）用于同步属性条高亮
    pub fn get_shape_properties(shape: &Shape) -> (Color, u32, bool) {
        match shape {
            Shape::Rect { color, line_width, fill, .. } => (*color, *line_width, *fill),
            Shape::Ellipse { color, line_width, fill, .. } => (*color, *line_width, *fill),
            Shape::Arrow { color, line_width, .. } => (*color, *line_width, false),
            Shape::Pen { color, line_width, .. } => (*color, *line_width, false),
            Shape::Mosaic { .. } => (Color::rgb(255, 255, 255), 8, false),
            Shape::Text { color, font_size, .. } => {
                let width_equiv = match font_size {
                    0..=16 => 3,
                    17..=26 => 5,
                    _ => 8,
                };
                (*color, width_equiv, false)
            }
        }
    }

    /// 将外部属性条修改的颜色应用到图元
    pub fn apply_color(shape: &mut Shape, color: Color) {
        match shape {
            Shape::Rect { color: c, .. } => *c = color,
            Shape::Ellipse { color: c, .. } => *c = color,
            Shape::Arrow { color: c, .. } => *c = color,
            Shape::Pen { color: c, .. } => *c = color,
            Shape::Text { color: c, .. } => *c = color,
            Shape::Mosaic { .. } => {}
        }
    }

    /// 将外部属性条修改的粗细应用到图元
    pub fn apply_width(shape: &mut Shape, width: u32) {
        match shape {
            Shape::Rect { line_width, .. } => *line_width = width,
            Shape::Ellipse { line_width, .. } => *line_width = width,
            Shape::Arrow { line_width, .. } => *line_width = width,
            Shape::Pen { line_width, .. } => *line_width = width,
            Shape::Text { font_size, .. } => {
                *font_size = match width {
                    0..=3 => 16,
                    4..=6 => 24,
                    _ => 34,
                };
            }
            Shape::Mosaic { .. } => {}
        }
    }

    /// 将外部属性条修改的填充模式应用到图元
    pub fn apply_fill(shape: &mut Shape, fill: bool) {
        match shape {
            Shape::Rect { fill: f, .. } => *f = fill,
            Shape::Ellipse { fill: f, .. } => *f = fill,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hit_test_rect() {
        let r = Rect::new(50, 50, 100, 100);
        let shape = Shape::Rect {
            rect: r,
            color: Color::rgb(255, 0, 0),
            line_width: 3,
            fill: true,
        };
        assert!(AnnotationEditor::hit_test_shape(&shape, Point::new(60, 60), |_, _| (0, 0)));
        assert!(!AnnotationEditor::hit_test_shape(&shape, Point::new(10, 10), |_, _| (0, 0)));
    }

    #[test]
    fn test_hit_test_arrow() {
        let shape = Shape::Arrow {
            start: Point::new(10, 10),
            end: Point::new(100, 10),
            color: Color::rgb(255, 0, 0),
            line_width: 4,
        };
        assert!(AnnotationEditor::hit_test_shape(&shape, Point::new(50, 12), |_, _| (0, 0)));
        assert!(!AnnotationEditor::hit_test_shape(&shape, Point::new(50, 30), |_, _| (0, 0)));
    }

    #[test]
    fn test_bounding_box_arrow() {
        let shape = Shape::Arrow {
            start: Point::new(50, 50),
            end: Point::new(150, 150),
            color: Color::rgb(0, 0, 0),
            line_width: 4,
        };
        let bbox = AnnotationEditor::calculate_bounding_box(&shape, |_, _| (0, 0));
        assert!(bbox.x <= 50);
        assert!(bbox.y <= 50);
        assert!(bbox.right() >= 150);
        assert!(bbox.bottom() >= 150);
    }
}
