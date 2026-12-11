//! The window: input → editor, editor's effects → pickers, clipboard, new
//! drops and files; then the picture and the beads are drawn.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{Duration, Instant},
};

use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key as WKey, ModifiersState, NamedKey},
    platform::wayland::WindowAttributesExtWayland,
    window::{Window, WindowId},
};

use crate::{
    doc::image::Image,
    editor::{Button, Editor, Effect, Input, Key, Mods, Target},
    io::{
        clip::{self, PasteError, SystemRunner},
        load, portal, save,
        saver::Saver,
        store::{Id, Store},
    },
    render::{Renderer, canvas::Canvas, gpu::Gpu},
    tools::{colour, transform::thumb},
    ui::{
        build::build,
        scene::{Item, Scene, hit},
    },
    view::View,
};

/// How Safyre Image was started.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    Nothing,
    File(PathBuf),
    New(Option<(u32, u32)>),
    Paste,
    Kept(String),
}

/// Answers coming back from other threads.
#[derive(Debug)]
enum Msg {
    Opened(Option<Vec<PathBuf>>, bool),
    SaveTo(Option<PathBuf>, bool),
    Pasted(Result<Image, PasteError>, bool),
    SaveFailed(String),
}

/// How often to look in while idle (notes fading, saving, ants).
const TICK: Duration = Duration::from_millis(120);
/// Layer bead pictures are this big.
const THUMB: u32 = 64;

