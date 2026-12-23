//! Where the taskbar's buttons are. Menus have to open above them, so this is calculated here
//! instead of being left to the toolkit.

use winux_config::Alignment;

pub const BAR: f32 = 48.0;
/// Space for the clock, at the right end.
pub const CLOCK: f32 = 150.0;
const SLOT: f32 = 44.0;
const EDGE: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slots {
    /// Left edge of the first button.
    pub start: f32,
    pub width: f32,
}

impl Slots {
    /// Places `count` buttons, making them narrower if there are too many.
    /// `status` is the space to keep free on the right for the clock and what is beside it.
    pub fn new(bar: f32, count: usize, alignment: Alignment, status: f32) -> Self {
        // A centered row has to stay clear of the clock, and as far from the other edge.
        let free = match alignment {
            Alignment::Center => bar - 2.0 * status,
            Alignment::Left => bar - status - EDGE,
        };
        let width = SLOT.min(free.max(0.0) / count.max(1) as f32);
        let start = match alignment {
            Alignment::Center => ((bar - width * count as f32) / 2.0).max(0.0),
            Alignment::Left => EDGE,
        };
        Self { start, width }
    }

    pub fn left(&self, index: usize) -> f32 {
        self.start + self.width * index as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_on_the_screen() {
        let slots = Slots::new(1280.0, 3, Alignment::Center, CLOCK);
        assert_eq!((slots.start, slots.width), (574.0, 44.0));
        assert_eq!(slots.left(2), 662.0);
    }

    #[test]
    fn starts_at_the_edge_when_aligned_left() {
        assert_eq!(Slots::new(1280.0, 3, Alignment::Left, CLOCK).start, 8.0);
    }

    #[test]
    fn never_reaches_the_clock() {
        for alignment in [Alignment::Center, Alignment::Left] {
            for count in [1, 15, 24, 27, 60] {
                let status = CLOCK + 70.0;
                let slots = Slots::new(1280.0, count, alignment, status);
                assert!(slots.start >= 0.0, "{count}");
                assert!(slots.left(count) <= 1280.0 - status, "{alignment:?} {count}: {slots:?}");
            }
        }
        assert!(Slots::new(50.0, 3, Alignment::Center, CLOCK).width >= 0.0);
    }
}
