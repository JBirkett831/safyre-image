//! Layers laid over one another (straight-alpha "over").

use super::{Doc, Layer, image::Image};

/// `top` over `bottom`, both straight alpha.
pub fn over(bottom: [u8; 4], top: [u8; 4]) -> [u8; 4] {
    let ta = top[3] as f32 / 255.0;
    if ta >= 1.0 {
        return top;
    }
    if ta <= 0.0 {
        return bottom;
    }
    let ba = bottom[3] as f32 / 255.0;
    let a = ta + ba * (1.0 - ta);
    let mut out = [0u8; 4];
    for c in 0..3 {
        let v = (top[c] as f32 * ta + bottom[c] as f32 * ba * (1.0 - ta)) / a;
        out[c] = v.round().clamp(0.0, 255.0) as u8;
    }
    out[3] = (a * 255.0).round() as u8;
    out
}

/// Lay `layer` over `onto` (a picture-sized image), at the layer's offset.
pub fn draw_layer(onto: &mut Image, layer: &Layer) {
    let img = &layer.image;
    let place = super::image::Rect {
        x: layer.x,
        y: layer.y,
        w: img.w,
        h: img.h,
    };
    let Some(r) = place.intersect(onto.bounds()) else {
        return;
    };
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            let top = img.get((x - layer.x) as u32, (y - layer.y) as u32);
            if top[3] == 0 {
                continue;
            }
            let b = onto.get(x as u32, y as u32);
            onto.set(x as u32, y as u32, over(b, top));
        }
    }
}

/// The picture as it looks: every visible layer, bottom first.
pub fn flatten(doc: &Doc) -> Image {
    let mut out = Image::new(doc.w, doc.h);
    for l in doc.layers.iter().filter(|l| l.visible) {
        draw_layer(&mut out, l);
    }
    out
}
