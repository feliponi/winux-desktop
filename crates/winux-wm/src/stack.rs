use crate::{Rect, WindowId};

const CASCADE_STEP: i32 = 32;

/// The space on a display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Screen {
    pub full: Rect,
    /// The part that panels leave to windows.
    pub work_area: Rect,
}

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    id: WindowId,
    /// Geometry when neither maximized nor fullscreen.
    normal: Rect,
    maximized: bool,
    fullscreen: bool,
}

/// All windows of a workspace: their geometry, stacking order and focus.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowStack {
    screen: Screen,
    /// Most recently used first. Stacking order is the reverse of this.
    windows: Vec<Entry>,
    /// Oldest first.
    minimized: Vec<WindowId>,
    cascade: i32,
}

impl WindowStack {
    pub fn new(screen: Screen) -> Self {
        Self { screen, windows: Vec::new(), minimized: Vec::new(), cascade: 0 }
    }

    /// Places a new window, focuses it and returns its geometry. A dialog goes to the middle of its
    /// parent, other windows are cascaded.
    pub fn add(&mut self, id: WindowId, size: (i32, i32), parent: Option<WindowId>) -> Rect {
        let area = self.screen.work_area;
        let (w, h) = (size.0.min(area.w).max(1), size.1.min(area.h).max(1));
        let normal = match parent.and_then(|parent| self.geometry(parent)) {
            Some(parent) => {
                let x = parent.x + (parent.w - w) / 2;
                let y = parent.y + (parent.h - h) / 2;
                let (right, bottom) = (area.x + area.w - w, area.y + area.h - h);
                Rect::new(x.min(right).max(area.x), y.min(bottom).max(area.y), w, h)
            }
            None => self.next_in_cascade(area, w, h),
        };
        self.windows.insert(0, Entry { id, normal, maximized: false, fullscreen: false });
        normal
    }

    fn next_in_cascade(&mut self, area: Rect, w: i32, h: i32) -> Rect {
        let offset = self.cascade * CASCADE_STEP;
        let offset = if offset + w > area.w || offset + h > area.h { 0 } else { offset };
        self.cascade = offset / CASCADE_STEP + 1;

        Rect::new(area.x + offset, area.y + offset, w, h)
    }

    pub fn remove(&mut self, id: WindowId) {
        self.windows.retain(|window| window.id != id);
        self.minimized.retain(|&other| other != id);
    }

    /// Raises and focuses a window, restoring it if it was minimized.
    pub fn focus(&mut self, id: WindowId) {
        if let Some(index) = self.windows.iter().position(|window| window.id == id) {
            self.windows[..=index].rotate_right(1);
            self.minimized.retain(|&other| other != id);
        }
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.visible_mru().next()
    }

    /// Visible windows from bottom to top.
    pub fn visible(&self) -> Vec<WindowId> {
        self.visible_mru().rev().collect()
    }

    /// All windows, the latest used first. Minimized ones come after the others.
    pub fn by_use(&self) -> Vec<WindowId> {
        self.visible_mru().chain(self.minimized.iter().rev().copied()).collect()
    }

    pub fn geometry(&self, id: WindowId) -> Option<Rect> {
        self.get(id).map(|window| self.current(window))
    }

    /// Moves or resizes a window, which is then neither maximized nor fullscreen.
    pub fn set_geometry(&mut self, id: WindowId, rect: Rect) {
        if let Some(window) = self.get_mut(id) {
            window.normal = rect;
            window.maximized = false;
            window.fullscreen = false;
        }
    }

    pub fn is_maximized(&self, id: WindowId) -> bool {
        self.get(id).is_some_and(|window| window.maximized)
    }

    pub fn is_fullscreen(&self, id: WindowId) -> bool {
        self.get(id).is_some_and(|window| window.fullscreen)
    }

    /// Covers the whole screen with a window, or gives it back the geometry it had.
    pub fn set_fullscreen(&mut self, id: WindowId, fullscreen: bool) {
        if let Some(window) = self.get_mut(id) {
            window.fullscreen = fullscreen;
        }
    }

    pub fn is_minimized(&self, id: WindowId) -> bool {
        self.minimized.contains(&id)
    }

    /// Maximizes or restores a window and returns its new geometry. Ends fullscreen.
    pub fn toggle_maximize(&mut self, id: WindowId) -> Option<Rect> {
        let window = self.get_mut(id)?;
        window.maximized = !window.maximized;
        window.fullscreen = false;
        self.geometry(id)
    }

    pub fn minimize(&mut self, id: WindowId) {
        if self.get(id).is_some() && !self.minimized.contains(&id) {
            self.minimized.push(id);
        }
    }

