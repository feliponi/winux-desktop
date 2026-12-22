use crate::{Rect, WindowId};

const CASCADE_STEP: i32 = 32;

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    id: WindowId,
    /// Geometry when not maximized.
    normal: Rect,
    maximized: bool,
}

/// All windows of a workspace: their geometry, stacking order and focus.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowStack {
    work_area: Rect,
    /// Most recently used first. Stacking order is the reverse of this.
    windows: Vec<Entry>,
    /// Oldest first.
    minimized: Vec<WindowId>,
    cascade: i32,
}

impl WindowStack {
    pub fn new(work_area: Rect) -> Self {
        Self { work_area, windows: Vec::new(), minimized: Vec::new(), cascade: 0 }
    }

    /// Places a new window, focuses it and returns its geometry.
    pub fn add(&mut self, id: WindowId, size: (i32, i32)) -> Rect {
        let area = self.work_area;
        let (w, h) = (size.0.min(area.w).max(1), size.1.min(area.h).max(1));
        let offset = self.cascade * CASCADE_STEP;
        let offset = if offset + w > area.w || offset + h > area.h { 0 } else { offset };
        self.cascade = offset / CASCADE_STEP + 1;

        let normal = Rect::new(area.x + offset, area.y + offset, w, h);
        self.windows.insert(0, Entry { id, normal, maximized: false });
        normal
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

    pub fn geometry(&self, id: WindowId) -> Option<Rect> {
        self.get(id).map(|window| self.current(window))
    }

    /// Moves or resizes a window. A maximized window stops being maximized.
    pub fn set_geometry(&mut self, id: WindowId, rect: Rect) {
        if let Some(window) = self.get_mut(id) {
            window.normal = rect;
            window.maximized = false;
        }
    }

    pub fn is_maximized(&self, id: WindowId) -> bool {
        self.get(id).is_some_and(|window| window.maximized)
    }

    pub fn is_minimized(&self, id: WindowId) -> bool {
        self.minimized.contains(&id)
    }

    /// Maximizes or restores a window and returns its new geometry.
    pub fn toggle_maximize(&mut self, id: WindowId) -> Option<Rect> {
        let window = self.get_mut(id)?;
        window.maximized = !window.maximized;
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

    /// Changes the area available to windows and returns the windows that had to change.
    pub fn set_work_area(&mut self, area: Rect) -> Vec<(WindowId, Rect)> {
        let before: Vec<_> = self.windows.iter().map(|window| self.current(window)).collect();
        self.work_area = area;
        for window in &mut self.windows {
            window.normal = window.normal.keep_reachable(area);
        }
        let windows = self.windows.iter().map(|window| (window.id, self.current(window)));
        windows.zip(before).filter(|((_, now), old)| now != old).map(|(new, _)| new).collect()
    }

    fn current(&self, window: &Entry) -> Rect {
        if window.maximized { self.work_area } else { window.normal }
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

    fn id(n: u64) -> WindowId {
        WindowId(n)
    }

    /// A stack with windows 1..=count, each 400x300.
    fn stack(count: u64) -> WindowStack {
        let mut stack = WindowStack::new(AREA);
        for n in 1..=count {
            stack.add(id(n), (400, 300));
        }
        stack
    }

    #[test]
    fn second_window_cascades() {
        let mut stack = WindowStack::new(AREA);
        let first = stack.add(id(1), (400, 300));
        let second = stack.add(id(2), (400, 300));
        assert_eq!((second.x - first.x, second.y - first.y), (32, 32));
    }

    #[test]
    fn cascade_never_leaves_the_work_area() {
        let mut stack = WindowStack::new(AREA);
        for n in 0..100 {
            let rect = stack.add(id(n), (400, 300));
            assert!(rect.x + rect.w <= AREA.w && rect.y + rect.h <= AREA.h, "{rect:?}");
        }
    }

    #[test]
    fn add_larger_than_work_area() {
        assert_eq!(WindowStack::new(AREA).add(id(1), (3000, 2000)), AREA);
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
        assert_eq!(stack.set_work_area(small), [(id(1), small)]);
        assert_eq!(stack.geometry(id(1)), Some(small));
    }

    #[test]
    fn shrink_keeps_window_reachable() {
        let mut stack = stack(2);
        stack.set_geometry(id(1), Rect::new(1200, 700, 400, 300));
        let changed = stack.set_work_area(Rect::new(0, 0, 800, 552));
        assert_eq!(changed, [(id(1), Rect::new(800 - 64, 552 - 32, 400, 300))]);
    }

    #[test]
    fn restored_window_is_reachable_after_a_shrink_while_maximized() {
        let mut stack = stack(1);
        stack.set_geometry(id(1), Rect::new(1200, 0, 400, 300));
        stack.toggle_maximize(id(1));
        stack.set_work_area(Rect::new(0, 0, 800, 552));
        assert_eq!(stack.toggle_maximize(id(1)), Some(Rect::new(800 - 64, 0, 400, 300)));
    }

    #[test]
    fn tiny_work_area_does_not_panic() {
        let mut stack = stack(2);
        stack.set_work_area(Rect::new(0, 0, 0, 0));
        stack.add(id(3), (400, 300));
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
