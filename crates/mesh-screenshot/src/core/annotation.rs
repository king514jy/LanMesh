use crate::core::geometry::{Point, Rect};
use crate::pal::traits::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationTool {
    Rect,
    Ellipse,
    Arrow,
    Pen,
    Mosaic,
    Text,
}

#[derive(Debug, Clone)]
pub enum Shape {
    Rect {
        rect: Rect,
        color: Color,
        line_width: u32,
        fill: bool,
    },
    Ellipse {
        rect: Rect,
        color: Color,
        line_width: u32,
        fill: bool,
    },
    Arrow {
        start: Point,
        end: Point,
        color: Color,
        line_width: u32,
    },
    Pen {
        points: Vec<Point>,
        color: Color,
        line_width: u32,
    },
    Mosaic {
        rect: Rect,
        block_size: u32,
    },
    Text {
        position: Point,
        text: String,
        color: Color,
        font_size: u32,
    },
}

#[derive(Debug, Clone)]
pub struct AnnotationManager {
    pub shapes: Vec<Shape>,
    pub active_tool: Option<AnnotationTool>,
    pub current_color: Color,
    pub current_width: u32,
    pub fill_mode: bool,
    pub preview_shape: Option<Shape>,
}

impl Default for AnnotationManager {
    fn default() -> Self {
        Self {
            shapes: Vec::new(),
            active_tool: None,
            current_color: Color::rgb(240, 92, 106), // 默认柔和红
            current_width: 3,
            fill_mode: false, // 默认描边边框
            preview_shape: None,
        }
    }
}

impl AnnotationManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn select_tool(&mut self, tool: AnnotationTool) {
        if self.active_tool == Some(tool) {
            // 再次点击同个工具则取消选中
            self.active_tool = None;
        } else {
            self.active_tool = Some(tool);
        }
        self.preview_shape = None;
    }

    pub fn commit_shape(&mut self, shape: Shape) {
        self.shapes.push(shape);
        self.preview_shape = None;
    }

    pub fn undo(&mut self) -> bool {
        if self.shapes.pop().is_some() {
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.shapes.clear();
        self.preview_shape = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.shapes.is_empty()
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_annotation_undo_stack() {
        let mut mgr = AnnotationManager::new();
        assert!(!mgr.can_undo());

        mgr.commit_shape(Shape::Rect {
            rect: Rect::new(0, 0, 10, 10),
            color: Color::RED,
            line_width: 2,
            fill: false,
        });
        assert!(mgr.can_undo());
        assert_eq!(mgr.shapes.len(), 1);

        mgr.commit_shape(Shape::Arrow {
            start: Point::new(0, 0),
            end: Point::new(20, 20),
            color: Color::BLUE,
            line_width: 2,
        });
        assert_eq!(mgr.shapes.len(), 2);

        // Undo Arrow
        assert!(mgr.undo());
        assert_eq!(mgr.shapes.len(), 1);

        // Undo Rect
        assert!(mgr.undo());
        assert_eq!(mgr.shapes.len(), 0);
        assert!(!mgr.can_undo());
    }

    #[test]
    fn test_tool_toggle() {
        let mut mgr = AnnotationManager::new();
        assert_eq!(mgr.active_tool, None);

        mgr.select_tool(AnnotationTool::Arrow);
        assert_eq!(mgr.active_tool, Some(AnnotationTool::Arrow));

        // Clicking same tool toggles it off
        mgr.select_tool(AnnotationTool::Arrow);
        assert_eq!(mgr.active_tool, None);
    }
}
