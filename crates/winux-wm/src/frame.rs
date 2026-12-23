//! The frame that we draw around windows whose application leaves that to us.

use crate::{Edges, Rect, geometry::TITLE_BAR};

const BUTTON_WIDTH: i32 = 46;
/// How far outside a window its borders can be dragged.
const BORDER: i32 = 8;
/// The same inside, at the top. Below there is the application, which needs its own space.
const TOP_BORDER: i32 = 4;
/// How far a corner reaches along the borders.
const CORNER: i32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
}

/// What the pointer can be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Title,
    Button(Button),
    Border(Edges),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// The window including its title bar.
    pub rect: Rect,
    /// Whether the borders can be dragged.
    pub resizable: bool,
}

impl Frame {
    pub fn title_bar(self) -> Rect {
        Rect { h: TITLE_BAR, ..self.rect }
    }

    /// The buttons that fit, from right to left.
    pub fn buttons(self) -> impl Iterator<Item = (Button, Rect)> {
        let bar = self.title_bar();
        [Button::Close, Button::Maximize, Button::Minimize]
            .into_iter()
            .zip(1..)
            .map(move |(button, place)| {
                (button, Rect { x: bar.x + bar.w - place * BUTTON_WIDTH, w: BUTTON_WIDTH, ..bar })
            })
            .take_while(move |(_, rect)| rect.x >= bar.x)
    }

    /// The width that the buttons leave for the title.
    pub fn title_width(self) -> i32 {
        self.rect.w - self.buttons().count() as i32 * BUTTON_WIDTH
    }

    /// The part at a position, or `None` for the application and for everything outside.
    pub fn part_at(self, (x, y): (i32, i32)) -> Option<Part> {
        let Rect { x: left, y: top, w, h } = self.rect;
        let inside = self.rect.contains((x, y));
        let top_border = inside && y < top + TOP_BORDER;
        if self.resizable && (top_border || !inside) {
            let reach = Rect::new(left - BORDER, top - BORDER, w + 2 * BORDER, h + 2 * BORDER);
            if !reach.contains((x, y)) {
                return None;
            }
            let near = |at: i32, start: i32, size: i32, corner: i32| {
                let first = at < start + corner && at < start + size / 2;
                (first, !first && at >= start + size - corner)
            };
            let above_or_below = top_border || y < top || y >= top + h;
            let beside = x < left || x >= left + w;
            let (at_left, at_right) = near(x, left, w, if above_or_below { CORNER } else { 0 });
            let (at_top, at_bottom) = near(y, top, h, if beside { CORNER } else { TOP_BORDER });
            return Some(Part::Border(Edges {
                left: at_left,
                right: at_right,
                top: at_top,
                bottom: at_bottom && !inside,
            }));
        }
        if !self.title_bar().contains((x, y)) {
            return None;
        }
        let button = self.buttons().find(|(_, rect)| rect.contains((x, y)));
        Some(button.map_or(Part::Title, |(button, _)| Part::Button(button)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Frame = Frame { rect: Rect::new(100, 50, 400, 300), resizable: true };

    fn border(names: &str) -> Option<Part> {
        let has = |name| names.contains(name);
        Some(Part::Border(Edges {
            left: has("left"),
            right: has("right"),
            top: has("top"),
            bottom: has("bottom"),
        }))
    }

    #[test]
    fn buttons_are_at_the_right_and_reach_the_corner() {
        let maximized = Frame { resizable: false, ..FRAME };
        let at = |x, y| maximized.part_at((x, y));
        assert_eq!(at(499, 50), Some(Part::Button(Button::Close)));
        assert_eq!(at(454, 81), Some(Part::Button(Button::Close)));
        assert_eq!(at(453, 60), Some(Part::Button(Button::Maximize)));
        assert_eq!(at(407, 60), Some(Part::Button(Button::Minimize)));
        assert_eq!(at(361, 60), Some(Part::Title));
        assert_eq!(at(100, 50), Some(Part::Title));
        assert_eq!(at(200, 82), None, "the application");
        assert_eq!(at(99, 60), None, "outside");
        assert_eq!(maximized.title_width(), 400 - 3 * 46);
    }

    #[test]
    fn borders_are_outside_except_at_the_top() {
        let at = |x, y| FRAME.part_at((x, y));
        assert_eq!(at(95, 200), border("left"));
        assert_eq!(at(505, 200), border("right"));
        assert_eq!(at(300, 45), border("top"));
        assert_eq!(at(300, 52), border("top"));
        assert_eq!(at(300, 54), Some(Part::Title));
        assert_eq!(at(300, 355), border("bottom"));
        assert_eq!(at(100, 200), None, "the application begins at once");
        assert_eq!(at(499, 349), None, "also at the bottom");
        assert_eq!(at(91, 200), None, "too far");
        assert_eq!(at(508, 200), None, "too far");
    }

    #[test]
    fn corners_reach_along_both_borders() {
        let at = |x, y| FRAME.part_at((x, y));
        assert_eq!(at(95, 45), border("top left"));
        assert_eq!(at(110, 45), border("top left"));
        assert_eq!(at(95, 60), border("top left"));
        assert_eq!(at(490, 51), border("top right"));
        assert_eq!(at(505, 340), border("bottom right"));
        assert_eq!(at(110, 355), border("bottom left"));
    }

    #[test]
    fn a_narrow_window_keeps_the_button_to_close_it() {
        let narrow = Frame { rect: Rect::new(0, 0, 60, 100), resizable: false };
        assert_eq!(narrow.buttons().map(|(button, _)| button).collect::<Vec<_>>(), [Button::Close]);
        assert_eq!(narrow.title_width(), 14);
        let tiny = Frame { rect: Rect::new(0, 0, 10, 33), resizable: true };
        assert_eq!(tiny.buttons().count(), 0);
        assert_eq!(tiny.part_at((5, 10)), Some(Part::Title));
        assert_eq!(tiny.part_at((-1, 20)), border("bottom left"), "all of it is a corner");
    }
}
