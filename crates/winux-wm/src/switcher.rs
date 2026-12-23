use crate::WindowId;

/// Choosing a window with the keyboard while a modifier is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Switcher {
    /// Stays the same while choosing.
    windows: Vec<WindowId>,
    selected: usize,
}

impl Switcher {
    /// Starts with the window used before the current one, or with the first if none is in use.
    /// `None` if there are no windows.
    pub fn new(windows: Vec<WindowId>, current: Option<WindowId>) -> Option<Self> {
        let selected = usize::from(windows.len() > 1 && windows.first().copied() == current);
        (!windows.is_empty()).then_some(Self { windows, selected })
    }

    pub fn windows(&self) -> &[WindowId] {
        &self.windows
    }

    pub fn position(&self) -> usize {
        self.selected
    }

    pub fn selected(&self) -> WindowId {
        self.windows[self.selected]
    }

    /// Goes to the next or previous window, around the ends.
    pub fn step(&mut self, back: bool) {
        let count = self.windows.len();
        self.selected = (self.selected + if back { count - 1 } else { 1 }) % count;
    }

    /// Takes out a window that was closed. `None` if it was the last one.
    pub fn without(mut self, id: WindowId) -> Option<Self> {
        if let Some(index) = self.windows.iter().position(|&other| other == id) {
            self.windows.remove(index);
            if index < self.selected {
                self.selected -= 1;
            }
            self.selected = self.selected.min(self.windows.len().checked_sub(1)?);
        }
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(numbers: &[u64]) -> Vec<WindowId> {
        numbers.iter().copied().map(WindowId).collect()
    }

    #[test]
    fn starts_with_the_previous_window() {
        let start = |windows: &[u64], current: Option<u64>| {
            Switcher::new(ids(windows), current.map(WindowId)).map(|it| it.selected().0)
        };
        assert_eq!(start(&[3, 2, 1], Some(3)), Some(2));
        assert_eq!(start(&[3], Some(3)), Some(3));
        assert_eq!(start(&[3, 2], None), Some(3), "all are minimized");
        assert_eq!(start(&[], None), None);
    }

    #[test]
    fn goes_around_both_ends() {
        let mut switcher = Switcher::new(ids(&[1, 2, 3]), Some(WindowId(1))).unwrap();
        let mut go = |back| {
            switcher.step(back);
            switcher.selected().0
        };
        assert_eq!([go(false), go(false), go(true), go(true)], [3, 1, 3, 2]);
    }

    #[test]
    fn closed_windows_leave_without_moving_the_selection() {
        let mut switcher = Switcher::new(ids(&[1, 2, 3]), Some(WindowId(1))).unwrap();
        switcher.step(false);
        let switcher = switcher.without(WindowId(1)).unwrap();
        assert_eq!(switcher.selected(), WindowId(3));
        let switcher = switcher.without(WindowId(3)).unwrap();
        assert_eq!(switcher.selected(), WindowId(2));
        assert_eq!(switcher.clone().without(WindowId(9)), Some(switcher.clone()));
        assert_eq!(switcher.without(WindowId(2)), None);
    }
}
