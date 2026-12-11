//! The beads, pills and labels for this frame, from the editor's state.

use crate::{
    editor::{ColourFor, Control, Editor, LayerAction, PicAction, SWATCHES, Target},
    ui::{
        layout::{BEAD_R, TOOLS, Tool, layer_beads, picture_bead, pill_at, tool_beads},
        scene::{Area, Item, Scene, UI_SIZE},
    },
};

const ROW: f32 = 24.0;
const PAD: f32 = 12.0;
/// Beads this close to the pointer fade while painting or dragging.
const FADE_NEAR: f32 = 60.0;

fn icon_of(t: Tool) -> &'static str {
    match t {
        Tool::Move => "move",
        Tool::Wand => "wand",
        Tool::Lasso => "lasso",
        Tool::Brush => "brush",
        Tool::Eraser => "eraser",
        Tool::Text => "text",
        Tool::Recolour => "recolour",
        Tool::Transform => "transform",
    }
}

struct B<'a> {
    s: Scene<Target>,
    ed: &'a Editor,
}

impl B<'_> {
    fn fade(&self, p: (f32, f32)) -> f32 {
        let d = ((p.0 - self.ed.pointer.0).powi(2) + (p.1 - self.ed.pointer.1).powi(2)).sqrt();
        if self.ed.busy() && d < FADE_NEAR {
            0.25
        } else {
            1.0
        }
    }

    fn bead(&mut self, p: (f32, f32), icon: &'static str, dark: bool, t: Target) {
        let a = self.fade(p);
        self.s.items.push(Item::Bead {
            x: p.0,
            y: p.1,
            r: BEAD_R,
            selected: false,
            alpha: a,
        });
        if dark {
            self.s.items.push(Item::Dot {
                x: p.0,
                y: p.1,
                r: BEAD_R - 1.0,
                rgba: [17, 17, 17, 255],
                alpha: a,
            });
        }
        self.s.items.push(Item::Icon {
            x: p.0,
            y: p.1,
            size: BEAD_R * 1.15,
            name: icon,
            grey: if dark { 0.97 } else { 0.07 },
            alpha: a,
        });
        self.s.targets.push((
            Area::Circle {
                x: p.0,
                y: p.1,
                r: BEAD_R + 2.0,
            },
            t,
        ));
    }

    fn label(&mut self, x: f32, y: f32, text: impl Into<String>, grey: f32) {
        self.s.items.push(Item::Label {
            x,
            y,
            text: text.into(),
            size: UI_SIZE,
            grey,
            alpha: 1.0,
        });
    }

    fn pill(&mut self, c: (f32, f32), size: (f32, f32)) {
        self.s.items.push(Item::Pill {
            x: c.0,
            y: c.1,
            w: size.0,
            h: size.1,
            alpha: 0.96,
        });
        self.s.targets.push((
            Area::Rect {
                x: c.0 - size.0 / 2.0,
                y: c.1 - size.1 / 2.0,
                w: size.0,
                h: size.1,
            },
            Target::Backing,
        ));
    }

    fn row(&mut self, c: (f32, f32), w: f32, text: impl Into<String>, t: Target, on: bool) {
        if on {
            self.s.items.push(Item::Pill {
                x: c.0,
                y: c.1,
                w: w - 8.0,
                h: ROW - 4.0,
                alpha: 0.9,
            });
        }
        self.label(c.0, c.1, text, if on { 0.0 } else { 0.07 });
        self.s.targets.push((
            Area::Rect {
                x: c.0 - w / 2.0,
                y: c.1 - ROW / 2.0,
                w,
                h: ROW,
            },
            t,
        ));
    }

    /// A pill of rows next to `anchor`; each row (text, target, highlighted).
    fn list(
        &mut self,
        anchor: (f32, f32),
        w: f32,
        rows: Vec<(String, Target, bool)>,
    ) -> (f32, f32) {
        let size = (w, rows.len() as f32 * ROW + PAD);
        let c = pill_at(anchor, size, self.ed.win);
        self.pill(c, size);
        let top = c.1 - size.1 / 2.0 + PAD / 2.0 + ROW / 2.0;
        for (k, (text, t, on)) in rows.into_iter().enumerate() {
            self.row((c.0, top + k as f32 * ROW), w, text, t, on);
        }
        c
    }

    fn colour_chip(&mut self, at: (f32, f32), which: ColourFor) {
        let c = self.ed.colour_of(which);
        self.s.items.push(Item::Dot {
            x: at.0,
            y: at.1,
            r: 8.0,
            rgba: [c[0], c[1], c[2], 255],
            alpha: 1.0,
        });
        self.s.targets.push((
            Area::Circle {
                x: at.0,
                y: at.1,
                r: 11.0,
            },
            Target::Control(Control::Colour(which)),
        ));
    }
}

