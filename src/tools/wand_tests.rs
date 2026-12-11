use super::*;
use crate::doc::image::Image;

fn fill(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let mut i = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            i.set(x, y, f(x, y));
        }
    }
    i
}

fn grey(v: u8) -> [u8; 4] {
    [v, v, v, 255]
}

fn at(m: &Mask, x: u32, y: u32) -> u8 {
    m.a[(y * m.w + x) as usize]
}

fn opts() -> WandOpts {
    WandOpts::default()
}

/// A tiny repeatable noise source.
fn noise(x: u32, y: u32, c: u32) -> u32 {
    let mut v =
        x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ c.wrapping_mul(83_492_791);
    v ^= v >> 13;
    v = v.wrapping_mul(0x5bd1_e995);
    v ^ (v >> 15)
}

fn dist(x: u32, y: u32, cx: f32, cy: f32) -> f32 {
    ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt()
}

#[test]
fn defaults() {
    assert_eq!(opts().tolerance, 32);
    assert!(opts().smooth);
}

#[test]
fn wand_solid_takes_connected_only() {
    // White, a black ring, white again inside the ring.
    let img = fill(60, 60, |x, y| {
        let d = dist(x, y, 30.0, 30.0);
        if (10.0..16.0).contains(&d) {
            grey(0)
        } else {
            grey(255)
        }
    });
    let m = wand(&img, 2, 2, opts());
    assert_eq!(at(&m, 2, 2), 255);
    assert_eq!(at(&m, 59, 59), 255);
    assert_eq!(at(&m, 30, 30), 0, "inside the ring isn't connected");
    assert_eq!(at(&m, 30, 17), 0, "the ring itself");
}

#[test]
fn wand_jpeg_speckle_stops_at_outline() {
    // Speckled near-white, a solid grey disk with pure-white highlights in it.
    let img = fill(80, 80, |x, y| {
        let d = dist(x, y, 40.0, 40.0);
        if d < 20.0 {
            if (38..41).contains(&x) && (38..41).contains(&y) {
                grey(255)
            } else {
                grey(80)
            }
        } else {
            let n = |c| 245 + (noise(x, y, c) % 11) as u8;
            [n(0), n(1), n(2), 255]
        }
    });
    let m = wand(&img, 3, 3, opts());
    let mut bg = (0, 0);
    for y in 0..80 {
        for x in 0..80 {
            let d = dist(x, y, 40.0, 40.0);
            if d > 21.5 {
                bg.0 += 1;
                if at(&m, x, y) >= 128 {
                    bg.1 += 1;
                }
            } else if d < 18.5 {
                assert!(at(&m, x, y) < 128, "subject pixel {x},{y} taken");
            }
        }
    }
    assert!(
        bg.1 as f32 >= bg.0 as f32 * 0.99,
        "only {}/{} of the background",
        bg.1,
        bg.0
    );
    assert_eq!(at(&m, 39, 39), 0, "highlight inside the subject stays");
}

#[test]
fn wand_gentle_gradient_flows() {
    let img = fill(50, 200, |_, y| grey(200 + (y * 55 / 199) as u8));
    let m = wand(&img, 25, 0, opts());
    assert_eq!(m.count(), 50 * 200);
}

fn checker(sq: u32, off: (u32, u32), x: u32, y: u32) -> [u8; 4] {
    if ((x + off.0) / sq + (y + off.1) / sq).is_multiple_of(2) {
        grey(0xcc)
    } else {
        grey(0xff)
    }
}

#[test]
fn wand_checker_takes_both_colours() {
    let img = fill(96, 96, |x, y| {
        if (40..60).contains(&x) && (40..60).contains(&y) {
            [220, 20, 20, 255]
        } else {
            checker(8, (0, 0), x, y)
        }
    });
    let m = wand(&img, 1, 1, opts());
    for y in 0..96 {
        for x in 0..96 {
            let inside = (40..60).contains(&x) && (40..60).contains(&y);
            let ring = (39..61).contains(&x) && (39..61).contains(&y);
            if inside {
                assert!(at(&m, x, y) < 128, "red {x},{y} taken");
            } else if !ring {
                assert!(at(&m, x, y) >= 128, "checker {x},{y} missed");
            }
        }
    }
}

#[test]
fn wand_checker_offset_and_blurred() {
    // 10 px squares, offset (3,7), with a 1 px soft step between squares.
    let sharp = fill(120, 90, |x, y| checker(10, (3, 7), x, y));
    let img = fill(120, 90, |x, y| {
        let mut s = [0u32; 3];
        let mut n = 0;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let (sx, sy) = (x as i32 + dx, y as i32 + dy);
                if sx >= 0 && sy >= 0 && sx < 120 && sy < 90 {
                    let c = sharp.get(sx as u32, sy as u32);
                    for k in 0..3 {
                        s[k] += c[k] as u32;
                    }
                    n += 1;
                }
            }
        }
        [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8, 255]
    });
    let m = wand(&img, 60, 45, opts());
    assert!(
        m.count() as f32 >= 120.0 * 90.0 * 0.99,
        "took {}",
        m.count()
    );
}

#[test]
fn wand_stripes_two_colour() {
    let img = fill(90, 60, |x, _| {
        if (x / 6).is_multiple_of(2) {
            [20, 60, 220, 255]
        } else {
            grey(255)
        }
    });
    let m = wand(&img, 0, 0, opts());
    assert!(m.count() as f32 >= 90.0 * 60.0 * 0.99, "took {}", m.count());
}