pub fn run(start: Start, demo: Option<String>) -> anyhow::Result<()> {
    let el = EventLoop::<Msg>::with_user_event().build()?;
    let mut ed = Editor::new(Store::new(Store::default_root()));
    match start {
        Start::Nothing => {}
        Start::File(p) => match load::open(&p) {
            Ok(img) => ed.open_image(img, Some(p)),
            Err(e) => ed.say(e.to_string()),
        },
        Start::New(None) => ed.new_picture(),
        Start::New(Some(size)) => ed.new_picture_sized(size),
        Start::Paste => {
            ed.pasted(clip::paste_image(&SystemRunner), true);
        }
        Start::Kept(id) => {
            if let Err(e) = ed.open_kept(Id(id)) {
                ed.say(format!("That picture couldn't be opened: {e}"));
            }
        }
    }
    if let Some(script) = demo
        && let Err(e) = ed.run_demo(&script)
    {
        eprintln!("safyre-image: demo: {e}");
    }
    let proxy = el.create_proxy();
    let tell = proxy.clone();
    let saver = Saver::start(ed.store.clone(), move |e| {
        eprintln!("safyre-image: couldn't keep the picture: {e}");
        let _ = tell.send_event(Msg::SaveFailed(e));
    });
    let mut app = App {
        ed,
        saver,
        proxy,
        gpu: None,
        renderer: None,
        canvas: None,
        scene: Scene::default(),
        mods: ModifiersState::empty(),
        thumbs: HashMap::new(),
        started: Instant::now(),
        error: None,
    };
    el.run_app(&mut app)?;
    // The window goes at once; the last changes are kept before leaving.
    app.renderer = None;
    app.canvas = None;
    app.gpu = None;
    if let Some(job) = app.ed.due_save(true) {
        app.saver.send(job);
    }
    let App { saver, error, .. } = app;
    saver.finish();
    match error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct App {
    ed: Editor,
    saver: Saver,
    proxy: EventLoopProxy<Msg>,
    gpu: Option<Gpu>,
    renderer: Option<Renderer>,
    canvas: Option<Canvas>,
    scene: Scene<Target>,
    mods: ModifiersState,
    /// Which version of each layer's bead picture was last made.
    thumbs: HashMap<u64, u64>,
    started: Instant,
    error: Option<anyhow::Error>,
}

fn mods(m: ModifiersState) -> Mods {
    Mods {
        ctrl: m.control_key(),
        shift: m.shift_key(),
        alt: m.alt_key(),
    }
}

impl App {
    fn window(&self) -> Option<&Window> {
        self.gpu.as_ref().map(|g| &g.window)
    }

    fn redraw(&self) {
        if let Some(w) = self.window() {
            w.request_redraw();
        }
    }

    fn size(&self) -> (f32, f32) {
        self.window().map_or(self.ed.win, |w| {
            let s = w.scale_factor() as f32;
            let p = w.inner_size();
            (p.width as f32 / s, p.height as f32 / s)
        })
    }

    fn target(&mut self, at: (f32, f32)) -> Option<Target> {
        let win = self.size();
        self.scene = build(&self.ed, win);
        hit(&self.scene, at.0, at.1)
    }

    fn input(&mut self, i: Input, target: Option<Target>) {
        let fx = self.ed.on(i, target);
        self.effects(fx);
        self.redraw();
    }

    fn effects(&mut self, fx: Vec<Effect>) {
        for f in fx {
            match f {
                Effect::Spawn(args) => {
                    let exe =
                        std::env::current_exe().unwrap_or_else(|_| PathBuf::from("safyre-image"));
                    if let Err(e) = std::process::Command::new(exe).args(&args).spawn() {
                        self.ed.say(format!("Couldn't open another picture: {e}"));
                    }
                }
                Effect::PickOpen { as_layer } => {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let title = if as_layer {
                            "Add as layer"
                        } else {
                            "Open a picture"
                        };
                        let got = portal::open_file(title, true);
                        let _ = proxy.send_event(Msg::Opened(got, as_layer));
                    });
                }
                Effect::PickSave { png, name, folder } => {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let title = if png { "Save PNG" } else { "Export JPEG" };
                        let got = portal::save_file(title, &name, folder.as_deref());
                        let _ = proxy.send_event(Msg::SaveTo(got, png));
                    });
                }
                Effect::Write { path, bytes } => match save::write_atomic(&path, &bytes) {
                    Ok(()) => self.ed.saved_png_to(path),
                    Err(e) => self.ed.say(format!("Couldn't save: {e}")),
                },
                Effect::Paste { as_new } => {
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let _ =
                            proxy.send_event(Msg::Pasted(clip::paste_image(&SystemRunner), as_new));
                    });
                }
                Effect::ToGallery => {
                    if let Some(job) = self.ed.due_save(true) {
                        self.saver.send(job);
                    }
                    // The gallery reads what was just kept.
                    self.saver.flush();
                    self.ed.close_picture();
                    self.thumbs.clear();
                }
                Effect::CopyImage(img) => {
                    std::thread::spawn(move || {
                        if let Err(e) = clip::copy_image(&SystemRunner, &img) {
                            eprintln!("safyre-image: copy: {e}");
                        }
                    });
                    self.ed.say("Copied");
                }
            }
        }
    }

    fn draw(&mut self) {
        let win = self.size();
        if self.ed.win != win {
            self.ed.on(Input::Resize(win), None);
        }
        let (Some(gpu), Some(renderer), Some(canvas)) =
            (&self.gpu, &mut self.renderer, &mut self.canvas)
        else {
            return;
        };
        let scale = gpu.window.scale_factor() as f32;
        let size = gpu.window.inner_size();
        let phys = (size.width, size.height);
        renderer.set_scale(scale);
        renderer.clear(phys);
        let t = self.started.elapsed().as_secs_f32();
        let mut keep = HashSet::new();
        if let Some(doc) = &self.ed.doc {
            let view = *self
                .ed
                .view
                .get_or_insert_with(|| View::fit((doc.w, doc.h), win));
            let dirty = std::mem::take(&mut self.ed.dirty);
            canvas.sync(&renderer.gl, doc, &dirty);
            if std::mem::take(&mut self.ed.mask_changed) {
                canvas.set_mask(&renderer.gl, doc.selection.as_ref());
            }
            canvas.draw(
                &renderer.gl,
                doc,
                &view,
                win,
                phys,
                scale,
                t * 0.8,
                self.ed.stretched(),
            );
            // Layer bead pictures, remade when a layer changed (not mid-stroke).
            for l in &doc.layers {
                let key = format!("layer:{}", l.id);
                let v = self.ed.versions.get(&l.id).copied().unwrap_or(0);
                if self.thumbs.get(&l.id) != Some(&v)
                    && (!self.ed.busy() || !self.thumbs.contains_key(&l.id))
                {
                    renderer.put_image(&key, v, &thumb(&l.image, THUMB));
                    self.thumbs.insert(l.id, v);
                }
                keep.insert(key);
            }
        } else {
            for r in &self.ed.recent {
                let key = format!("recent:{}", r.id.0);
                if let Some(img) = self.ed.store.thumb(&r.id) {
                    renderer.put_image(&key, 0, &img);
                }
                keep.insert(key);
            }
        }
        // The colour wheel and its strip, made again when they'd look different.
        if self.ed.picker.is_some() {
            let [h, s, _] = self.ed.hsv;
            let side = (2.0 * crate::editor::WHEEL_R * scale).round() as u32;
            let q = |f: f32| (f * 1000.0).round() as u64;
            // Always bright: the strip below sets how dark.
            renderer.put_image("wheel", side as u64, &colour::wheel(side, 1.0));
            renderer.put_image(
                "shade",
                q(h) * 10_000 + q(s),
                &colour::shade_strip(128, h, s),
            );
            keep.insert("wheel".to_string());
            keep.insert("shade".to_string());
        }
        renderer.keep_images(&keep);
        let mut scene = build(&self.ed, win);
        overlays(&self.ed, &mut scene);
        renderer.draw(&scene, win.0, win.1, phys);
        self.scene = scene;
        gpu.present();
    }
}