fn num(ed: &Editor, c: Control, label: &str, unit: &str) -> (String, Target, bool) {
    let v = ed.number(c).unwrap_or(0.0);
    (
        format!("{label}  {}{unit}", v.round()),
        Target::Control(c),
        false,
    )
}

fn button(label: &str, c: Control) -> (String, Target, bool) {
    (label.to_string(), Target::Control(c), false)
}

fn toggle(label: &str, c: Control, on: bool) -> (String, Target, bool) {
    (label.to_string(), Target::Control(c), on)
}

/// The settings rows for the chosen tool (colour chips are added apart).
fn tool_rows(ed: &Editor) -> (Vec<(String, Target, bool)>, Option<ColourFor>) {
    let has_sel = ed.doc.as_ref().is_some_and(|d| d.selection.is_some());
    match ed.tool {
        Tool::Move => (
            vec![(
                "Drag the layer · drag outside to pan".into(),
                Target::Backing,
                false,
            )],
            None,
        ),
        Tool::Wand | Tool::Lasso => {
            let mut v = vec![];
            if ed.tool == Tool::Wand {
                v.push(num(ed, Control::WandTolerance, "Tolerance", ""));
                v.push(toggle("Smooth edges", Control::WandSmooth, ed.wand.smooth));
                v.push(button("Remove background", Control::RemoveBackground));
            }
            if has_sel {
                v.push(button("Delete", Control::DeleteSelection));
                v.push(button("Cut to layer", Control::CutToLayer));
                v.push(button("Copy", Control::CopySelection));
                v.push(button("Select none", Control::SelectNone));
            }
            (v, None)
        }
        Tool::Brush | Tool::Eraser => {
            let mut v = vec![
                num(ed, Control::Size, "Size", " px"),
                num(ed, Control::Hardness, "Hardness", "%"),
                num(ed, Control::Opacity, "Opacity", "%"),
            ];
            let chip = (ed.tool == Tool::Brush).then(|| {
                v.push((
                    "Colour".into(),
                    Target::Control(Control::Colour(ColourFor::Brush)),
                    false,
                ));
                ColourFor::Brush
            });
            (v, chip)
        }
        Tool::Recolour => (
            vec![
                (
                    "Tint".into(),
                    Target::Control(Control::Colour(ColourFor::Tint)),
                    false,
                ),
                num(ed, Control::Strength, "Strength", "%"),
                num(ed, Control::Hue, "Hue", "°"),
                num(ed, Control::Saturation, "Saturation", "%"),
                num(ed, Control::Brightness, "Brightness", "%"),
                button(
                    if ed.recolouring() {
                        "Apply"
                    } else {
                        "Click the picture to try"
                    },
                    Control::Apply,
                ),
            ],
            Some(ColourFor::Tint),
        ),
        Tool::Text => (
            vec![
                (
                    format!("Font  {}", ed.text.family),
                    Target::Control(Control::Font),
                    false,
                ),
                num(ed, Control::TextSize, "Size", " px"),
                (
                    "Colour".into(),
                    Target::Control(Control::Colour(ColourFor::Text)),
                    false,
                ),
                toggle("Bold", Control::Bold, ed.text.bold),
                toggle("Italic", Control::Italic, ed.text.italic),
            ],
            Some(ColourFor::Text),
        ),
        Tool::Transform => {
            let w = ed.whole;
            let mut v = vec![
                toggle(
                    if w { "Whole picture" } else { "This layer" },
                    Control::WholePicture,
                    w,
                ),
                button("Rotate left", Control::RotateLeft),
                button("Rotate right", Control::RotateRight),
                button("Flip across", Control::FlipH),
                button("Flip up-down", Control::FlipV),
            ];
            if !w {
                v.push(num(ed, Control::Angle, "Turn by", "° — click to turn"));
            }
            v.push(num(ed, Control::Width, "Width", " px"));
            v.push(num(ed, Control::Height, "Height", " px"));
            v.push(toggle("Keep shape", Control::LockAspect, ed.lock));
            v.push(button("Resize", Control::Resize));
            if w {
                v.push(button(
                    if ed.crop_rect.is_some() {
                        "Crop to the box"
                    } else {
                        "Crop (drag a box first)"
                    },
                    Control::Crop,
                ));
                v.push(button("Canvas size", Control::CanvasSize));
            }
            (v, None)
        }
    }
}

