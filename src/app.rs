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
    render::{Renderer, gpu::Gpu},
    ui::scene::Scene,
};

/// Open Safyre Image, with `start` if given.
pub fn run(start: Option<PathBuf>) -> anyhow::Result<()> {
    let el = EventLoop::new()?;
    let mut app = App {
        _start: start,
        gpu: None,
        renderer: None,
        error: None,
    };
    el.run_app(&mut app)?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct App {
    _start: Option<PathBuf>,
    gpu: Option<Gpu>,
    renderer: Option<Renderer>,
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
        let made = Gpu::create(el, attrs).and_then(|(gpu, gl)| Ok((gpu, Renderer::new(gl)?)));
        match made {
            Ok((gpu, renderer)) => {
                gpu.window.request_redraw();
                self.gpu = Some(gpu);
                self.renderer = Some(renderer);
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
