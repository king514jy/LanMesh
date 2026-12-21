#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn distance_sq(&self, other: &Point) -> i64 {
        let dx = (self.x - other.x) as i64;
        let dy = (self.y - other.y) as i64;
        dx * dx + dy * dy
    }
}

/// 8 个拉伸控制手柄方位
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    /// 从两个任意点构造并标准化（确保 width 和 height >= 0）
    pub fn from_points(p1: Point, p2: Point) -> Self {
        let x = p1.x.min(p2.x);
        let y = p1.y.min(p2.y);
        let width = (p1.x - p2.x).abs();
        let height = (p1.y - p2.y).abs();
        Self { x, y, width, height }
    }

    #[inline(always)]
    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    #[inline(always)]
    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn contains_point(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }

    /// 获取 8 个调校手柄的中心坐标
    pub fn get_handles(&self) -> [(ResizeHandle, Point); 8] {
        let mid_x = self.x + self.width / 2;
        let mid_y = self.y + self.height / 2;
        [
            (ResizeHandle::TopLeft, Point::new(self.x, self.y)),
            (ResizeHandle::Top, Point::new(mid_x, self.y)),
            (ResizeHandle::TopRight, Point::new(self.right(), self.y)),
            (ResizeHandle::Right, Point::new(self.right(), mid_y)),
            (ResizeHandle::BottomRight, Point::new(self.right(), self.bottom())),
            (ResizeHandle::Bottom, Point::new(mid_x, self.bottom())),
            (ResizeHandle::BottomLeft, Point::new(self.x, self.bottom())),
            (ResizeHandle::Left, Point::new(self.x, mid_y)),
        ]
    }

    /// 检测光标是否命中某个手柄（容差 radius）
    pub fn hit_test_handle(&self, p: Point, radius: i32) -> Option<ResizeHandle> {
        let radius_sq = (radius as i64) * (radius as i64);
        for (handle, pt) in self.get_handles() {
            if pt.distance_sq(&p) <= radius_sq {
                return Some(handle);
            }
        }
        None
    }

    /// 根据拖动手柄动态重新计算矩形
    pub fn resize_by_handle(&self, handle: ResizeHandle, current: Point) -> Rect {
        let mut left = self.x;
        let mut top = self.y;
        let mut right = self.right();
        let mut bottom = self.bottom();

        match handle {
            ResizeHandle::TopLeft => {
                left = current.x;
                top = current.y;
            }
            ResizeHandle::Top => {
                top = current.y;
            }
            ResizeHandle::TopRight => {
                right = current.x;
                top = current.y;
            }
            ResizeHandle::Right => {
                right = current.x;
            }
            ResizeHandle::BottomRight => {
                right = current.x;
                bottom = current.y;
            }
            ResizeHandle::Bottom => {
                bottom = current.y;
            }
            ResizeHandle::BottomLeft => {
                left = current.x;
                bottom = current.y;
            }
            ResizeHandle::Left => {
                left = current.x;
            }
        }

        Self::from_points(Point::new(left, top), Point::new(right, bottom))
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rect_from_points_normalization() {
        let p1 = Point::new(100, 200);
        let p2 = Point::new(50, 80);
        let rect = Rect::from_points(p1, p2);

        assert_eq!(rect.x, 50);
        assert_eq!(rect.y, 80);
        assert_eq!(rect.width, 50);
        assert_eq!(rect.height, 120);
        assert_eq!(rect.right(), 100);
        assert_eq!(rect.bottom(), 200);
    }

    #[test]
    fn test_contains_point() {
        let r = Rect::new(10, 20, 100, 100);
        assert!(r.contains_point(Point::new(10, 20)));
        assert!(r.contains_point(Point::new(109, 119)));
        assert!(!r.contains_point(Point::new(110, 120)));
        assert!(r.contains_point(Point::new(50, 50)));
        assert!(!r.contains_point(Point::new(9, 20)));
        assert!(!r.contains_point(Point::new(110, 50)));
    }

    #[test]
    fn test_handle_hit_and_resize() {
        let r = Rect::new(100, 100, 200, 200);
        // BottomRight is at (300, 300)
        let handle = r.hit_test_handle(Point::new(302, 299), 5);
        assert_eq!(handle, Some(ResizeHandle::BottomRight));

        // Resize using BottomRight handle to (400, 450)
        let resized = r.resize_by_handle(ResizeHandle::BottomRight, Point::new(400, 450));
        assert_eq!(resized.x, 100);
        assert_eq!(resized.y, 100);
        assert_eq!(resized.width, 300);
        assert_eq!(resized.height, 350);
    }
}
