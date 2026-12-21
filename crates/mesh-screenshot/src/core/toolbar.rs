use crate::core::annotation::AnnotationTool;
use crate::core::geometry::{Point, Rect};
use crate::pal::traits::Color;

pub const PRESET_COLORS: [Color; 5] = [
    Color::rgb(240, 92, 106), // 柔和红
    Color::rgb(245, 166, 35),  // 柔和橙黄
    Color::rgb(46, 184, 114),  // 柔和绿
    Color::rgb(75, 139, 245),  // 柔和蓝
    Color::rgb(60, 64, 67),    // 柔和深灰
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyBarAction {
    SetWidth(u32),
    ToggleFill,
    SetColor(Color),
}

#[derive(Debug, Clone)]
pub struct PropertyBarButton {
    pub id: PropertyBarAction,
    pub rect: Rect,
    pub tooltip: &'static str,
    pub has_separator_after: bool,
}

pub struct PropertyBar;

impl PropertyBar {
    pub const BUTTON_WIDTH: i32 = 24;
    pub const BUTTON_HEIGHT: i32 = 24;
    pub const PADDING: i32 = 4;
    pub const SEPARATOR_WIDTH: i32 = 8;

    pub fn should_show(tool: Option<AnnotationTool>) -> bool {
        matches!(
            tool,
            Some(
                AnnotationTool::Rect
                    | AnnotationTool::Ellipse
                    | AnnotationTool::Pen
                    | AnnotationTool::Arrow
                    | AnnotationTool::Text
            )
        )
    }

    pub fn layout_property_bar(
        toolbar_container: Rect,
        screen_w: i32,
        screen_h: i32,
        active_tool: Option<AnnotationTool>,
    ) -> (Rect, Vec<PropertyBarButton>) {
        let has_fill = matches!(active_tool, Some(AnnotationTool::Rect | AnnotationTool::Ellipse));

        let (tip_small, tip_mid, tip_large) = if matches!(active_tool, Some(AnnotationTool::Text)) {
            ("小字号", "中字号", "大字号")
        } else if matches!(active_tool, Some(AnnotationTool::Arrow)) {
            ("小箭头", "中箭头", "大箭头")
        } else {
            ("细线", "中线", "粗线")
        };

        let mut items: Vec<(PropertyBarAction, &'static str, bool)> = vec![
            (PropertyBarAction::SetWidth(3), tip_small, false),
            (PropertyBarAction::SetWidth(5), tip_mid, false),
            (PropertyBarAction::SetWidth(8), tip_large, !has_fill),
        ];

        if has_fill {
            items.push((PropertyBarAction::ToggleFill, "填充", true));
        }

        items.extend_from_slice(&[
            (PropertyBarAction::SetColor(PRESET_COLORS[0]), "红色", false),
            (PropertyBarAction::SetColor(PRESET_COLORS[1]), "橙色", false),
            (PropertyBarAction::SetColor(PRESET_COLORS[2]), "绿色", false),
            (PropertyBarAction::SetColor(PRESET_COLORS[3]), "蓝色", false),
            (PropertyBarAction::SetColor(PRESET_COLORS[4]), "灰色", false),
        ]);

        let total_btn = items.len() as i32;
        let num_separators = items.iter().filter(|(_, _, sep)| *sep).count() as i32;
        let bar_w = total_btn * Self::BUTTON_WIDTH
            + (total_btn + 1) * Self::PADDING
            + num_separators * Self::SEPARATOR_WIDTH;
        let bar_h = Self::BUTTON_HEIGHT + Self::PADDING * 2;

        let mut x = toolbar_container.x;
        let mut y = toolbar_container.bottom() + 6;

        // 如果下方空间不够，放于主工具条上方
        if y + bar_h > screen_h - 4 {
            y = toolbar_container.y - bar_h - 6;
        }

        if x < 4 {
            x = 4;
        }
        if x + bar_w > screen_w - 4 {
            x = screen_w - bar_w - 4;
        }

        let container = Rect::new(x, y, bar_w, bar_h);
        let mut buttons = Vec::with_capacity(items.len());
        let mut btn_x = x + Self::PADDING;
        let btn_y = y + Self::PADDING;

        for (action, tip, has_sep) in items {
            let btn_rect = Rect::new(btn_x, btn_y, Self::BUTTON_WIDTH, Self::BUTTON_HEIGHT);
            buttons.push(PropertyBarButton {
                id: action,
                rect: btn_rect,
                tooltip: tip,
                has_separator_after: has_sep,
            });

            btn_x += Self::BUTTON_WIDTH + Self::PADDING;
            if has_sep {
                btn_x += Self::SEPARATOR_WIDTH;
            }
        }

        (container, buttons)
    }

    pub fn hit_test(buttons: &[PropertyBarButton], p: Point) -> Option<PropertyBarAction> {
        for btn in buttons {
            if btn.rect.contains_point(p) {
                return Some(btn.id);
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    SelectTool(AnnotationTool),
    Undo,
    Ocr,
    Translate,
    Pin,
    Record,
    Save,
    Cancel,
    Done,
}

#[derive(Debug, Clone)]
pub struct ToolbarButton {
    pub id: ToolbarAction,
    pub icon_text: &'static str,
    pub tooltip: &'static str,
    pub rect: Rect,
    pub has_separator_after: bool,
}

pub struct Toolbar;

impl Toolbar {
    pub const BUTTON_WIDTH: i32 = 32;
    pub const BUTTON_HEIGHT: i32 = 30;
    pub const PADDING: i32 = 5;
    pub const SEPARATOR_WIDTH: i32 = 8;

    /// 布局工具条各按钮矩形，返回整条工具条包围矩形与各按钮
    pub fn layout_toolbar(
        selection: Rect,
        screen_w: i32,
        screen_h: i32,
        has_undo: bool,
    ) -> (Rect, Vec<ToolbarButton>) {
        let items: Vec<(ToolbarAction, &'static str, &'static str, bool)> = vec![
            (ToolbarAction::SelectTool(AnnotationTool::Rect), "矩形", "矩形", false),
            (ToolbarAction::SelectTool(AnnotationTool::Ellipse), "椭圆", "圆形", false),
            (ToolbarAction::SelectTool(AnnotationTool::Arrow), "箭头", "箭头", false),
            (ToolbarAction::SelectTool(AnnotationTool::Pen), "画笔", "涂鸦", false),
            (ToolbarAction::SelectTool(AnnotationTool::Mosaic), "马赛克", "马赛克", false),
            (ToolbarAction::SelectTool(AnnotationTool::Text), "文字", "文本", true), // 绘图组结束，添加分割线
            (ToolbarAction::Undo, "撤销", "撤销", false),
            (ToolbarAction::Ocr, "识图", "提取文字", false),
            (ToolbarAction::Translate, "翻译", "划词翻译", false),
            (ToolbarAction::Pin, "贴图", "贴图", false),
            (ToolbarAction::Record, "录屏", "屏幕录制", true), // 工具组结束，添加分割线
            (ToolbarAction::Save, "保存", "保存", false),
            (ToolbarAction::Cancel, "取消", "退出", false),
            (ToolbarAction::Done, "完成", "完成", false),
        ];

        let total_btn = items.len() as i32;
        let num_separators = items.iter().filter(|(_, _, _, sep)| *sep).count() as i32;
        let toolbar_w = total_btn * Self::BUTTON_WIDTH
            + (total_btn + 1) * Self::PADDING
            + num_separators * Self::SEPARATOR_WIDTH;
        let toolbar_h = Self::BUTTON_HEIGHT + Self::PADDING * 2;

        // 优先靠在选区右下角外部
        let mut x = selection.right() - toolbar_w;
        let mut y = selection.bottom() + 8;

        // 边界调整
        if x < 4 {
            x = 4;
        }
        if x + toolbar_w > screen_w - 4 {
            x = screen_w - toolbar_w - 4;
        }

        // 如果下方空间不足，放在选区上方
        if y + toolbar_h > screen_h - 4 {
            y = selection.y - toolbar_h - 8;
            // 如果上方也不足，只能放在选区内部下边缘
            if y < 4 {
                y = selection.bottom() - toolbar_h - 8;
            }
        }

        let container_rect = Rect::new(x, y, toolbar_w, toolbar_h);

        let mut buttons = Vec::with_capacity(items.len());
        let mut btn_x = x + Self::PADDING;
        let btn_y = y + Self::PADDING;

        for (action, icon, tip, has_sep) in items {
            let _ = has_undo;
            let btn_rect = Rect::new(btn_x, btn_y, Self::BUTTON_WIDTH, Self::BUTTON_HEIGHT);
            buttons.push(ToolbarButton {
                id: action,
                icon_text: icon,
                tooltip: tip,
                rect: btn_rect,
                has_separator_after: has_sep,
            });

            btn_x += Self::BUTTON_WIDTH + Self::PADDING;
            if has_sep {
                btn_x += Self::SEPARATOR_WIDTH;
            }
        }

        (container_rect, buttons)
    }

    /// 检测鼠标点击命中了哪个工具条按钮
    pub fn hit_test(buttons: &[ToolbarButton], p: Point) -> Option<ToolbarAction> {
        for btn in buttons {
            if btn.rect.contains_point(p) {
                return Some(btn.id);
            }
        }
        None
    }
}

/// 录屏控制浮条交互动作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordBarAction {
    ToggleMic,
    ToggleSpeaker,
    ToggleGif,
    BackToCapture,
    StartRecord,
    PauseResume,
    StopRecord,
    CancelRecord,
}

#[derive(Debug, Clone)]
pub struct RecordBarButton {
    pub id: RecordBarAction,
    pub label: &'static str,
    pub tooltip: &'static str,
    pub rect: Rect,
    pub is_active: bool,
    pub has_separator_after: bool,
}

pub struct RecordToolbar;

impl RecordToolbar {
    pub const BUTTON_HEIGHT: i32 = 30;
    pub const PADDING: i32 = 6;
    pub const SEPARATOR_WIDTH: i32 = 8;

    /// 布局录屏准备浮条（麦克风开关、系统扬声器开关、格式切换、返回、开始录制）
    pub fn layout_standby_bar(
        selection: Rect,
        screen_w: i32,
        screen_h: i32,
        mic_on: bool,
        speaker_on: bool,
        is_gif: bool,
    ) -> (Rect, Vec<RecordBarButton>) {
        let items: Vec<(RecordBarAction, &'static str, &'static str, i32, bool, bool)> = vec![
            (
                RecordBarAction::ToggleMic,
                if mic_on { "麦克风: 开" } else { "麦克风: 关" },
                "开启/关闭麦克风人声录制",
                76,
                mic_on,
                false,
            ),
            (
                RecordBarAction::ToggleSpeaker,
                if speaker_on { "系统音: 开" } else { "系统音: 关" },
                "开启/关闭系统内录扬声器声音",
                76,
                speaker_on,
                false,
            ),
            (
                RecordBarAction::ToggleGif,
                if is_gif { "格式: GIF" } else { "格式: MP4" },
                "切换录制输出为高画质 MP4 或动图 GIF",
                78,
                is_gif,
                true, // 分组结束，添加分割线
            ),
            (
                RecordBarAction::BackToCapture,
                "返回截图",
                "返回常规截图与涂鸦标注",
                68,
                false,
                false,
            ),
            (
                RecordBarAction::StartRecord,
                "🔴 开始录制",
                "点击开始 3-2-1 倒计时录屏 (或按空格键)",
                88,
                true,
                false,
            ),
        ];

        let total_btn_w: i32 = items.iter().map(|(_, _, _, w, _, _)| *w).sum();
        let num_separators = items.iter().filter(|(_, _, _, _, _, sep)| *sep).count() as i32;
        let bar_w = total_btn_w
            + (items.len() as i32 + 1) * Self::PADDING
            + num_separators * Self::SEPARATOR_WIDTH;
        let bar_h = Self::BUTTON_HEIGHT + Self::PADDING * 2;

        let mut x = selection.right() - bar_w;
        let mut y = selection.bottom() + 8;

        if x < 4 {
            x = 4;
        }
        if x + bar_w > screen_w - 4 {
            x = screen_w - bar_w - 4;
        }
        if y + bar_h > screen_h - 4 {
            y = selection.y - bar_h - 8;
            if y < 4 {
                y = selection.bottom() - bar_h - 8;
            }
        }

        let container_rect = Rect::new(x, y, bar_w, bar_h);
        let mut buttons = Vec::with_capacity(items.len());
        let mut btn_x = x + Self::PADDING;
        let btn_y = y + Self::PADDING;

        for (action, label, tip, width, active, sep) in items {
            let btn_rect = Rect::new(btn_x, btn_y, width, Self::BUTTON_HEIGHT);
            buttons.push(RecordBarButton {
                id: action,
                label,
                tooltip: tip,
                rect: btn_rect,
                is_active: active,
                has_separator_after: sep,
            });

            btn_x += width + Self::PADDING;
            if sep {
                btn_x += Self::SEPARATOR_WIDTH;
            }
        }

        (container_rect, buttons)
    }

    /// 布局录屏中微型控制浮条（计时器展示区、暂停/继续、完成打勾、取消）
    pub fn layout_recording_hud(
        selection: Rect,
        screen_w: i32,
        screen_h: i32,
        is_paused: bool,
    ) -> (Rect, Vec<RecordBarButton>, Rect) {
        // [ 00:03:15 ] [ 暂停/继续 ] [ 完成 ] [ 放弃 ]
        let timer_w = 80;
        let items: Vec<(RecordBarAction, &'static str, &'static str, i32, bool, bool)> = vec![
            (
                RecordBarAction::PauseResume,
                if is_paused { "继续" } else { "暂停" },
                "暂停或继续录屏",
                54,
                is_paused,
                false,
            ),
            (
                RecordBarAction::StopRecord,
                "完成",
                "停止录屏并进入即时回放与裁剪窗",
                56,
                true,
                false,
            ),
            (
                RecordBarAction::CancelRecord,
                "放弃",
                "放弃当前录屏并不保留文件",
                50,
                false,
                false,
            ),
        ];

        let total_btn_w: i32 = items.iter().map(|(_, _, _, w, _, _)| *w).sum();
        let bar_w = timer_w
            + total_btn_w
            + (items.len() as i32 + 2) * Self::PADDING;
        let bar_h = Self::BUTTON_HEIGHT + Self::PADDING * 2;

        let mut x = selection.right() - bar_w;
        let mut y = selection.bottom() + 8;

        if x < 4 {
            x = 4;
        }
        if x + bar_w > screen_w - 4 {
            x = screen_w - bar_w - 4;
        }
        if y + bar_h > screen_h - 4 {
            y = selection.y - bar_h - 8;
            if y < 4 {
                y = selection.bottom() - bar_h - 8;
            }
        }

        let container_rect = Rect::new(x, y, bar_w, bar_h);
        let timer_rect = Rect::new(x + Self::PADDING, y + Self::PADDING, timer_w, Self::BUTTON_HEIGHT);

        let mut buttons = Vec::with_capacity(items.len());
        let mut btn_x = timer_rect.right() + Self::PADDING;
        let btn_y = y + Self::PADDING;

        for (action, label, tip, width, active, sep) in items {
            let btn_rect = Rect::new(btn_x, btn_y, width, Self::BUTTON_HEIGHT);
            buttons.push(RecordBarButton {
                id: action,
                label,
                tooltip: tip,
                rect: btn_rect,
                is_active: active,
                has_separator_after: sep,
            });
            btn_x += width + Self::PADDING;
        }

        (container_rect, buttons, timer_rect)
    }

    /// 检测鼠标点击命中了哪个录屏浮条按钮
    pub fn hit_test(buttons: &[RecordBarButton], p: Point) -> Option<RecordBarAction> {
        for btn in buttons {
            if btn.rect.contains_point(p) {
                return Some(btn.id);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_toolbar_layout_and_hit_test() {
        let selection = Rect::new(100, 100, 400, 300);
        let screen_w = 1920;
        let screen_h = 1080;

        let (container, buttons) = Toolbar::layout_toolbar(selection, screen_w, screen_h, false);

        assert!(!buttons.is_empty());
        assert!(container.width > 0);
        assert!(container.height > 0);

        // Click the first button
        let first_btn = &buttons[0];
        let hit = Toolbar::hit_test(&buttons, Point::new(first_btn.rect.x + 2, first_btn.rect.y + 2));
        assert_eq!(hit, Some(first_btn.id));

        // Click outside toolbar
        let miss = Toolbar::hit_test(&buttons, Point::new(0, 0));
        assert_eq!(miss, None);
    }

    #[test]
    fn test_property_bar_layout_and_hit_test() {
        let toolbar_container = Rect::new(500, 400, 350, 40);
        let screen_w = 1920;
        let screen_h = 1080;

        // With Rect tool (has fill button)
        let (container, buttons) = PropertyBar::layout_property_bar(toolbar_container, screen_w, screen_h, Some(AnnotationTool::Rect));
        assert_eq!(buttons.len(), 9);
        assert!(container.width > 0);
        assert!(container.height > 0);

        // Click on the fill toggle button (index 3)
        let fill_btn = &buttons[3];
        assert_eq!(fill_btn.id, PropertyBarAction::ToggleFill);
        let hit = PropertyBar::hit_test(&buttons, Point::new(fill_btn.rect.x + 2, fill_btn.rect.y + 2));
        assert_eq!(hit, Some(PropertyBarAction::ToggleFill));

        // With Arrow tool (omits fill button: 3 widths + 5 colors = 8 buttons)
        let (arrow_container, arrow_buttons) = PropertyBar::layout_property_bar(toolbar_container, screen_w, screen_h, Some(AnnotationTool::Arrow));
        assert_eq!(arrow_buttons.len(), 8);
        assert!(arrow_container.width > 0);

        // Click outside
        assert_eq!(PropertyBar::hit_test(&buttons, Point::new(0, 0)), None);
    }

    #[test]
    fn test_record_standby_bar_layout_and_hit_test() {
        let selection = Rect::new(200, 200, 640, 480);
        let screen_w = 1920;
        let screen_h = 1080;

        let (container, buttons) = RecordToolbar::layout_standby_bar(selection, screen_w, screen_h, true, false, false);
        assert_eq!(buttons.len(), 5);
        assert!(container.width > 0);
        assert!(container.height > 0);

        // Click StartRecord
        let start_btn = &buttons[4];
        assert_eq!(start_btn.id, RecordBarAction::StartRecord);
        let hit = RecordToolbar::hit_test(&buttons, Point::new(start_btn.rect.x + 2, start_btn.rect.y + 2));
        assert_eq!(hit, Some(RecordBarAction::StartRecord));

        // Click ToggleMic
        let mic_btn = &buttons[0];
        assert_eq!(mic_btn.id, RecordBarAction::ToggleMic);
        assert_eq!(mic_btn.label, "麦克风: 开");
        let hit = RecordToolbar::hit_test(&buttons, Point::new(mic_btn.rect.x + 2, mic_btn.rect.y + 2));
        assert_eq!(hit, Some(RecordBarAction::ToggleMic));
    }

    #[test]
    fn test_recording_hud_layout_and_hit_test() {
        let selection = Rect::new(200, 200, 640, 480);
        let screen_w = 1920;
        let screen_h = 1080;

        let (container, buttons, timer_rect) = RecordToolbar::layout_recording_hud(selection, screen_w, screen_h, false);
        assert_eq!(buttons.len(), 3);
        assert!(container.width > 0);
        assert!(timer_rect.width > 0);

        // Click StopRecord
        let stop_btn = &buttons[1];
        assert_eq!(stop_btn.id, RecordBarAction::StopRecord);
        let hit = RecordToolbar::hit_test(&buttons, Point::new(stop_btn.rect.x + 2, stop_btn.rect.y + 2));
        assert_eq!(hit, Some(RecordBarAction::StopRecord));
    }
}
