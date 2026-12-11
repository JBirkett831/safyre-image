//! The window's event loop: input → picture and tools, then draw.

use std::path::PathBuf;

use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::wayland::WindowAttributesExtWayland,
    window::{Window, WindowId},
};

use crate::{
    doc::Doc,
    io::load,
    render::{Renderer, canvas::Canvas, gpu::Gpu},
    ui::scene::Scene,
    view::View,
};

/// Open Safyre Image, with `start` if given.
pub fn run(start: Option<PathBuf>) -> anyhow::Result<()> {
    let el = EventLoop::new()?;
    let doc = match &start {
        Some(p) => Some(Doc::from_image(load::open(p)?, &layer_name(p))),
        None => None,
    };
    let mut app = App {
        doc,
        view: None,
        gpu: None,
        renderer: None,
        canvas: None,
        error: None,
    };
    el.run_app(&mut app)?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// A layer named after the file it came from.
fn layer_name(p: &std::path::Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Picture".into())
}

struct App {
    doc: Option<Doc>,
    view: Option<View>,
    gpu: Option<Gpu>,
    renderer: Option<Renderer>,
    canvas: Option<Canvas>,
    error: Option<anyhow::Error>,
}

impl App {
    fn window(&self) -> Option<&Window> {
        self.gpu.as_ref().map(|g| &g.window)
    }

    fn draw(&mut self) {
        let (Some(gpu), Some(renderer)) = (&self.gpu, &mut self.renderer) else {
            return;
        };
        let scale = gpu.window.scale_factor() as f32;
        let size = gpu.window.inner_size();
        let (w, h) = (size.width as f32 / scale, size.height as f32 / scale);
        renderer.set_scale(scale);
        renderer.clear((size.width, size.height));
        if let (Some(doc), Some(canvas)) = (&self.doc, &mut self.canvas) {
            let view = *self
                .view
                .get_or_insert_with(|| View::fit((doc.w, doc.h), (w, h)));
            canvas.sync(&renderer.gl, doc, &[]);
            canvas.draw(
                &renderer.gl,
                doc,
                &view,
                (w, h),
                (size.width, size.height),
                scale,
                0.0,
            );
        }
        let scene: Scene<()> = Scene::default();
        renderer.draw(&scene, w, h, (size.width, size.height));
        gpu.present();
    }
}

impl ApplicationHandler for App {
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

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(gpu) = &self.gpu {
                    gpu.resize(s.width, s.height);
                }
                if let Some(w) = self.window() {
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.draw(),
            _ => {}
        }
    }
}