    /// Restores and focuses the most recently minimized window.
    pub fn unminimize_last(&mut self) -> Option<WindowId> {
        let id = self.minimized.pop()?;
        self.focus(id);
        Some(id)
    }

    /// Focuses the visible window that has gone unused the longest. Repeated calls visit them all.
    pub fn focus_next(&mut self) -> Option<WindowId> {
        let id = self.visible_mru().next_back()?;
        self.focus(id);
        Some(id)
    }

    /// Changes the space available to windows and returns the windows that had to change.
    pub fn set_screen(&mut self, screen: Screen) -> Vec<(WindowId, Rect)> {
        let before: Vec<_> = self.windows.iter().map(|window| self.current(window)).collect();
        self.screen = screen;
        for window in &mut self.windows {
            window.normal = window.normal.keep_reachable(screen.work_area);
        }
        let windows = self.windows.iter().map(|window| (window.id, self.current(window)));
        windows.zip(before).filter(|((_, now), old)| now != old).map(|(new, _)| new).collect()
    }

    fn current(&self, window: &Entry) -> Rect {
        if window.fullscreen {
            self.screen.full
        } else if window.maximized {
            self.screen.work_area
        } else {
            window.normal
        }
    }

    fn visible_mru(&self) -> impl DoubleEndedIterator<Item = WindowId> + '_ {
        self.windows.iter().map(|window| window.id).filter(|id| !self.minimized.contains(id))
    }

    fn get(&self, id: WindowId) -> Option<&Entry> {
        self.windows.iter().find(|window| window.id == id)
    }

    fn get_mut(&mut self, id: WindowId) -> Option<&mut Entry> {
        self.windows.iter_mut().find(|window| window.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0, 0, 1280, 752);
    const FULL: Rect = Rect::new(0, 0, 1280, 800);

    fn screen(work_area: Rect) -> Screen {
        Screen { full: FULL, work_area }
    }

    #[test]
    fn dialog_opens_in_the_middle_of_its_parent() {
        let mut stack = stack(1);
        stack.set_geometry(id(1), Rect::new(300, 200, 400, 300));
        assert_eq!(stack.add(id(2), (200, 100), Some(id(1))), Rect::new(400, 300, 200, 100));
        // The cascade continues as if the dialog had not been there.
        assert_eq!(stack.add(id(3), (400, 300), None), Rect::new(32, 32, 400, 300));
    }

    #[test]
    fn minimized_windows_are_last_by_use() {
        let mut stack = stack(4);
        stack.focus(id(2));
        assert_eq!(stack.by_use(), [id(2), id(4), id(3), id(1)]);
        stack.minimize(id(4));
        stack.minimize(id(2));
        assert_eq!(stack.by_use(), [id(3), id(1), id(2), id(4)]);
    }

    #[test]
    fn dialog_stays_on_screen() {
        let mut stack = stack(1);
        stack.set_geometry(id(1), Rect::new(-300, 700, 400, 300));
        let bottom = AREA.h - 300;
        assert_eq!(stack.add(id(2), (600, 300), Some(id(1))), Rect::new(0, bottom, 600, 300));
    }

    #[test]
    fn dialog_of_an_unknown_window_is_cascaded() {
        assert_eq!(stack(0).add(id(1), (400, 300), Some(id(9))), Rect::new(0, 0, 400, 300));
    }

    #[test]
    fn fullscreen_round_trip() {
        let mut stack = stack(1);
        let before = stack.geometry(id(1));
        stack.set_fullscreen(id(1), true);
        assert_eq!(stack.geometry(id(1)), Some(FULL));
        stack.set_fullscreen(id(1), false);
        assert_eq!(stack.geometry(id(1)), before);
    }

    #[test]
    fn leaving_fullscreen_returns_to_maximized() {
        let mut stack = stack(1);
        stack.toggle_maximize(id(1));
        stack.set_fullscreen(id(1), true);
        assert_eq!(stack.geometry(id(1)), Some(FULL));
        stack.set_fullscreen(id(1), false);
        assert_eq!(stack.geometry(id(1)), Some(AREA));
    }

    #[test]
    fn maximizing_and_moving_end_fullscreen() {
        let mut stack = stack(1);
        stack.set_fullscreen(id(1), true);
        assert_eq!(stack.toggle_maximize(id(1)), Some(AREA));
        stack.set_fullscreen(id(1), true);
        stack.set_geometry(id(1), Rect::new(5, 5, 100, 100));
        assert!(!stack.is_fullscreen(id(1)) && !stack.is_maximized(id(1)));
    }

    fn id(n: u64) -> WindowId {
        WindowId(n)
    }

    /// A stack with windows 1..=count, each 400x300.
    fn stack(count: u64) -> WindowStack {
        let mut stack = WindowStack::new(screen(AREA));
        for n in 1..=count {
            stack.add(id(n), (400, 300), None);
        }
        stack
    }

    #[test]
    fn second_window_cascades() {
        let mut stack = WindowStack::new(screen(AREA));
        let first = stack.add(id(1), (400, 300), None);
        let second = stack.add(id(2), (400, 300), None);
        assert_eq!((second.x - first.x, second.y - first.y), (32, 32));
    }

    #[test]
    fn cascade_never_leaves_the_work_area() {
        let mut stack = WindowStack::new(screen(AREA));
        for n in 0..100 {
            let rect = stack.add(id(n), (400, 300), None);
            assert!(rect.x + rect.w <= AREA.w && rect.y + rect.h <= AREA.h, "{rect:?}");
        }
    }

    #[test]
    fn add_larger_than_work_area() {
        assert_eq!(WindowStack::new(screen(AREA)).add(id(1), (3000, 2000), None), AREA);
    }

    #[test]
    fn close_focused_refocuses_mru() {
        let mut stack = stack(3);
        stack.focus(id(1));
        stack.remove(id(1));
        assert_eq!(stack.focused(), Some(id(3)));
    }

    #[test]
    fn close_skips_minimized() {
        let mut stack = stack(3);
        stack.minimize(id(2));
        stack.remove(id(3));
        assert_eq!(stack.focused(), Some(id(1)));
    }

    #[test]
    fn maximize_round_trip() {
        let mut stack = stack(1);
        let before = stack.geometry(id(1)).unwrap();
        assert_eq!(stack.toggle_maximize(id(1)), Some(AREA));
        assert!(stack.is_maximized(id(1)));
        assert_eq!(stack.toggle_maximize(id(1)), Some(before));
        assert_eq!(stack.geometry(id(1)), Some(before));
    }

    #[test]
    fn minimize_hides_and_refocuses() {
        let mut stack = stack(2);
        stack.minimize(id(2));
        assert_eq!(stack.visible(), [id(1)]);
        assert_eq!(stack.focused(), Some(id(1)));
    }

    #[test]
    fn unminimize_last_is_lifo() {
        let mut stack = stack(2);
        stack.minimize(id(1));
        stack.minimize(id(2));
        assert_eq!(stack.focused(), None);
        assert_eq!(stack.unminimize_last(), Some(id(2)));
        assert_eq!(stack.unminimize_last(), Some(id(1)));
        assert_eq!(stack.unminimize_last(), None);
        assert_eq!(stack.visible(), [id(2), id(1)]);
    }

    #[test]
    fn focus_next_visits_every_window() {
        let mut stack = stack(3);
        let visited: Vec<_> = (0..3).filter_map(|_| stack.focus_next()).collect();
        assert_eq!(visited, [id(1), id(2), id(3)]);
    }

    #[test]
    fn shrink_refits_maximized() {
        let mut stack = stack(1);
        let small = Rect::new(0, 0, 800, 552);
        stack.toggle_maximize(id(1));
        assert_eq!(stack.set_screen(screen(small)), [(id(1), small)]);
        assert_eq!(stack.geometry(id(1)), Some(small));
    }

    #[test]
    fn shrink_keeps_window_reachable() {
        let mut stack = stack(2);
        stack.set_geometry(id(1), Rect::new(1200, 700, 400, 300));
        let changed = stack.set_screen(screen(Rect::new(0, 0, 800, 552)));
        assert_eq!(changed, [(id(1), Rect::new(800 - 64, 552 - 32, 400, 300))]);
    }

    #[test]
    fn restored_window_is_reachable_after_a_shrink_while_maximized() {
        let mut stack = stack(1);
        stack.set_geometry(id(1), Rect::new(1200, 0, 400, 300));
        stack.toggle_maximize(id(1));
        stack.set_screen(screen(Rect::new(0, 0, 800, 552)));
        assert_eq!(stack.toggle_maximize(id(1)), Some(Rect::new(800 - 64, 0, 400, 300)));
    }

    #[test]
    fn tiny_work_area_does_not_panic() {
        let mut stack = stack(2);
        stack.set_screen(screen(Rect::new(0, 0, 0, 0)));
        stack.add(id(3), (400, 300), None);
    }

    #[test]
    fn unknown_id_is_ignored() {
        let mut stack = stack(2);
        let before = stack.clone();
        let ghost = id(99);
        stack.remove(ghost);
        stack.focus(ghost);
        stack.set_geometry(ghost, AREA);
        stack.minimize(ghost);
        assert_eq!(stack.toggle_maximize(ghost), None);
        assert_eq!(stack.geometry(ghost), None);
        assert!(!stack.is_maximized(ghost));
        assert_eq!(stack, before);
    }
}
