//! Points of the shapes drawn in the bitmap editor (decision 0046). Points may
//! be outside the picture: the bitmap leaves them out.

pub type Point = (i32, i32);

/// Segment, ends included (Bresenham's algorithm).
pub fn line(from: Point, to: Point) -> Vec<Point> {
    let (mut x, mut y) = from;
    let (dx, dy) = ((to.0 - x).abs(), -(to.1 - y).abs());
    let (sx, sy) = ((to.0 - x).signum(), (to.1 - y).signum());
    let mut err = dx + dy;
    let mut out = vec![from];
    while (x, y) != to {
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
        out.push((x, y));
    }
    out
}

/// Rectangle between two corners, both included.
pub fn rectangle(a: Point, b: Point, filled: bool) -> Vec<Point> {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
        .filter(|&(x, y)| filled || x == x0 || x == x1 || y == y0 || y == y1)
        .collect()
}

/// Ellipse filling the rectangle between two corners, both included.
pub fn ellipse(a: Point, b: Point, filled: bool) -> Vec<Point> {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    // Twice the distances to the centre, so that everything is an integer.
    let (w, h) = (i64::from(x1 - x0 + 1), i64::from(y1 - y0 + 1));
    let inside = |x: i32, y: i32| {
        let dx = i64::from(2 * x - x0 - x1);
        let dy = i64::from(2 * y - y0 - y1);
        dx * dx * h * h + dy * dy * w * w <= w * w * h * h
    };
    (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            inside(x, y)
                && (filled
                    || !inside(x - 1, y)
                    || !inside(x + 1, y)
                    || !inside(x, y - 1)
                    || !inside(x, y + 1))
        })
        .collect()
}

/// `points` drawn with a round pen of `w` × `h` pixels, each pixel once.
pub fn with_pen(points: &[Point], (w, h): (i32, i32)) -> Vec<Point> {
    let (left, top) = (-((w - 1) / 2), -((h - 1) / 2));
    let pen = ellipse((left, top), (left + w - 1, top + h - 1), true);
    let mut seen = std::collections::HashSet::new();
    points
        .iter()
        .flat_map(|&(x, y)| pen.iter().map(move |&(px, py)| (x + px, y + py)))
        .filter(|&p| seen.insert(p))
        .collect()
}

/// `to` moved so that the shape started at `from` is a square or a circle, or
/// the line horizontal, vertical or diagonal, on the screen where a pixel is
/// `pixel_width` times as wide as high.
pub fn constrained(from: Point, to: Point, is_line: bool, pixel_width: i32) -> Point {
    let (dx, dy) = ((to.0 - from.0) * pixel_width, to.1 - from.1);
    if is_line && dx.abs() > 2 * dy.abs() {
        return (to.0, from.1);
    }
    if is_line && dy.abs() > 2 * dx.abs() {
        return (from.0, to.1);
    }
    let side = dx.abs().max(dy.abs());
    let sign = |d: i32| if d < 0 { -1 } else { 1 };
    (
        from.0 + side / pixel_width * sign(dx),
        from.1 + side * sign(dy),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        assert_eq!(line((0, 0), (3, 1)), [(0, 0), (1, 0), (2, 1), (3, 1)]);
        assert_eq!(line((2, 5), (2, 3)), [(2, 5), (2, 4), (2, 3)]);
        assert_eq!(rectangle((2, 2), (0, 0), true).len(), 9);
        assert_eq!(rectangle((0, 0), (2, 2), false).len(), 8);

        // Same picture whatever the corner it starts from, and symmetric.
        let e = ellipse((0, 0), (9, 5), false);
        assert_eq!(e, ellipse((9, 5), (0, 0), false));
        assert!(e.iter().all(|&(x, y)| e.contains(&(9 - x, 5 - y))));
        assert!(!e.contains(&(0, 0)) && !e.contains(&(5, 3)));
        assert!(ellipse((0, 0), (9, 5), true).contains(&(5, 3)));
        assert_eq!(ellipse((4, 4), (4, 4), false), [(4, 4)]);

        assert_eq!(with_pen(&[(3, 3)], (1, 1)), [(3, 3)]);
        assert_eq!(with_pen(&[(3, 3)], (2, 2)).len(), 4);
        assert_eq!(
            with_pen(&[(3, 3), (4, 3)], (2, 2)).len(),
            6,
            "no pixel twice"
        );
    }

    #[test]
    fn constrained_ends() {
        assert_eq!(constrained((0, 0), (10, 3), true, 1), (10, 0));
        assert_eq!(constrained((0, 0), (1, -9), true, 1), (0, -9));
        assert_eq!(constrained((0, 0), (10, -8), true, 1), (10, -10));
        assert_eq!(constrained((5, 5), (1, 7), false, 1), (1, 9));
        // Wide pixels: half as many across.
        assert_eq!(constrained((0, 0), (5, 3), false, 2), (5, 10));
        assert_eq!(constrained((0, 0), (1, 8), false, 2), (4, 8));
    }
}
