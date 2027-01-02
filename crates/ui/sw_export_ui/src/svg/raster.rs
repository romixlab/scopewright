//! The pixels of what has no shape: waveforms and images of a window that is on screen, drawn once more on a clear ground.
//!
//! `eventfull_export_picture` draws a view of its own with a renderer of its own. What is on screen has its textures and the
//! buffers of its waveforms in the renderer of its window, so that one draws it here, in between two frames.

use egui::epaint::{ClippedPrimitive, ClippedShape};
use egui::{Context, Rect};
use egui_wgpu::{RenderState, Renderer, ScreenDescriptor, wgpu};
use eventfull_export_picture::{PictureError, PictureSize, Pixels};
use std::pin::Pin;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::task::{Poll, Waker};

/// The bytes of a pixel.
const CHANNELS: u32 = 4;

/// What an error scope of the GPU answers.
type Failure = Pin<Box<dyn Future<Output = Option<wgpu::Error>> + Send>>;

/// A part of a window on its way from the GPU.
pub struct Raster {
    device: wgpu::Device,
    buffer: wgpu::Buffer,
    size: [u32; 2],
    row_bytes: u32,
    /// Whether the window has blue before red.
    is_bgra: bool,
    mapped: Receiver<Result<(), wgpu::BufferAsyncError>>,
    failures: Vec<Failure>,
}

impl Raster {
    /// Draws `shapes`, in points of the window `ctx` whose GPU `state` is, and starts to read back the part of it that begins
    /// at the pixel `min` and has the pixels of `size`. Call it between two frames of the window.
    ///
    /// # Errors
    ///
    /// When the part is no part of the window, the GPU takes no picture of its size, or the window has colours of another make.
    pub fn of(
        (ctx, state): (&Context, &RenderState),
        shapes: Vec<ClippedShape>,
        (min, size): ([u32; 2], PictureSize),
    ) -> Result<Self, PictureError> {
        use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba8UnormSrgb};
        let RenderState { device, queue, renderer, target_format, .. } = state;
        let is_bgra = matches!(target_format, Bgra8Unorm | Bgra8UnormSrgb);
        if !is_bgra && !matches!(target_format, Rgba8Unorm | Rgba8UnormSrgb) {
            return Err(PictureError::Lost);
        }
        size.fits(&device.limits())?;
        let [width, height] = size.pixels();
        let window = pixels_of(ctx).map(|side| side.min(device.limits().max_texture_dimension_2d));
        let [right, below] = [min[0].saturating_add(width), min[1].saturating_add(height)];
        if right > window[0] || below > window[1] {
            return Err(PictureError::TooLarge { pixels: [right, below] });
        }
        let screen = ScreenDescriptor { size_in_pixels: window, pixels_per_point: ctx.pixels_per_point() };
        let jobs = ctx.tessellate(shapes, screen.pixels_per_point);
        let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let texture = canvas(device, window, *target_format);
        let mut commands = renderer.write().update_buffers(device, queue, &mut encoder, &jobs, &screen);
        paint(&mut encoder, &renderer.read(), &texture, (&jobs, &screen));
        let row_bytes = (width * CHANNELS).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = copied(device, &mut encoder, &texture, (min, size.pixels(), row_bytes));
        commands.push(encoder.finish());
        queue.submit(commands);
        // within the error scopes too: an error outside of them ends the app
        let (sender, mapped) = sync_channel(1);
        // a readback that was dropped has nobody who waits
        buffer.map_async(wgpu::MapMode::Read, .., move |answer| drop(sender.send(answer)));
        let failures: Vec<Failure> = vec![Box::pin(validation.pop()), Box::pin(memory.pop())];
        Ok(Self {
            device: device.clone(),
            buffer,
            size: [width, height],
            row_bytes,
            is_bgra,
            mapped,
            failures,
        })
    }

    /// Gives the pixels once they are there, those in the places `blank` clear, which are in pixels of the part: call it once a
    /// frame. It never waits.
    ///
    /// # Errors
    ///
    /// When the GPU did not draw them or does not give them back.
    pub fn poll(&mut self, blank: &[Rect]) -> Result<Option<Pixels>, PictureError> {
        self.device.poll(wgpu::PollType::Poll).map_err(PictureError::Poll)?;
        let mut waker = std::task::Context::from_waker(Waker::noop());
        let mut failed = None;
        self.failures.retain_mut(|failure| match failure.as_mut().poll(&mut waker) {
            Poll::Ready(error) => {
                // the later one: too little memory is the cause of what is invalid after it
                failed = error.or(failed.take());
                false
            }
            Poll::Pending => true,
        });
        if let Some(error) = failed {
            return Err(PictureError::Draw(error));
        }
        if !self.failures.is_empty() {
            return Ok(None);
        }
        match self.mapped.try_recv() {
            Ok(answer) => answer.map_err(PictureError::Read)?,
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => return Err(PictureError::Lost),
        }
        let view = self.buffer.get_mapped_range(..).map_err(PictureError::Reach)?;
        let mut bytes = packed(&view, self.size, (self.row_bytes, self.is_bgra));
        for rect in blank {
            clear(&mut bytes, self.size, *rect);
        }
        Ok(Pixels::from_premultiplied(self.size, bytes))
    }
}

