//! Core pixels -> `slint::Image`, converted once. The key is the pixel buffer's address, the
//! same number the projection puts in a cell, so a picture shared by a thousand rows is one
//! image.
use std::collections::HashMap;
use std::sync::Arc;

use flexdir_core::state::Pixels;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

#[derive(Default)]
pub struct Images {
    made: HashMap<usize, Image>,
}

/// The number a projection names these pixels by.
pub fn key(pixels: &Pixels) -> usize {
    Arc::as_ptr(&pixels.rgba).cast::<u8>() as usize
}

impl Images {
    /// The image for `pixels`, made on the first call. `None` when the buffer is not
    /// `w * h` RGBA pixels.
    pub fn of(&mut self, pixels: &Pixels) -> Option<Image> {
        let key = key(pixels);
        if let Some(image) = self.made.get(&key) {
            return Some(image.clone());
        }
        if pixels.rgba.len() != pixels.w as usize * pixels.h as usize * 4 {
            return None;
        }
        let buffer =
            SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&pixels.rgba, pixels.w, pixels.h);
        let image = Image::from_rgba8_premultiplied(buffer);
        self.made.insert(key, image.clone());
        Some(image)
    }

    /// The image a cell names, if its pixels were converted.
    pub fn named(&self, key: usize) -> Option<Image> {
        self.made.get(&key).cloned()
    }

    /// Lets go of every image whose key is not in `used`.
    pub fn keep(&mut self, used: impl Fn(usize) -> bool) {
        self.made.retain(|key, _| used(*key));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use flexdir_core::state::Pixels;

    use super::{key, Images};

    fn pixels(w: u32, h: u32, len: usize) -> Pixels {
        Pixels {
            w,
            h,
            rgba: Arc::from(vec![0x80u8; len]),
        }
    }

    #[test]
    fn pixels_become_one_image_of_their_size_however_often_asked() {
        let mut images = Images::default();
        let p = pixels(2, 3, 24);
        let first = images.of(&p).expect("a well-formed buffer converts");
        assert_eq!((first.size().width, first.size().height), (2, 3));
        assert_eq!(images.of(&p.clone()), Some(first.clone()));
        assert_eq!(images.named(key(&p)), Some(first));
    }

    #[test]
    fn a_buffer_of_the_wrong_length_is_no_image() {
        let mut images = Images::default();
        assert!(images.of(&pixels(2, 3, 23)).is_none());
    }

    #[test]
    fn an_image_no_cell_names_is_let_go() {
        let mut images = Images::default();
        let (a, b) = (pixels(1, 1, 4), pixels(1, 1, 4));
        images.of(&a);
        images.of(&b);
        images.keep(|k| k == key(&a));
        assert!(images.named(key(&a)).is_some());
        assert!(images.named(key(&b)).is_none());
    }
}