/// The lasso being drawn and the crop box, as dotted lines.
fn overlays(ed: &Editor, scene: &mut Scene<Target>) {
    let Some(view) = ed.view else { return };
    let mut dots = |a: (f32, f32), b: (f32, f32)| {
        let (a, b) = (view.to_screen(a), view.to_screen(b));
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let n = (len / 5.0).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = k as f32 / n as f32;
            scene.items.push(Item::Dot {
                x: a.0 + (b.0 - a.0) * t,
                y: a.1 + (b.1 - a.1) * t,
                r: 1.2,
                rgba: if k % 2 == 0 {
                    [17, 17, 17, 255]
                } else {
                    [255, 255, 255, 255]
                },
                alpha: 1.0,
            });
        }
    };
    if let Some(pts) = ed.lasso_points() {
        for w in pts.windows(2) {
            dots(w[0], w[1]);
        }
    }
    let boxed = ed.crop_drag().or_else(|| {
        ed.crop_rect.map(|r| {
            (
                (r.x as f32, r.y as f32),
                ((r.x + r.w as i32) as f32, (r.y + r.h as i32) as f32),
            )
        })
    });
    if let Some((a, b)) = boxed {
        dots(a, (b.0, a.1));
        dots((b.0, a.1), b);
        dots(b, (a.0, b.1));
        dots((a.0, b.1), a);
    }
    // The layer's edges while resizing, with a grip at each corner and edge.
    if let Some([x, y, w, h]) = ed.layer_outline() {
        let (a, b) = ((x, y), (x + w, y + h));
        dots(a, (b.0, a.1));
        dots((b.0, a.1), b);
        dots(b, (a.0, b.1));
        dots((a.0, b.1), a);
        for gx in [x, x + w / 2.0, x + w] {
            for gy in [y, y + h / 2.0, y + h] {
                if gx == x + w / 2.0 && gy == y + h / 2.0 {
                    continue;
                }
                let (sx, sy) = view.to_screen((gx, gy));
                for (r, rgba) in [(4.5, [17, 17, 17, 255]), (3.0, [255, 255, 255, 255])] {
                    scene.items.push(Item::Dot {
                        x: sx,
                        y: sy,
                        r,
                        rgba,
                        alpha: 1.0,
                    });
                }
            }
        }
    }
}