/// Everything besides the picture for this frame.
pub fn build(ed: &Editor, win: (f32, f32)) -> Scene<Target> {
    let mut b = B {
        s: Scene::default(),
        ed,
    };
    if ed.doc.is_none() {
        start_screen(&mut b, win);
    } else {
        editing(&mut b, win);
    }
    if let Some((text, at)) = &ed.note
        && at.elapsed() < crate::editor::NOTE_FOR
    {
        let w = (text.chars().count() as f32 * 7.0 + 40.0).min(win.0 * 0.7);
        let c = (win.0 / 2.0, win.1 * 0.86);
        b.s.items.push(Item::Pill {
            x: c.0,
            y: c.1,
            w,
            h: 30.0,
            alpha: 0.97,
        });
        b.label(c.0, c.1, text.clone(), 0.07);
    }
    b.s
}

fn start_screen(b: &mut B, win: (f32, f32)) {
    let (cx, cy) = (win.0 / 2.0, win.1 / 2.0);
    let starts = [
        (PicAction::New, "picture", "New"),
        (PicAction::Open, "open", "Open"),
        (PicAction::PasteNew, "paste", "Paste"),
    ];
    let row_y = if b.ed.recent.is_empty() {
        cy
    } else {
        cy - win.1 * 0.22
    };
    for (k, (a, icon, name)) in starts.iter().enumerate() {
        let x = cx + (k as f32 - 1.0) * 90.0;
        b.bead((x, row_y), icon, false, crate::editor::Target::Start(*a));
        b.label(x, row_y + BEAD_R + 14.0, *name, 0.25);
    }
    // Recent pictures: rows of thumbnail beads below.
    let per_row = ((win.0 * 0.6) / 84.0).max(1.0) as usize;
    for (n, r) in b.ed.recent.iter().enumerate() {
        let (col, line) = (n % per_row, n / per_row);
        let cols = per_row.min(b.ed.recent.len());
        let x = cx + (col as f32 - (cols as f32 - 1.0) / 2.0) * 84.0;
        let y = cy + 10.0 + line as f32 * 92.0;
        if y > win.1 * 0.82 {
            break;
        }
        b.s.items.push(Item::Bead {
            x,
            y,
            r: 32.0,
            selected: false,
            alpha: 1.0,
        });
        b.s.items.push(Item::Image {
            x,
            y,
            w: 58.0,
            h: 58.0,
            key: format!("recent:{}", r.id.0),
            round: true,
            alpha: 1.0,
        });
        b.s.targets
            .push((Area::Circle { x, y, r: 32.0 }, Target::Recent(n)));
        if b.ed.hover == Some(Target::Recent(n)) || b.ed.hover == Some(Target::Forget(n)) {
            b.label(x, y + 44.0, r.name.clone(), 0.25);
            let fx = (x + 26.0, y - 26.0);
            b.s.items.push(Item::Dot {
                x: fx.0,
                y: fx.1,
                r: 9.0,
                rgba: [17, 17, 17, 255],
                alpha: 1.0,
            });
            b.s.items.push(Item::Icon {
                x: fx.0,
                y: fx.1,
                size: 12.0,
                name: "close",
                grey: 0.97,
                alpha: 1.0,
            });
            b.s.targets.push((
                Area::Circle {
                    x: fx.0,
                    y: fx.1,
                    r: 10.0,
                },
                Target::Forget(n),
            ));
        }
    }
}