#[test]
fn half_and_half_is_not_a_pattern() {
    // A plain edge between two colours must not count as a pattern.
    let img = fill(80, 80, |x, _| if x < 40 { grey(255) } else { grey(20) });
    let m = wand(&img, 38, 40, opts());
    assert!(at(&m, 10, 10) >= 128);
    assert_eq!(at(&m, 60, 40), 0);
}

#[test]
fn wand_tolerance_zero_exact() {
    let img = fill(10, 1, |x, _| if x < 5 { grey(100) } else { grey(101) });
    let m = wand(
        &img,
        0,
        0,
        WandOpts {
            tolerance: 0,
            smooth: false,
        },
    );
    assert_eq!(m.count(), 5);
}

#[test]
fn transparent_pixels_match_each_other() {
    let img = fill(10, 10, |x, _| {
        if x < 7 {
            [x as u8 * 30, 0, 9, 0]
        } else {
            grey(0)
        }
    });
    let m = wand(
        &img,
        0,
        0,
        WandOpts {
            tolerance: 0,
            smooth: false,
        },
    );
    assert_eq!(m.count(), 70);
}

#[test]
fn smooth_edge_has_partial_coverage() {
    let img = fill(60, 60, |x, y| {
        if dist(x, y, 30.0, 30.0) < 15.0 {
            grey(0)
        } else {
            grey(255)
        }
    });
    let m = wand(&img, 0, 0, opts());
    assert!(m.a.iter().any(|&a| a > 0 && a < 255));
    let hard = wand(
        &img,
        0,
        0,
        WandOpts {
            smooth: false,
            ..opts()
        },
    );
    assert!(hard.a.iter().all(|&a| a == 0 || a == 255));
}

#[test]
fn remove_background_border_seeded() {
    let checky = fill(96, 96, |x, y| {
        if (40..60).contains(&x) && (40..60).contains(&y) {
            [220, 20, 20, 255]
        } else {
            checker(8, (0, 0), x, y)
        }
    });
    let a = remove_background(&checky, opts());
    let b = wand(&checky, 1, 1, opts());
    assert_eq!(a.count(), b.count());
    let ring = fill(60, 60, |x, y| {
        let d = dist(x, y, 30.0, 30.0);
        if (10.0..16.0).contains(&d) {
            grey(0)
        } else {
            grey(255)
        }
    });
    assert_eq!(
        remove_background(&ring, opts()).count(),
        wand(&ring, 0, 0, opts()).count()
    );
    let busy = fill(64, 64, |x, y| {
        let n = |c| (noise(x, y, c) % 256) as u8;
        [n(0), n(1), n(2), 255]
    });
    assert_eq!(remove_background(&busy, opts()).count(), 0);
}

#[test]
fn mask_basics() {
    let mut m = Mask::new(4, 3);
    assert_eq!(m.bounds(), None);
    m.a[5] = 255;
    m.a[6] = 100;
    assert_eq!(m.count(), 1);
    assert_eq!(
        m.bounds(),
        Some(crate::doc::image::Rect {
            x: 1,
            y: 1,
            w: 2,
            h: 1
        })
    );
    let mut o = Mask::new(4, 3);
    o.a[0] = 200;
    m.union(&o);
    assert_eq!(m.a[0], 200);
    m.invert();
    assert_eq!(m.a[5], 0);
    assert_eq!(m.a[1], 255);
}

#[test]
#[ignore]
fn wand_4000px_under_one_second() {
    let img = fill(4000, 4000, |x, y| {
        if (1500..2500).contains(&x) && (1500..2500).contains(&y) {
            grey(0)
        } else {
            grey(250)
        }
    });
    let t = std::time::Instant::now();
    let m = wand(&img, 0, 0, opts());
    let took = t.elapsed();
    assert!(m.count() > 14_000_000);
    assert!(took.as_secs_f32() < 1.0, "took {took:?}");
}

#[test]
fn wand_checker_spares_light_skin() {
    // A fake checkerboard round a light skin-coloured face.
    let img = fill(120, 120, |x, y| {
        if dist(x, y, 60.0, 60.0) < 30.0 {
            [241, 201, 165, 255]
        } else {
            checker(10, (0, 0), x, y)
        }
    });
    let m = wand(&img, 3, 3, opts());
    assert_eq!(at(&m, 60, 60), 0, "the face was taken");
    assert!(at(&m, 60, 45) < 128);
    assert!(at(&m, 110, 110) >= 128);
}

#[test]
#[ignore]
fn remove_background_fast_on_busy_picture() {
    let img = fill(1000, 1000, |x, y| {
        let n = |c| (noise(x, y, c) % 256) as u8;
        [n(0), n(1), n(2), 255]
    });
    let t = std::time::Instant::now();
    let m = remove_background(&img, opts());
    assert_eq!(m.count(), 0);
    assert!(t.elapsed().as_secs_f32() < 1.0, "took {:?}", t.elapsed());
}

#[test]
#[ignore]
fn remove_background_fast_on_photo_sized_picture() {
    // White background, a subject touching the bottom edge.
    let img = fill(2000, 1500, |x, y| {
        if dist(x, y, 1000.0, 1500.0) < 600.0 {
            [90, 60, 40, 255]
        } else {
            grey(252)
        }
    });
    let t = std::time::Instant::now();
    let m = remove_background(&img, opts());
    assert!(m.count() > 1_500_000);
    assert!(t.elapsed().as_secs_f32() < 1.0, "took {:?}", t.elapsed());
}