impl ApplicationHandler<Msg> for App {
    fn user_event(&mut self, _el: &ActiveEventLoop, m: Msg) {
        match m {
            Msg::Opened(Some(paths), as_layer) => {
                let fx = self.ed.opened(paths, as_layer);
                self.effects(fx);
            }
            Msg::Opened(None, _) | Msg::SaveTo(None, _) => {}
            Msg::SaveTo(Some(path), png) => {
                if let Some(bytes) = self.ed.file_bytes(png) {
                    match save::write_atomic(&path, &bytes) {
                        Ok(()) if png => self.ed.saved_png_to(path),
                        Ok(()) => self.ed.exported_jpeg_to(path),
                        Err(e) => self.ed.say(format!("Couldn't save: {e}")),
                    }
                }
            }
            Msg::SaveFailed(e) => self.ed.say(format!("Couldn't keep the picture: {e}")),
            Msg::Pasted(r, as_new) => {
                let fx = self.ed.pasted(r, as_new);
                self.effects(fx);
            }
        }
        self.redraw();
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Safyre Image")
            .with_name("safyre-image", "safyre-image")
            .with_inner_size(LogicalSize::new(960.0, 680.0));
        let made = Gpu::create(el, attrs).and_then(|(gpu, gl)| {
            let canvas = Canvas::new(&gl)?;
            Ok((gpu, Renderer::new(gl)?, canvas))
        });
        match made {
            Ok((gpu, renderer, canvas)) => {
                gpu.window.request_redraw();
                self.gpu = Some(gpu);
                self.renderer = Some(renderer);
                self.canvas = Some(canvas);
            }
            Err(e) => {
                self.error = Some(e);
                el.exit();
            }
        }
    }

    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            if let Some(job) = self.ed.due_save(false) {
                self.saver.send(job);
            }
            let showing = self
                .ed
                .note
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() < crate::editor::NOTE_FOR + TICK);
            let ants = self.ed.doc.as_ref().is_some_and(|d| d.selection.is_some());
            if showing || ants {
                self.redraw();
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + TICK));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let scale = self.window().map_or(1.0, |w| w.scale_factor()) as f32;
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(gpu) = &self.gpu {
                    gpu.resize(s.width, s.height);
                }
                let win = self.size();
                self.input(Input::Resize(win), None);
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let at = (position.x as f32 / scale, position.y as f32 / scale);
                let t = self.target(at);
                self.input(Input::Move { at }, t);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => Button::Primary,
                    MouseButton::Middle => Button::Middle,
                    MouseButton::Right => Button::Secondary,
                    _ => return,
                };
                let at = self.ed.pointer;
                match state {
                    ElementState::Pressed => {
                        let t = self.target(at);
                        let m = mods(self.mods);
                        self.input(
                            Input::Down {
                                at,
                                button,
                                mods: m,
                            },
                            t,
                        );
                    }
                    ElementState::Released => self.input(Input::Up { at, button }, None),
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta, pixels) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => ((x, y), false),
                    MouseScrollDelta::PixelDelta(p) => {
                        ((p.x as f32 / scale, p.y as f32 / scale), true)
                    }
                };
                let at = self.ed.pointer;
                let t = self.target(at);
                let m = mods(self.mods);
                self.input(
                    Input::Scroll {
                        at,
                        delta,
                        pixels,
                        mods: m,
                    },
                    t,
                );
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                let m = mods(self.mods);
                let key = match &event.logical_key {
                    WKey::Named(NamedKey::Delete) => Some(Key::Delete),
                    WKey::Named(NamedKey::Backspace) => Some(Key::Backspace),
                    WKey::Named(NamedKey::Enter) => Some(Key::Enter),
                    WKey::Named(NamedKey::Escape) => Some(Key::Escape),
                    WKey::Named(NamedKey::Space) => Some(Key::Space),
                    WKey::Character(s) => {
                        s.chars().next().map(|c| Key::Char(c.to_ascii_lowercase()))
                    }
                    _ => None,
                };
                if let Some(key) = key {
                    self.input(Input::Key { key, mods: m, down }, None);
                }
                if down
                    && !m.ctrl
                    && let Some(text) = &event.text
                {
                    self.input(Input::Text(text.to_string()), None);
                }
            }
            _ => {}
        }
    }
}
