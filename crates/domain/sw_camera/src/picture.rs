//! The seam to what decodes a camera (CAM-2): the picture of a frame.

use std::sync::{Arc, PoisonError, RwLock};
use sw_api_types::TrackRef;
use sw_camera_api::CameraFrame;

/// Bytes of a pixel: red, green, blue and opacity.
const PIXEL_BYTES: usize = 4;

/// Where the pictures of frames come from.
///
/// An implementation finds the key at or before the frame, decodes on from there, and holds what it decoded: a caller asks
/// again each frame of the screen.
// TODO(CAM-2): implement it on eventfull's frame source once that decodes a packet track without FFmpeg
pub trait Pictures: Send + Sync {
    /// The picture of `frame` of the camera `track`; `None` while it is not decoded. It never waits.
    fn picture(&self, track: TrackRef, frame: &CameraFrame) -> Option<FramePicture>;
}

/// A frame as decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FramePicture {
    size: [usize; 2],
    rgba: Arc<[u8]>,
}

impl FramePicture {
    /// A picture of `size`, its width and height in pixels, whose pixels are `rgba`, row by row from the top. `None` where
    /// there are more or fewer of them, or none.
    pub fn new(size: [usize; 2], rgba: Arc<[u8]>) -> Option<Self> {
        let [width, height] = size;
        let whole = width.checked_mul(height)?.checked_mul(PIXEL_BYTES)?;
        (whole > 0 && whole == rgba.len()).then_some(Self { size, rgba })
    }

    /// Its width and height in pixels.
    pub fn size(&self) -> [usize; 2] {
        self.size
    }

    /// Its pixels: red, green, blue and opacity, row by row from the top.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

/// The source of pictures the app uses; none until one is set.
#[derive(Default)]
pub struct PictureSource(RwLock<Option<Arc<dyn Pictures>>>);

impl PictureSource {
    /// Takes the pictures from `pictures` from now on.
    pub fn set(&self, pictures: Arc<dyn Pictures>) {
        // the one change is an assignment, so what a panic left is whole
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Some(pictures);
    }

    /// The source; `None` where nothing decodes a camera.
    pub fn get(&self) -> Option<Arc<dyn Pictures>> {
        self.0.read().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl core::fmt::Debug for PictureSource {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("PictureSource").field(&self.get().is_some()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_has_as_many_pixels_as_its_size_says() {
        let of = |size, bytes: usize| FramePicture::new(size, vec![0; bytes].into()).is_some();
        assert!(of([2, 3], 24));
        for (size, bytes) in [([2, 3], 23), ([2, 3], 25), ([0, 3], 0), ([usize::MAX, 2], 8)] {
            assert!(!of(size, bytes), "{size:?} of {bytes} bytes");
        }
    }
}
