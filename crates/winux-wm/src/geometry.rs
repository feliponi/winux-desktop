#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

/// Position and size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Moves the rectangle so that enough of it stays inside `area` to be grabbed with the
    /// pointer: 64 px of its width, and the top 32 px where the title bar is.
    pub fn keep_reachable(self, area: Rect) -> Rect {
        const WIDTH: i32 = 64;
        const TITLE_BAR: i32 = 32;
        // `max` last on each axis: when the area is too small for both limits, prefer top left.
        let x = self.x.min(area.x + area.w - WIDTH).max(area.x + WIDTH - self.w.max(WIDTH));
        let y = self.y.min(area.y + area.h - TITLE_BAR).max(area.y);
        Rect { x, y, ..self }
    }
}

/// The sides of a window that follow the pointer during a resize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}
