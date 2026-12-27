//! Present the existing component tree without uploading to a lost device.
//! Keep the same window, controller, uncommitted slider state and edit writer.
use crate::MainWindow;
use i_slint_core::{graphics::ImageInner, renderer::RendererSealed, window::WindowInner};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, platform::software_renderer::SoftwareRenderer};

pub fn lost() -> bool {
    if crate::library_viewport::poll_shared_device().is_ok() {
        return false;
    }
    if loss_latched() { return true; }
    eprintln!("GPU paint probe ran out of memory, retrying");
    crate::library_viewport::poll_shared_device().is_err()
}

pub fn loss_latched() -> bool {
    crate::library_viewport::check_shared_device().is_err()
}

fn texture(image: &Image) -> bool {
    matches!(<&ImageInner>::from(image), ImageInner::WGPUTexture(_))
}

/// Blank the GPU images inside a list, leaving CPU images and all other fields.
fn retire_rows<T: Clone + 'static>(rows: ModelRc<T>, image: impl Fn(&mut T) -> &mut Image) {
    for index in 0..rows.row_count() {
        let Some(mut row) = rows.row_data(index) else { continue };
        if texture(image(&mut row)) {
            *image(&mut row) = Image::default();
            rows.set_row_data(index, row);
        }
    }
}

#[derive(Default)]
pub struct SoftwarePaint {
    renderer: Option<SoftwareRenderer>,
    pub(crate) pixels: Vec<Rgb8Pixel>,
}

impl SoftwarePaint {
    pub(crate) fn draw(&mut self, ui: &MainWindow, width: usize, height: usize) {
        if width == 0 || height == 0 { return; }
        let renderer = self.renderer.get_or_insert_with(|| {
            let renderer = SoftwareRenderer::new();
            renderer.set_window_adapter(&WindowInner::from_pub(ui.window()).window_adapter());
            renderer
        });
        // GPU textures cannot be decoded by Slint's software image path.
        // Retire only GPU images while waiting for the worker's CPU replay.
        if texture(&ui.get_canvas_image()) { ui.set_canvas_image(Image::default()); }
        if texture(&ui.get_before_image()) { ui.set_before_image(Image::default()); }
        if texture(&ui.get_range_mask()) { ui.set_range_mask(Image::default()); }
        if texture(&ui.get_mask_overlay()) { ui.set_mask_overlay(Image::default()); }
        let library = ui.global::<crate::LibraryState>();
        if texture(&library.get_stage_image()) { library.set_stage_image(Image::default()); }
        let slides = ui.global::<crate::SlideshowState>();
        if texture(&slides.get_frame()) { slides.set_frame(Image::default()); }
        let color = ui.global::<crate::ColorState>();
        let mut current = color.get_current();
        if texture(&current.photo) {
            current.photo = Image::default();
            color.set_current(current);
        }
        if texture(&color.get_wheel()) { color.set_wheel(Image::default()); }
        let map = ui.global::<crate::MapState>();
        if texture(&map.get_frame()) { map.set_frame(Image::default()); }
        // Film strip and variants reuse the canvas texture as their thumbnail.
        retire_rows(ui.get_roll_photos(), |row| &mut row.image);
        retire_rows(ui.get_strip_tiles(), |row| &mut row.image);
        retire_rows(ui.get_compare_tiles(), |row| &mut row.image);
        ui.set_mask_thumbnails(Default::default());
        ui.set_zoom_ready(false);
        ui.set_zoom_before_ready(false);
        ui.set_loupe_ready(false);
        ui.set_zoom_image(Image::default());
        ui.set_zoom_before_image(Image::default());
        ui.set_loupe_image(Image::default());
        self.pixels.resize(width * height, Rgb8Pixel::default());
        renderer.render(&mut self.pixels, width);
    }

    pub fn present(&mut self, ui: &MainWindow) -> Result<(), String> {
        use slint::winit_030::WinitWindowAccessor;
        use std::num::NonZeroU32;
        ui.window().with_winit_window(|window| {
            let size = window.inner_size();
            let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                else { return Ok(()); };
            self.draw(ui, size.width as usize, size.height as usize);
            let context = softbuffer::Context::new(window).map_err(|e| e.to_string())?;
            let mut surface = softbuffer::Surface::new(&context, window).map_err(|e| e.to_string())?;
            surface.resize(w, h).map_err(|e| e.to_string())?;
            let mut buffer = surface.buffer_mut().map_err(|e| e.to_string())?;
            for (out, p) in buffer.iter_mut().zip(&self.pixels) {
                *out = u32::from_be_bytes([0, p.r, p.g, p.b]);
            }
            buffer.present().map_err(|e| e.to_string())
        }).unwrap_or(Ok(()))
    }
}
