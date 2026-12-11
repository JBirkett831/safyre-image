use crate::doc::compose::flatten;
use crate::doc::image::{Image, Rect};
use crate::doc::mask::Mask;
use crate::doc::{Doc, Layer};

fn solid(w: u32, h: u32, c: [u8; 4]) -> Image {
    let mut i = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            i.set(x, y, c);
        }
    }
    i
}

fn sel(w: u32, h: u32, r: Rect, v: u8) -> Mask {
    let mut m = Mask::new(w, h);
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            m.a[(y as u32 * w + x as u32) as usize] = v;
        }
    }
    m
}

#[test]
fn delete_selection_partial_coverage() {
    let mut d = Doc::from_image(solid(4, 4, [10, 20, 30, 200]), "a");
    d.selection = Some(sel(
        4,
        4,
        Rect {
            x: 1,
            y: 1,
            w: 2,
            h: 1,
        },
        128,
    ));
    let r = d.delete_selection().unwrap();
    assert_eq!(
        r,
        Rect {
            x: 1,
            y: 1,
            w: 2,
            h: 1
        }
    );
    assert_eq!(d.layers[0].image.get(1, 1)[3], 100);
    assert_eq!(d.layers[0].image.get(0, 0)[3], 200);
}

#[test]
fn cut_to_layer_keeps_look() {
    let mut d = Doc::from_image(solid(6, 6, [200, 50, 50, 255]), "char");
    d.layers[0].pixels().set(2, 3, [0, 200, 180, 255]);
    let before = flatten(&d);
    d.selection = Some(sel(
        6,
        6,
        Rect {
            x: 2,
            y: 2,
            w: 2,
            h: 2,
        },
        255,
    ));
    let i = d.cut_to_layer().unwrap();
    assert_eq!(d.layers.len(), 2);
    assert_eq!(d.current, i);
    let l = &d.layers[i];
    assert_eq!(l.name, "char cut");
    assert_eq!((l.x, l.y, l.image.w, l.image.h), (2, 2, 2, 2));
    assert_eq!(l.image.get(0, 1), [0, 200, 180, 255]);
    assert_eq!(d.layers[0].image.get(2, 3)[3], 0);
    assert_eq!(flatten(&d), before);
}

#[test]
fn copy_to_layer_leaves_original() {
    let mut d = Doc::from_image(solid(4, 4, [1, 2, 3, 255]), "a");
    d.selection = Some(sel(
        4,
        4,
        Rect {
            x: 0,
            y: 0,
            w: 1,
            h: 1,
        },
        255,
    ));
    let i = d.copy_to_layer().unwrap();
    assert_eq!(d.layers[i].name, "a copy");
    assert_eq!(d.layers[0].image.get(0, 0), [1, 2, 3, 255]);
}

#[test]
fn selection_respects_layer_offset() {
    let mut d = Doc::new(10, 10);
    let mut l = Layer::raster("off", solid(4, 4, [9, 9, 9, 255]));
    l.x = 5;
    l.y = 5;
    d.add_layer(l);
    d.selection = Some(sel(
        10,
        10,
        Rect {
            x: 6,
            y: 6,
            w: 1,
            h: 1,
        },
        255,
    ));
    let img = d.copy_selection().unwrap();
    assert_eq!((img.w, img.h), (1, 1));
    assert_eq!(img.get(0, 0), [9, 9, 9, 255]);
    let r = d.delete_selection().unwrap();
    assert_eq!(
        r,
        Rect {
            x: 6,
            y: 6,
            w: 1,
            h: 1
        }
    );
    assert_eq!(d.layers[1].image.get(1, 1)[3], 0);
}

#[test]
fn selection_off_the_layer_is_none() {
    let mut d = Doc::new(10, 10);
    let mut l = Layer::raster("small", solid(2, 2, [9, 9, 9, 255]));
    l.x = 8;
    l.y = 8;
    d.add_layer(l);
    d.selection = Some(sel(
        10,
        10,
        Rect {
            x: 0,
            y: 0,
            w: 3,
            h: 3,
        },
        255,
    ));
    assert!(d.copy_selection().is_none());
    assert!(d.delete_selection().is_none());
    assert!(d.cut_to_layer().is_none());
}

#[test]
fn no_selection_is_none() {
    let mut d = Doc::new(4, 4);
    assert!(d.copy_selection().is_none());
    assert!(d.delete_selection().is_none());
    assert!(d.cut_to_layer().is_none());
}
