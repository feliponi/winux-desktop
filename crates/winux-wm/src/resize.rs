use crate::{
    Edges, Rect,
    geometry::{REACHABLE_WIDTH, TITLE_BAR},
};

/// Resizes `start` by a pointer movement of `delta`. The sides not in `edges` never move, also
/// when a size limit is reached. If the limits contradict each other, the minimum wins.
pub fn resize(
    start: Rect,
    edges: Edges,
    delta: (i32, i32),
    min: (i32, i32),
    max: Option<(i32, i32)>,
) -> Rect {
    let max = max.unwrap_or((i32::MAX, i32::MAX));
    let (x, w) = resize_axis((start.x, start.w), (edges.left, edges.right), delta.0, min.0, max.0);
    let (y, h) = resize_axis((start.y, start.h), (edges.top, edges.bottom), delta.1, min.1, max.1);
    Rect { x, y, w, h }
}

fn resize_axis(
    (position, length): (i32, i32),
    (near, far): (bool, bool),
    delta: i32,
    min: i32,
    max: i32,
) -> (i32, i32) {
    let wanted = match (near, far) {
        (true, _) => length - delta,
        (_, true) => length + delta,
        _ => return (position, length),
    };
    let new = wanted.min(max).max(min.max(1));
    (if near { position + length - new } else { position }, new)
}

/// Limits a resize movement so that the window can still be grabbed afterwards: its title bar stays
/// inside `area` and it cannot be made to disappear past a side.
pub fn limit_resize(start: Rect, edges: Edges, delta: (i32, i32), area: Rect) -> (i32, i32) {
    // A window that is out of reach already may stay where it is, but not get worse.
    let (mut dx, mut dy) = delta;
    if edges.left {
        dx = dx.min((area.x + area.w - REACHABLE_WIDTH - start.x).max(0));
    } else if edges.right {
        dx = dx.max((area.x + REACHABLE_WIDTH - start.x - start.w).min(0));
    }
    if edges.top {
        let lowest = (area.y + area.h - TITLE_BAR - start.y).max(0);
        dy = dy.min(lowest).max((area.y - start.y).min(0));
    }
    (dx, dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0, 40, 1000, 700);

    #[test]
    fn top_edge_stays_inside_the_area() {
        assert_eq!(limit_resize(START, edges("t"), (0, -90), AREA), (0, -60));
        assert_eq!(limit_resize(START, edges("tl"), (-300, -90), AREA), (-300, -60));
        assert_eq!(limit_resize(START, edges("t"), (0, 900), AREA), (0, 608));
    }

    #[test]
    fn narrowing_a_window_past_the_side_leaves_a_part_to_grab() {
        let left = Rect::new(-300, 100, 400, 300);
        assert_eq!(limit_resize(left, edges("r"), (-200, 0), AREA), (-36, 0));
        let right = Rect::new(900, 100, 400, 300);
        assert_eq!(limit_resize(right, edges("l"), (90, 0), AREA), (36, 0));
    }

    #[test]
    fn a_window_already_out_of_reach_does_not_jump() {
        let above = Rect::new(-380, 10, 400, 300);
        assert_eq!(limit_resize(above, edges("tr"), (0, 0), AREA), (0, 0));
    }

    #[test]
    fn free_edges_are_not_limited() {
        assert_eq!(limit_resize(START, edges("br"), (50, 900), AREA), (50, 900));
    }

    const START: Rect = Rect::new(100, 100, 400, 300);
    const MIN: (i32, i32) = (200, 100);

    fn edges(names: &str) -> Edges {
        Edges {
            left: names.contains('l'),
            right: names.contains('r'),
            top: names.contains('t'),
            bottom: names.contains('b'),
        }
    }

    #[test]
    fn resize_right_bottom() {
        let result = resize(START, edges("rb"), (50, 20), MIN, None);
        assert_eq!(result, Rect::new(100, 100, 450, 320));
    }

    #[test]
    fn resize_left_stops_at_min() {
        let result = resize(START, edges("l"), (500, 0), MIN, None);
        assert_eq!(result, Rect::new(300, 100, 200, 300));
    }

    #[test]
    fn resize_top_stops_at_min() {
        let result = resize(START, edges("t"), (0, 500), MIN, None);
        assert_eq!(result, Rect::new(100, 300, 400, 100));
    }

    #[test]
    fn resize_respects_max() {
        let start = Rect::new(0, 0, 400, 300);
        let result = resize(start, edges("r"), (900, 0), MIN, Some((600, 600)));
        assert_eq!(result, Rect::new(0, 0, 600, 300));
    }

    #[test]
    fn resize_survives_a_maximum_below_the_minimum() {
        let result = resize(START, edges("rb"), (10, 10), MIN, Some((50, 50)));
        assert_eq!(result, Rect::new(100, 100, 200, 100));
    }
}