fn editing(b: &mut B, win: (f32, f32)) {
    let ed = b.ed;
    let doc = ed.doc.as_ref().expect("editing has a picture");
    // Tools.
    let tools = tool_beads(win);
    for (t, p) in &tools {
        b.bead(*p, icon_of(*t), *t == ed.tool, Target::Tool(*t));
    }
    // Layers.
    let slots = layer_beads(win, doc.layers.len(), ed.layer_first);
    for (i, p) in &slots.beads {
        let l = &doc.layers[*i];
        let a = b.fade(*p) * if l.visible { 1.0 } else { 0.4 };
        b.s.items.push(Item::Bead {
            x: p.0,
            y: p.1,
            r: BEAD_R,
            selected: *i == doc.current,
            alpha: a,
        });
        b.s.items.push(Item::Image {
            x: p.0,
            y: p.1,
            w: BEAD_R * 1.7,
            h: BEAD_R * 1.7,
            key: format!("layer:{}", l.id),
            round: true,
            alpha: a,
        });
        b.s.targets.push((
            Area::Circle {
                x: p.0,
                y: p.1,
                r: BEAD_R + 2.0,
            },
            Target::Layer(*i),
        ));
    }
    b.bead(slots.plus, "plus", false, Target::LayerPlus);
    if let Some(p) = slots.up {
        b.bead(p, "up", false, Target::LayerUp);
    }
    if let Some(p) = slots.down {
        b.bead(p, "down", false, Target::LayerDown);
    }
    // The picture bead.
    let top = picture_bead(win);
    b.bead(
        top,
        "picture",
        ed.menu == Some(Target::PictureBead),
        Target::PictureBead,
    );

    // Names on hover.
    match ed.hover {
        Some(Target::Tool(t)) => {
            if let Some((_, p)) = tools.iter().find(|(x, _)| *x == t) {
                b.label(
                    p.0 + BEAD_R + 8.0 + t.name().len() as f32 * 3.4,
                    p.1,
                    t.name(),
                    0.2,
                );
            }
        }
        Some(Target::Layer(i)) => {
            if let Some((_, p)) = slots.beads.iter().find(|(x, _)| *x == i) {
                let name = &doc.layers[i].name;
                b.label(
                    p.0 - BEAD_R - 8.0 - name.chars().count() as f32 * 3.4,
                    p.1,
                    name.clone(),
                    0.2,
                );
            }
        }
        Some(Target::PictureBead) => b.label(top.0, top.1 + BEAD_R + 12.0, "Picture", 0.2),
        _ => {}
    }

    // The chosen tool's pill.
    if ed.menu.is_none()
        && !ed.busy()
        && let Some((_, at)) = tools.iter().find(|(t, _)| *t == ed.tool)
    {
        let (rows, chip) = tool_rows(ed);
        if !rows.is_empty() {
            let chip_row = rows
                .iter()
                .position(|(_, t, _)| matches!(t, Target::Control(Control::Colour(_))));
            let c = b.list(*at, 200.0, rows.clone());
            if let (Some(k), Some(which)) = (chip_row, chip) {
                let size_h = rows.len() as f32 * ROW + PAD;
                let y = c.1 - size_h / 2.0 + PAD / 2.0 + ROW / 2.0 + k as f32 * ROW;
                b.colour_chip((c.0 + 60.0, y), which);
                if ed.swatches == Some(which) {
                    swatches(b, (c.0 + 100.0, y), which);
                }
            }
        }
    }

    // Menus.
    match ed.menu {
        Some(Target::PictureBead) => {
            let size = (170.0, PicAction::MENU.len() as f32 * ROW + PAD);
            let c = (top.0, top.1 + BEAD_R + 10.0 + size.1 / 2.0);
            b.pill(c, size);
            let y0 = c.1 - size.1 / 2.0 + PAD / 2.0 + ROW / 2.0;
            for (k, a) in PicAction::MENU.iter().enumerate() {
                b.row(
                    (c.0, y0 + k as f32 * ROW),
                    size.0,
                    a.label(),
                    Target::Picture(*a),
                    false,
                );
            }
        }
        Some(Target::Layer(i)) if i < doc.layers.len() => {
            if let Some((_, p)) = slots.beads.iter().find(|(x, _)| *x == i) {
                let rows = LayerAction::MENU
                    .iter()
                    .map(|a| {
                        let text = match a {
                            LayerAction::Copy => "Copy",
                            LayerAction::Paste => "Paste",
                            LayerAction::Duplicate => "Duplicate",
                            LayerAction::MergeDown => "Merge down",
                            LayerAction::Hide if doc.layers[i].visible => "Hide",
                            LayerAction::Hide => "Show",
                            LayerAction::Rename => "Rename",
                            LayerAction::Delete => "Delete",
                        };
                        (text.to_string(), Target::LayerMenu(i, *a), false)
                    })
                    .collect();
                b.list(*p, 150.0, rows);
            }
        }
        _ => {}
    }

    // Renaming a layer.
    if let Some((i, name)) = &ed.renaming
        && let Some((_, p)) = slots.beads.iter().find(|(x, _)| x == i)
    {
        let c = pill_at(*p, (200.0, 34.0), win);
        b.pill(c, (200.0, 34.0));
        b.label(c.0, c.1, format!("{name}|"), 0.07);
    }
}

fn swatches(b: &mut B, at: (f32, f32), which: ColourFor) {
    let size = (6.0 * 26.0 + PAD, 2.0 * 26.0 + PAD);
    let c = pill_at((at.0 - 40.0, at.1), size, b.ed.win);
    b.pill(c, size);
    for (n, s) in SWATCHES.iter().enumerate() {
        let (col, line) = ((n % 6) as f32, (n / 6) as f32);
        let x = c.0 - size.0 / 2.0 + PAD / 2.0 + 13.0 + col * 26.0;
        let y = c.1 - size.1 / 2.0 + PAD / 2.0 + 13.0 + line * 26.0;
        b.s.items.push(Item::Dot {
            x,
            y,
            r: 10.0,
            rgba: [s[0], s[1], s[2], 255],
            alpha: 1.0,
        });
        b.s.targets
            .push((Area::Circle { x, y, r: 12.0 }, Target::Swatch(which, n)));
    }
}

/// Every tool bead has a hover name and an icon.
pub fn tools_ready() -> bool {
    TOOLS
        .iter()
        .all(|t| !t.name().is_empty() && !icon_of(*t).is_empty())
}
