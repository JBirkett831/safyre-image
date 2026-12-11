use super::compose::flatten;
use super::image::{Image, Rect};
use super::*;

fn solid(w: u32, h: u32, c: [u8; 4]) -> Image {
    let mut i = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            i.set(x, y, c);
        }
    }
    i
}

fn layer(img: Image) -> Layer {
    Layer::raster("L", img)
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (*x as i32 - y as i32).abs() <= 1)
}

#[test]
fn over_half_red_on_blue() {
    let mut d = Doc::from_image(solid(2, 2, [0, 0, 255, 255]), "blue");
    d.add_layer(layer(solid(2, 2, [255, 0, 0, 128])));
    let f = flatten(&d);
    assert!(near(f.get(0, 0), [128, 0, 127, 255]), "{:?}", f.get(0, 0));
}

#[test]
fn flatten_skips_hidden() {
    let mut d = Doc::from_image(solid(2, 2, [0, 0, 255, 255]), "blue");
    let i = d.add_layer(layer(solid(2, 2, [255, 0, 0, 255])));
    d.layers[i].visible = false;
    assert_eq!(flatten(&d).get(1, 1), [0, 0, 255, 255]);
}

#[test]
fn flatten_respects_offsets_and_clips() {
    let mut d = Doc::new(4, 4);
    let mut l = layer(solid(3, 3, [9, 9, 9, 255]));
    l.x = -2;
    l.y = -2;
    d.add_layer(l);
    let f = flatten(&d);
    assert_eq!(f.get(0, 0), [9, 9, 9, 255]);
    assert_eq!(f.get(1, 0), [0, 0, 0, 0]);
    assert_eq!(f.get(0, 1), [0, 0, 0, 0]);
}

#[test]
fn merge_down_keeps_look() {
    let mut d = Doc::from_image(solid(3, 3, [0, 200, 0, 255]), "g");
    let mut l = layer(solid(2, 2, [200, 0, 0, 100]));
    l.x = 1;
    l.y = 1;
    let i = d.add_layer(l);
    let before = flatten(&d);
    assert!(d.merge_down(i));
    assert_eq!(d.layers.len(), 1);
    assert_eq!(flatten(&d), before);
    assert!(!d.merge_down(0));
}

#[test]
fn remove_last_layer_keeps_one() {
    let mut d = Doc::new(2, 2);
    d.remove_layer(0);
    assert_eq!(d.layers.len(), 1);
    assert_eq!(d.current, 0);
}

#[test]
fn move_layer_reorders_and_tracks_current() {
    let mut d = Doc::new(2, 2);
    let a = d.layers[0].id;
    d.add_layer(Layer::raster("b", Image::new(2, 2)));
    let c = d.add_layer(Layer::raster("c", Image::new(2, 2)));
    assert_eq!(c, 2);
    d.move_layer(2, 0);
    assert_eq!(d.layers[0].name, "c");
    assert_eq!(d.current, 0);
    assert_eq!(d.layers[1].id, a);
}

#[test]
fn duplicate_names_copy() {
    let mut d = Doc::from_image(Image::new(2, 2), "eyes");
    let i = d.duplicate(0);
    assert_eq!(d.layers[i].name, "eyes copy");
    assert_ne!(d.layers[i].id, d.layers[0].id);
    assert_eq!(d.current, i);
}

#[test]
fn next_name_counts_up() {
    let mut d = Doc::new(2, 2);
    assert_eq!(d.layers[0].name, "Layer 1");
    assert_eq!(d.next_name(), "Layer 2");
    d.add_layer(Layer::raster("Layer 2", Image::new(1, 1)));
    assert_eq!(d.next_name(), "Layer 3");
}

#[test]
fn rect_intersect_union() {
    let a = Rect {
        x: 0,
        y: 0,
        w: 4,
        h: 4,
    };
    let b = Rect {
        x: 2,
        y: 3,
        w: 4,
        h: 4,
    };
    assert_eq!(
        a.intersect(b),
        Some(Rect {
            x: 2,
            y: 3,
            w: 2,
            h: 1
        })
    );
    assert_eq!(
        a.union(b),
        Rect {
            x: 0,
            y: 0,
            w: 6,
            h: 7
        }
    );
    assert_eq!(
        a.intersect(Rect {
            x: 9,
            y: 9,
            w: 1,
            h: 1
        }),
        None
    );
}

#[test]
fn crop_and_paste() {
    let mut i = Image::new(4, 4);
    i.set(2, 2, [1, 2, 3, 4]);
    let c = i.crop(Rect {
        x: 2,
        y: 2,
        w: 2,
        h: 2,
    });
    assert_eq!((c.w, c.h), (2, 2));
    assert_eq!(c.get(0, 0), [1, 2, 3, 4]);
    let mut j = Image::new(3, 3);
    j.paste(&c, -1, -1);
    assert_eq!(j.get(1, 1), [0, 0, 0, 0]);
    j.paste(&c, 1, 1);
    assert_eq!(j.get(1, 1), [1, 2, 3, 4]);
}

#[test]
fn merge_onto_hidden_is_refused() {
    let mut d = Doc::from_image(solid(2, 2, [1, 1, 1, 255]), "a");
    d.layers[0].visible = false;
    let i = d.add_layer(layer(solid(2, 2, [2, 2, 2, 255])));
    assert!(!d.merge_down(i));
    assert_eq!(d.layers.len(), 2);
    assert_eq!(d.layers[0].image.get(0, 0), [1, 1, 1, 255]);
}