/// What a window of `size` pixels in `format` is drawn on.
fn canvas(device: &wgpu::Device, [width, height]: [u32; 2], format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sw_export_ui.svg"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Draws `jobs` on the clear `texture`.
fn paint(
    encoder: &mut wgpu::CommandEncoder,
    renderer: &Renderer,
    texture: &wgpu::Texture,
    (jobs, screen): (&[ClippedPrimitive], &ScreenDescriptor),
) {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let attachment = wgpu::RenderPassColorAttachment {
        view: &view,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        },
        depth_slice: None,
    };
    let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("sw_export_ui.svg"),
        color_attachments: &[Some(attachment)],
        ..Default::default()
    });
    renderer.render(&mut pass.forget_lifetime(), jobs, screen);
}

/// A buffer that gets the part of `texture` from `min` on, `size` large, in rows of `row_bytes`.
fn copied(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    (min, [width, height], row_bytes): ([u32; 2], [u32; 2], u32),
) -> wgpu::Buffer {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sw_export_ui.svg"),
        size: u64::from(row_bytes) * u64::from(height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let from = wgpu::TexelCopyTextureInfo {
        origin: wgpu::Origin3d { x: min[0], y: min[1], z: 0 },
        ..texture.as_image_copy()
    };
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row_bytes), rows_per_image: None };
    let into = wgpu::TexelCopyBufferInfo { buffer: &buffer, layout };
    encoder.copy_texture_to_buffer(from, into, wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
    buffer
}

/// The pixels of the window `ctx`, from left to right and from top to bottom.
fn pixels_of(ctx: &Context) -> [u32; 2] {
    let screen = ctx.input(|input| input.viewport_rect()).size() * ctx.pixels_per_point();
    [screen.x, screen.y].map(|side| side.round().max(1.0) as u32)
}

/// The rows of `padded`, each `row_bytes` long, without their ends and with red first.
fn packed(padded: &[u8], [width, height]: [u32; 2], (row_bytes, is_bgra): (u32, bool)) -> Vec<u8> {
    let row = (width * CHANNELS) as usize;
    let rows = padded.chunks(row_bytes as usize).take(height as usize);
    let mut bytes: Vec<u8> = rows.flat_map(|padded| padded.iter().take(row).copied()).collect();
    if is_bgra {
        bytes.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
    }
    bytes
}

/// Clears each pixel of `bytes` that `rect` touches.
fn clear(bytes: &mut [u8], [width, height]: [u32; 2], rect: Rect) {
    let side = |from: f32, to: f32, most: u32| {
        let most = most as usize;
        let from = (from.floor().max(0.0) as usize).min(most);
        from..(to.ceil().max(0.0) as usize).clamp(from, most)
    };
    let (columns, rows) = (side(rect.min.x, rect.max.x, width), side(rect.min.y, rect.max.y, height));
    let channels = CHANNELS as usize;
    let lines = bytes.chunks_exact_mut(width.max(1) as usize * channels);
    for line in lines.skip(rows.start).take(rows.len()) {
        if let Some(pixels) = line.get_mut(columns.start * channels..columns.end * channels) {
            pixels.fill(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{clear, packed};
    use egui::{Rect, pos2};

    #[test]
    fn rows_lose_their_ends_and_blue_goes_last() {
        let padded = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0];
        assert_eq!(packed(&padded, [1, 2], (8, false)), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(packed(&padded, [1, 2], (8, true)), [3, 2, 1, 4, 7, 6, 5, 8]);
    }

    #[test]
    fn a_blank_place_loses_each_pixel_it_touches_and_no_other() {
        let mut bytes = vec![9; 3 * 2 * 4];
        clear(&mut bytes, [3, 2], Rect::from_min_max(pos2(0.9, 0.2), pos2(1.1, 0.8)));
        assert_eq!(bytes, [[0_u8; 8].as_slice(), &[9; 16]].concat(), "the first two pixels of the first row");
        clear(&mut bytes, [3, 2], Rect::from_min_max(pos2(-5.0, -5.0), pos2(99.0, 99.0)));
        assert!(bytes.iter().all(|byte| *byte == 0), "one larger than the picture clears all of it");
    }
}
