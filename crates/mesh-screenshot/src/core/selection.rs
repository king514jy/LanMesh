use crate::core::annotation::AnnotationTool;
use crate::core::geometry::{Point, Rect, ResizeHandle};

#[derive(Debug, Clone, PartialEq)]
pub enum SelectionState {
    /// 尚未建立选区（光标移动触发智能窗口嗅探吸附）
    Idle,
    /// 正在用鼠标拖拽框选
    Selecting {
        start: Point,
        current: Point,
    },
    /// 选区已建立，显示 8 点手柄与浮动工具条
    Selected {
        rect: Rect,
    },
    /// 正在拉伸选区手柄
    Resizing {
        rect: Rect,
        handle: ResizeHandle,
    },
    /// 正在整体平移选区
    Moving {
        rect: Rect,
        mouse_start: Point,
        rect_start: Rect,
    },
    /// 正在选区内部绘制标注
    Annotating {
        rect: Rect,
        tool: AnnotationTool,
        start: Point,
    },
    /// 录屏准备就绪态（选区已锁定，显示麦克风/扬声器/GIF/MP4与开始录制大圆点）
    RecordStandby {
        rect: Rect,
    },
    /// 录屏倒计时中（3-2-1）
    RecordCountdown {
        rect: Rect,
        seconds_left: u32,
    },
    /// 正在录屏中（呼吸灯边框，悬浮微型计时 HUD）
    Recording {
        rect: Rect,
        is_paused: bool,
        start_instant: std::time::Instant,
    },
    /// 截图完成（已复制到剪贴板或保存）
    Finished,
    /// 取消截图（按下 ESC）
    Cancelled,
}

impl Default for SelectionState {
    fn default() -> Self {
        SelectionState::Idle
    }
}

impl SelectionState {
    /// 获取当前生效的有效矩形（若有）
    pub fn current_rect(&self) -> Option<Rect> {
        match self {
            SelectionState::Selecting { start, current } => {
                let r = Rect::from_points(*start, *current);
                if r.width > 2 && r.height > 2 {
                    Some(r)
                } else {
                    None
                }
            }
            SelectionState::Selected { rect }
            | SelectionState::Resizing { rect, .. }
            | SelectionState::Moving { rect, .. }
            | SelectionState::Annotating { rect, .. }
            | SelectionState::RecordStandby { rect }
            | SelectionState::RecordCountdown { rect, .. }
            | SelectionState::Recording { rect, .. } => Some(*rect),
            _ => None,
        }
    }
}
