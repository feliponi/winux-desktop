#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

/// Position and size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// How much of a window must stay on screen to be grabbed with the pointer.
pub(crate) const REACHABLE_WIDTH: i32 = 64;
/// The height of a title bar.
pub const TITLE_BAR: i32 = 32;

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub(crate) fn contains(self, (x, y): (i32, i32)) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    /// Moves the rectangle inside `area`, to the top left if it is larger.
    pub fn moved_inside(self, area: Rect) -> Rect {
        let x = self.x.min(area.x + area.w - self.w).max(area.x);
        let y = self.y.min(area.y + area.h - self.h).max(area.y);
        Rect { x, y, ..self }
    }

    pub(crate) fn center(self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    /// How far a point is outside, squared.
    pub(crate) fn distance(self, (x, y): (i32, i32)) -> i64 {
        let outside = |at: i32, start: i32, size: i32| {
            i64::from((start - at).max(at - (start + size - 1)).max(0))
        };
        outside(x, self.x, self.w).pow(2) + outside(y, self.y, self.h).pow(2)
    }

    /// Moves the rectangle so that enough of it stays inside `area` to be grabbed with the pointer.
    pub fn keep_reachable(self, area: Rect) -> Rect {
        // `max` last on each axis: when the area is too small for both limits, prefer top left.
        let x = self
            .x
            .min(area.x + area.w - REACHABLE_WIDTH)
            .max(area.x + REACHABLE_WIDTH - self.w.max(REACHABLE_WIDTH));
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

/// Places a window of size `normal` so that dragging it out of `maximized` keeps the pointer
/// over the same relative part of the title bar.
pub fn restore_under_pointer(maximized: Rect, normal: (i32, i32), pointer: (i32, i32)) -> Rect {
    let fraction = f64::from(pointer.0 - maximized.x) / f64::from(maximized.w.max(1));
    let x = pointer.0 - (fraction.clamp(0.0, 1.0) * f64::from(normal.0)) as i32;
    // Keep the grabbed height, but never hold the window below its own bottom edge.
    let y = pointer.1 - (pointer.1 - maximized.y).clamp(0, (normal.1 - 1).max(0));
    Rect::new(x, y, normal.0, normal.1)
}
