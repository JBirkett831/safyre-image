//! Freehand selection: the inside of a drawn outline.

use crate::doc::mask::Mask;

/// Sub-rows sampled per pixel row, for smooth edges.
const SUB: usize = 4;

/// The inside of the outline through `points` (picture pixels, closed back
/// to the first), even-odd, anti-aliased, on a `w`×`h` picture.
pub fn lasso(points: &[(f32, f32)], w: u32, h: u32) -> Mask {
    let mut m = Mask::new(w, h);
    if points.len() < 3 || w == 0 || h == 0 {
        return m;
    }
    let mut cover = vec![0.0f32; w as usize];
    let mut xs = Vec::new();
    for y in 0..h {
        cover.iter_mut().for_each(|c| *c = 0.0);
        for k in 0..SUB {
            let sy = y as f32 + (k as f32 + 0.5) / SUB as f32;
            xs.clear();
            for i in 0..points.len() {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                if (a.1 <= sy) != (b.1 <= sy) {
                    xs.push(a.0 + (sy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(f32::total_cmp);
            for span in xs.as_chunks::<2>().0 {
                let (x0, x1) = (span[0].clamp(0.0, w as f32), span[1].clamp(0.0, w as f32));
                if x1 <= x0 {
                    continue;
                }
                let (first, last) = (x0.floor() as usize, (x1.ceil() as usize).min(w as usize));
                for (px, c) in cover.iter_mut().enumerate().take(last).skip(first) {
                    let (l, r) = (px as f32, px as f32 + 1.0);
                    *c += (x1.min(r) - x0.max(l)).max(0.0);
                }
            }
        }
        for (x, c) in cover.iter().enumerate() {
            m.a[y as usize * w as usize + x] = (c / SUB as f32 * 255.0).round().min(255.0) as u8;
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lasso_square_covers_inside() {
        let m = lasso(&[(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0)], 10, 10);
        assert_eq!(m.get(5, 5), 255);
        assert_eq!(m.get(2, 2), 255);
        assert_eq!(m.get(1, 5), 0);
        assert_eq!(m.get(8, 5), 0);
        assert_eq!(m.count(), 36);
    }

    #[test]
    fn lasso_edges_antialiased() {
        let m = lasso(&[(2.5, 2.25), (7.5, 2.25), (7.5, 7.0), (2.5, 7.0)], 10, 10);
        let edge = m.get(2, 4);
        assert!(edge > 100 && edge < 160, "{edge}");
        let top = m.get(4, 2);
        assert!(top > 150 && top < 230, "{top}");
    }

    #[test]
    fn lasso_self_intersecting_even_odd() {
        // A bow tie: two triangles meeting in the middle.
        let m = lasso(
            &[(0.0, 0.0), (20.0, 20.0), (20.0, 0.0), (0.0, 20.0)],
            20,
            20,
        );
        assert_eq!(m.get(10, 2), 0, "between the wings");
        assert!(m.get(2, 10) > 200);
        assert!(m.get(17, 10) > 200);
    }

    #[test]
    fn too_few_points_is_empty() {
        assert_eq!(lasso(&[(1.0, 1.0), (5.0, 5.0)], 8, 8).count(), 0);
    }
}
