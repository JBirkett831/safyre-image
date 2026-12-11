//! Drawing the picture: a checkerboard where it's see-through, each layer
//! as its own texture (updated only where it changed), and the selection's
//! marching ants.

// GL calls are `unsafe` in glow; allowed in `render` only.
#![allow(unsafe_code)]

use std::collections::HashMap;

use anyhow::anyhow;
use glow::HasContext;

use crate::{
    doc::{Doc, image::Rect, mask::Mask},
    view::View,
};

/// Past this many changed areas in one layer, upload their bounds at once.
const MAX_RECTS: usize = 16;

/// Changed areas per layer, overlapping ones merged; a layer with very
/// many becomes one area holding them all.
pub fn merge_dirty(dirty: Vec<(u64, Rect)>) -> Vec<(u64, Rect)> {
    let mut by: Vec<(u64, Vec<Rect>)> = Vec::new();
    for (id, r) in dirty {
        match by.iter_mut().find(|(i, _)| *i == id) {
            Some((_, v)) => v.push(r),
            None => by.push((id, vec![r])),
        }
    }
    let mut out = Vec::new();
    for (id, mut rs) in by {
        if rs.len() > MAX_RECTS {
            let all = rs.iter().skip(1).fold(rs[0], |a, b| a.union(*b));
            out.push((id, all));
            continue;
        }
        // Merge until no two overlap.
        let mut merged = true;
        while merged {
            merged = false;
            'outer: for i in 0..rs.len() {
                for j in i + 1..rs.len() {
                    if rs[i].intersect(rs[j]).is_some() {
                        let u = rs[i].union(rs[j]);
                        rs.swap_remove(j);
                        rs[i] = u;
                        merged = true;
                        break 'outer;
                    }
                }
            }
        }
        out.extend(rs.into_iter().map(|r| (id, r)));
    }
    out
}

struct LayerTex {
    tex: glow::Texture,
    w: u32,
    h: u32,
}

struct Uniforms {
    screen: Option<glow::UniformLocation>,
    center: Option<glow::UniformLocation>,
    half_quad: Option<glow::UniformLocation>,
    mode: Option<glow::UniformLocation>,
    alpha: Option<glow::UniformLocation>,
    time: Option<glow::UniformLocation>,
}

pub struct Canvas {
    program: glow::Program,
    vao: glow::VertexArray,
    u: Uniforms,
    layers: HashMap<u64, LayerTex>,
    mask: Option<LayerTex>,
}

