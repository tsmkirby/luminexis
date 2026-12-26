//! Memory of CPU Fit frames that the window no longer shows.
//!
//! A drag frame needs a float picture from the pipeline, a sharpened one and
//! the display pixels: 36 bytes per pixel, 420 MB in a 5760x3240 window. Fresh
//! memory of that size costs a page fault for every 4 KB. The window still
//! shows the last frame while the next one renders, so two frames take turns.

use super::{Frame, PhotoFrame};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::sync::Arc;

type Pixels = SharedPixelBuffer<Rgba8Pixel>;

#[derive(Default)]
pub(super) struct Recycler {
    /// Frames handed to the window, oldest first.
    shown: Vec<(Arc<PhotoFrame>, Pixels)>,
    planes: Vec<Vec<f32>>,
    pixels: Option<Pixels>,
}

impl Recycler {
    /// Remember a frame made on the CPU. It comes back once nobody else holds it.
    pub fn keep(&mut self, frame: &Frame) {
        if frame.texture.is_some() || frame.info.gpu { return; }
        self.shown.push((frame.photo.clone(), frame.pixels.clone()));
        if self.shown.len() > 2 { self.shown.remove(0); }
    }

    /// Window pixels go straight to the texture uploader.
    pub fn keep_window(&mut self, photo: Arc<PhotoFrame>) {
        self.shown.push((photo, Pixels::new(0, 0)));
        if self.shown.len() > 2 { self.shown.remove(0); }
    }

    /// Take back every frame that only this worker still holds.
    pub fn reclaim(&mut self) {
        for (photo, pixels) in std::mem::take(&mut self.shown) {
            match Arc::try_unwrap(photo) {
                Ok(photo) => {
                    self.planes.extend(photo.into_planes());
                    self.pixels = Some(pixels);
                }
                Err(photo) => self.shown.push((photo, pixels)),
            }
        }
        self.planes.truncate(2);
    }

    /// A retired float picture with unspecified contents, or an empty buffer.
    pub fn plane(&mut self) -> Vec<f32> {
        self.planes.pop().unwrap_or_default()
    }

    pub fn give_back(&mut self, plane: Vec<f32>) {
        self.planes.push(plane);
    }

    /// Display pixels with unspecified contents. If another image still shares
    /// the buffer, writing to it makes a copy first, so its picture stays intact.
    pub fn pixels(&mut self, w: u32, h: u32) -> Pixels {
        self.pixels.take().filter(|p| (p.width(), p.height()) == (w, h))
            .unwrap_or_else(|| Pixels::new(w, h))
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty() && self.planes.is_empty() && self.pixels.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_core::ImageF32;

    fn frame(value: f32) -> Frame {
        let image = ImageF32::new(2, 1, 4, vec![value; 8]).unwrap();
        Frame {
            rev: 1, full: false, px: (2, 1), pixels: Pixels::new(2, 1), texture: None,
            render_ms: 0.0, hash: 0, photo: Arc::new(PhotoFrame::native(image, None)),
            info: Default::default(),
        }
    }

    #[test]
    fn only_frames_nobody_shows_are_reused() {
        let mut recycler = Recycler::default();
        let (first, second) = (frame(1.0), frame(2.0));
        recycler.keep(&first);
        recycler.keep(&second);
        recycler.reclaim();
        assert!(recycler.plane().is_empty(), "both frames are still shown");

        let linear = second.photo.linear();
        drop(first);
        recycler.reclaim();
        assert_eq!(recycler.plane(), vec![1.0; 8]);
        assert!(recycler.plane().is_empty());

        // A reader of the linear picture outlives its frame.
        drop(second);
        recycler.reclaim();
        assert!(recycler.plane().is_empty());
        assert_eq!(linear.data, vec![2.0; 8]);
        assert!(!recycler.is_empty());
        recycler.pixels(2, 1);
        assert!(recycler.is_empty());
    }

    #[test]
    fn a_shared_pixel_buffer_is_copied_before_it_is_written() {
        let mut recycler = Recycler::default();
        let shown = frame(1.0);
        let on_screen = shown.pixels.clone();
        recycler.keep(&shown);
        drop(shown);
        recycler.reclaim();
        recycler.pixels(2, 1).make_mut_bytes().fill(255);
        assert!(on_screen.as_bytes().iter().all(|v| *v == 0));
        assert_eq!(recycler.pixels(3, 1).width(), 3);
    }
}
