//! Large pictures, each a texture of its own: a wallpaper, a photo. The
//! atlas is for small things; these are drawn as they are, a pixel of
//! theirs to a pixel of the buffer where they are shown at their own size.
//!
//! An image lives as long as what holds it. Dropped, anywhere, its texture
//! is deleted at the next frame, where the context is at hand.

use std::sync::{Arc, Mutex};

use glow::HasContext;

use crate::picture::Picture;

/// A picture on the GPU. Nothing of it stays on the CPU.
#[derive(Debug)]
pub struct Image {
    pub(crate) texture: glow::Texture,
    pub width: u32,
    pub height: u32,
    /// Where its texture goes when it is dropped.
    gone: Arc<Mutex<Vec<glow::Texture>>>,
}

impl Drop for Image {
    fn drop(&mut self) {
        if let Ok(mut gone) = self.gone.lock() {
            gone.push(self.texture);
        }
    }
}

/// Where images are made and, once dropped, deleted.
pub struct Images {
    gone: Arc<Mutex<Vec<glow::Texture>>>,
    /// The longest side a texture may have on this GPU.
    longest: u32,
    /// How many there are now: made and not deleted yet.
    live: usize,
}

impl Images {
    pub fn new(gl: &glow::Context) -> Self {
        let longest = unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) };
        Self {
            gone: Arc::default(),
            longest: longest.max(0) as u32,
            live: 0,
        }
    }

    /// `picture` as a texture of its own, sampled linearly, its edge
    /// repeated past it. As long as copying its pixels takes.
    pub fn add(&mut self, gl: &glow::Context, picture: &Picture) -> Result<Image, String> {
        self.sweep(gl);
        let (width, height) = (picture.width, picture.height);
        if width > self.longest || height > self.longest {
            return Err(format!(
                "{width} by {height}: larger than a texture here, {} a side",
                self.longest
            ));
        }
        unsafe {
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, width as i32, height as i32);
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                width as i32,
                height as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&picture.pixels)),
            );
            // No memory for it, most likely: nothing half made is kept.
            let error = gl.get_error();
            if error != glow::NO_ERROR {
                gl.delete_texture(texture);
                return Err(format!("no texture {width} by {height}: GL error {error:#x}"));
            }
            self.live += 1;
            Ok(Image {
                texture,
                width,
                height,
                gone: self.gone.clone(),
            })
        }
    }

    /// Deletes the textures of the images dropped since the last time.
    pub fn sweep(&mut self, gl: &glow::Context) {
        let gone = match self.gone.lock() {
            Ok(mut gone) => std::mem::take(&mut *gone),
            Err(_) => return,
        };
        self.live = self.live.saturating_sub(gone.len());
        for texture in gone {
            unsafe { gl.delete_texture(texture) };
        }
    }

    /// How many images there are: made, and their textures not deleted yet.
    pub fn live(&self) -> usize {
        self.live
    }
}