impl Canvas {
    pub fn new(gl: &glow::Context) -> anyhow::Result<Canvas> {
        // SAFETY: the context is current on this thread; everything made
        // here is used only with it.
        unsafe {
            let program = gl.create_program().map_err(|e| anyhow!(e))?;
            let mut shaders = Vec::new();
            for (kind, src) in [
                (glow::VERTEX_SHADER, include_str!("shaders/quad.vert")),
                (glow::FRAGMENT_SHADER, include_str!("shaders/canvas.frag")),
            ] {
                let s = gl.create_shader(kind).map_err(|e| anyhow!(e))?;
                gl.shader_source(s, src);
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    return Err(anyhow!("canvas shader: {}", gl.get_shader_info_log(s)));
                }
                gl.attach_shader(program, s);
                shaders.push(s);
            }
            gl.bind_attrib_location(program, 0, "corner");
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(anyhow!("canvas link: {}", gl.get_program_info_log(program)));
            }
            for s in shaders {
                gl.detach_shader(program, s);
                gl.delete_shader(s);
            }
            let vao = gl.create_vertex_array().map_err(|e| anyhow!(e))?;
            gl.bind_vertex_array(Some(vao));
            let vbo = gl.create_buffer().map_err(|e| anyhow!(e))?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let corners: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
            let bytes: Vec<u8> = corners.iter().flat_map(|f| f.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
            let loc = |n: &str| gl.get_uniform_location(program, n);
            let u = Uniforms {
                screen: loc("screen"),
                center: loc("center"),
                half_quad: loc("half_quad"),
                mode: loc("mode"),
                alpha: loc("alpha"),
                time: loc("time"),
            };
            gl.use_program(Some(program));
            gl.uniform_1_i32(loc("tex").as_ref(), 0);
            Ok(Canvas {
                program,
                vao,
                u,
                layers: HashMap::new(),
                mask: None,
            })
        }
    }

    fn texture(
        gl: &glow::Context,
        w: u32,
        h: u32,
        format: u32,
        data: &[u8],
    ) -> Option<glow::Texture> {
        // SAFETY: context current; `data` is w*h pixels of `format`.
        unsafe {
            let tex = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            for (p, v) in [
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, p, v as i32);
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            let internal = if format == glow::RED {
                glow::R8
            } else {
                glow::RGBA8
            };
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                internal as i32,
                w as i32,
                h as i32,
                0,
                format,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(data)),
            );
            Some(tex)
        }
    }

    /// Bring the layer textures up to date: new or resized layers whole,
    /// others only in their `dirty` areas (layer pixels); gone layers freed.
    pub fn sync(&mut self, gl: &glow::Context, doc: &Doc, dirty: &[(u64, Rect)]) {
        let live: std::collections::HashSet<u64> = doc.layers.iter().map(|l| l.id).collect();
        self.layers.retain(|id, t| {
            let keep = live.contains(id);
            if !keep {
                // SAFETY: the texture belongs to this context.
                unsafe { gl.delete_texture(t.tex) }
            }
            keep
        });
        let dirty = merge_dirty(dirty.to_vec());
        for l in &doc.layers {
            let (w, h) = (l.image.w.max(1), l.image.h.max(1));
            let fresh = match self.layers.get(&l.id) {
                Some(t) => t.w != w || t.h != h,
                None => true,
            };
            if fresh {
                if let Some(old) = self.layers.remove(&l.id) {
                    // SAFETY: as above.
                    unsafe { gl.delete_texture(old.tex) }
                }
                let empty = [0u8; 4];
                let data = if l.image.px.is_empty() {
                    &empty[..]
                } else {
                    &l.image.px[..]
                };
                if let Some(tex) = Self::texture(gl, w, h, glow::RGBA, data) {
                    self.layers.insert(l.id, LayerTex { tex, w, h });
                }
                continue;
            }
            let Some(t) = self.layers.get(&l.id) else {
                continue;
            };
            for (_, r) in dirty.iter().filter(|(id, _)| *id == l.id) {
                let Some(r) = r.intersect(l.image.bounds()) else {
                    continue;
                };
                // SAFETY: context current; the rows read lie inside the
                // layer's pixels (row length = layer width).
                unsafe {
                    gl.bind_texture(glow::TEXTURE_2D, Some(t.tex));
                    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                    gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, l.image.w as i32);
                    gl.pixel_store_i32(glow::UNPACK_SKIP_PIXELS, r.x);
                    gl.pixel_store_i32(glow::UNPACK_SKIP_ROWS, r.y);
                    gl.tex_sub_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        r.x,
                        r.y,
                        r.w as i32,
                        r.h as i32,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(&l.image.px)),
                    );
                    gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
                    gl.pixel_store_i32(glow::UNPACK_SKIP_PIXELS, 0);
                    gl.pixel_store_i32(glow::UNPACK_SKIP_ROWS, 0);
                }
            }
        }
    }

    /// The selection changed (None: nothing selected).
    pub fn set_mask(&mut self, gl: &glow::Context, mask: Option<&Mask>) {
        if let Some(old) = self.mask.take() {
            // SAFETY: the texture belongs to this context.
            unsafe { gl.delete_texture(old.tex) }
        }
        if let Some(m) = mask
            && m.w > 0
            && m.h > 0
            && let Some(tex) = Self::texture(gl, m.w, m.h, glow::RED, &m.a)
        {
            self.mask = Some(LayerTex {
                tex,
                w: m.w,
                h: m.h,
            });
        }
    }

    fn quad(&self, gl: &glow::Context, mode: i32, [x, y, w, h]: [f32; 4], alpha: f32) {
        // SAFETY: context current; program and VAO bound by `draw`.
        unsafe {
            gl.uniform_1_i32(self.u.mode.as_ref(), mode);
            gl.uniform_2_f32(self.u.center.as_ref(), x + w / 2.0, y + h / 2.0);
            gl.uniform_2_f32(self.u.half_quad.as_ref(), w / 2.0, h / 2.0);
            gl.uniform_1_f32(self.u.alpha.as_ref(), alpha);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    /// Draw the picture under `view` on a `win` logical window of `phys`
    /// pixels at `scale`; `time` moves the ants. `stretched`: a layer shown
    /// at another place and size (x, y, w, h) while it's being resized.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        gl: &glow::Context,
        doc: &Doc,
        view: &View,
        win: (f32, f32),
        phys: (u32, u32),
        scale: f32,
        time: f32,
        stretched: Option<(u64, [f32; 4])>,
    ) {
        let (px, py) = view.pan;
        let (pw, ph) = (doc.w as f32 * view.zoom, doc.h as f32 * view.zoom);
        // SAFETY: context current; everything used belongs to it.
        unsafe {
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));
            gl.uniform_2_f32(self.u.screen.as_ref(), win.0, win.1);
            gl.uniform_1_f32(self.u.time.as_ref(), time);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            // Only the picture's own area shows layers.
            let sx = (px * scale).floor().max(0.0);
            let sy = ((win.1 - py - ph) * scale).floor().max(0.0);
            let sw = ((px + pw) * scale).ceil().min(phys.0 as f32) - sx;
            let sh = ((win.1 - py) * scale).ceil().min(phys.1 as f32) - sy;
            if sw <= 0.0 || sh <= 0.0 {
                return;
            }
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(sx as i32, sy as i32, sw as i32, sh as i32);
        }
        self.quad(gl, 0, [px, py, pw, ph], 1.0);
        let filter = if view.zoom >= 2.0 {
            glow::NEAREST
        } else {
            glow::LINEAR
        } as i32;
        for l in doc.layers.iter().filter(|l| l.visible) {
            let Some(t) = self.layers.get(&l.id) else {
                continue;
            };
            // SAFETY: as above.
            unsafe {
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(t.tex));
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter);
            }
            let [lx, ly, lw, lh] = match stretched {
                Some((id, r)) if id == l.id => r,
                _ => [l.x as f32, l.y as f32, l.image.w as f32, l.image.h as f32],
            };
            let (x, y) = view.to_screen((lx, ly));
            self.quad(gl, 1, [x, y, lw * view.zoom, lh * view.zoom], 1.0);
        }
        if let Some(m) = &self.mask {
            // SAFETY: as above.
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(m.tex));
            }
            self.quad(
                gl,
                2,
                [px, py, m.w as f32 * view.zoom, m.h as f32 * view.zoom],
                1.0,
            );
        }
        // SAFETY: as above.
        unsafe { gl.disable(glow::SCISSOR_TEST) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::image::Rect;

    fn r(x: i32, y: i32, w: u32, h: u32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn dirty_rects_merge() {
        let got = merge_dirty(vec![
            (1, r(0, 0, 4, 4)),
            (2, r(9, 9, 1, 1)),
            (1, r(2, 2, 4, 4)),
            (1, r(50, 50, 2, 2)),
        ]);
        let mine: Vec<_> = got
            .iter()
            .filter(|(id, _)| *id == 1)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(mine.len(), 2, "{mine:?}");
        assert!(mine.contains(&r(0, 0, 6, 6)));
        assert!(mine.contains(&r(50, 50, 2, 2)));
        assert_eq!(got.iter().filter(|(id, _)| *id == 2).count(), 1);
    }

    #[test]
    fn many_rects_become_one() {
        let many: Vec<_> = (0..20).map(|i| (7u64, r(i * 10, 0, 2, 2))).collect();
        let got = merge_dirty(many);
        assert_eq!(got, vec![(7, r(0, 0, 192, 2))]);
    }
}
