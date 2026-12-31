//! Pictures of a view drawn for them alone (AI-33): a lane over a span, two series against each other with the playhead
//! at a time, or a robot in its pose at a time (FILE-36). The main window lays one out at a time, a pass a frame, off screen:
//! no view of the person moves.

use super::develop::on_picture;
use super::{ASKS_MAX, Taken};
use crate::offstage::Offstage;
use egui::{Rect, Vec2};
use egui_wgpu::RenderState;
use futures_channel::oneshot;
use std::collections::VecDeque;
use sw_api::sw_api_types::{
    Blanked, BlankedWhy, PICTURE_BLANKS_MAX, PICTURE_WIDGETS_MAX, PictureAboutOwned, WidgetSeenOwned, cut_list, cut_text,
};
use sw_api::sw_picture_api::{PICTURE_BYTES_MAX, PICTURE_PIXELS_MAX, PictureError, PictureOwned, PictureSize};
use sw_commands::{Commands, Develop, Framed, Wanted};
use sw_export_ui::{Photo, PhotoSize, Pixels, write_png};
use sw_timeline_ui::Looked;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Percent};

/// The colours of a pixel and how much it covers.
const CHANNELS: usize = 4;

/// A view to draw, its size in points and the scale asked.
type Sized = (Offstage, Vec2, Percent<u8>);

/// The pictures drawn off screen, in the order they were asked.
#[derive(Default)]
pub(super) struct Alone {
    waiting: VecDeque<(Wanted, oneshot::Sender<Taken>)>,
    drawing: Option<Drawing>,
}

/// The one drawn now.
struct Drawing {
    portrait: Offstage,
    photo: Photo,
    /// The pixels of a point.
    scale: f32,
    /// Whoever gets it may not see the frames of cameras.
    hides_cameras: bool,
    answer: oneshot::Sender<Taken>,
}

impl Alone {
    /// Draws what is `wanted` once those before it are done.
    pub(super) fn add(&mut self, wanted: Wanted, answer: oneshot::Sender<Taken>) {
        if self.waiting.len() < ASKS_MAX {
            self.waiting.push_back((wanted, answer));
        } else {
            let _unheard = answer.send(Err(PictureError::Busy));
        }
    }

    /// Goes on with them by a pass of the window `ctx`, whose GPU `state` is.
    pub(super) fn frame(&mut self, ctx: &egui::Context, state: Option<&RenderState>, commands: &Commands) {
        self.waiting.retain(|(_, answer)| !answer.is_canceled());
        self.drawing.take_if(|drawing| drawing.answer.is_canceled());
        if self.drawing.is_none()
            && let Some((wanted, answer)) = self.waiting.pop_front()
        {
            match state.ok_or(PictureError::NotDrawn).and_then(|state| begin((ctx, state), commands, &wanted)) {
                Ok((portrait, photo, scale)) => {
                    let hides_cameras = !wanted.cameras.sees(Some(wanted.session));
                    self.drawing = Some(Drawing { portrait, photo, scale, hides_cameras, answer });
                }
                Err(why) => {
                    let _unheard = answer.send(Err(why));
                }
            }
        }
        if let Some(mut drawing) = self.drawing.take() {
            match drawing.photo.frame(ctx, &mut drawing.portrait) {
                Ok(None) => self.drawing = Some(drawing),
                Ok(Some(pixels)) => drawing.done(ctx, pixels),
                Err(why) => {
                    let _unheard = drawing.answer.send(Err(not_drawn(&why)));
                }
            }
        }
        if self.drawing.is_some() || !self.waiting.is_empty() {
            ctx.request_repaint();
        }
    }
}

impl Drawing {
    /// Answers with the work that packs `pixels`.
    fn done(self, ctx: &egui::Context, pixels: Pixels) {
        let looked = self.portrait.looked(ctx);
        let (title, scale) = (self.portrait.title().to_owned(), self.scale);
        let cameras: Vec<Rect> = looked.iter().filter(|_| self.hides_cameras).flat_map(Looked::cameras).collect();
        let joints = self.portrait.joints();
        let develop: Develop = Box::new(move || {
            let shown = Shown { looked, joints, cameras: &cameras };
            packed(pixels, shown, (&title, scale))
        });
        let _unheard = self.answer.send(Ok(develop));
    }
}

/// Starts to draw what is `wanted` in the window of `ctx`, read as its caller reads it.
fn begin(
    (ctx, state): (&egui::Context, &RenderState),
    commands: &Commands,
    wanted: &Wanted,
) -> Result<(Offstage, Photo, f32), PictureError> {
    // `None` once the project closed: what was checked is of that one
    let commands = commands.of_project(wanted.connection, wanted.project).ok_or(PictureError::Late)?;
    let (mut portrait, points, asked) = portrait(ctx, &commands, wanted)?;
    let scale = scale_of(points, asked);
    let size = PhotoSize { points, scale, theme: None };
    let of = portrait.picture();
    let photo = Photo::begin((ctx, state), (of, size), String::new(), &mut portrait).map_err(|why| not_drawn(&why))?;
    Ok((portrait, photo, scale))
}

/// The view that is `wanted`.
fn portrait(ctx: &egui::Context, commands: &Commands, wanted: &Wanted) -> Result<Sized, PictureError> {
    let size = match &wanted.view {
        Framed::Lane(lane) => (lane.width, lane.height),
        Framed::Xy(xy) => (xy.width, xy.height),
        Framed::Robot(robot) => (robot.width, robot.height),
        Framed::Track(_) | Framed::Tile { .. } | Framed::Window => return Err(PictureError::NotDrawn),
    };
    let made = Offstage::of(ctx, commands, &wanted.view).ok_or(PictureError::NotDrawn)?;
    let mut portrait = made.map_err(|why| not_drawn(&why))?;
    if !wanted.cameras.sees(Some(wanted.session)) {
        portrait = portrait.without_cameras();
    }
    Ok((portrait, egui::vec2(f32::from(size.0), f32::from(size.1)), wanted.scale))
}

/// The pixels of a point: `asked`, less where `points` would pass the most pixels of a picture.
fn scale_of(points: Vec2, asked: Percent<u8>) -> f32 {
    let most = (PICTURE_PIXELS_MAX as f32 / (points.x * points.y)).sqrt();
    (f32::from(asked.get()) / 100.0).min(most)
}

/// The error of a view that was not drawn; the log says `why`.
fn not_drawn(why: &str) -> PictureError {
    let why = cut_text::<96>(why);
    logweaver_marks::warn!(name: "picture.undrawn", "a picture was not drawn: {why}", why: str = why.as_str());
    PictureError::NotDrawn
}

/// `pixels` as a picture headed `title`, half as large as often as it takes to fit the limit of its PNG.
fn packed(mut pixels: Pixels, shown: Shown<'_>, (title, mut scale): (&str, f32)) -> Result<PictureOwned, PictureError> {
    loop {
        let mut png = Vec::new();
        write_png(&mut png, &pixels, scale, &[], &|_| std::ops::ControlFlow::Continue(())).map_err(|why| not_drawn(&why.to_string()))?;
        let [width, height] = pixels.size();
        let length = Bytes::new(u32::try_from(png.len()).unwrap_or(u32::MAX));
        if let Ok(png) = MaxLen::<_, PICTURE_BYTES_MAX>::new(png) {
            let percent = Percent::new((scale * 100.0).round().clamp(1.0, 100.0) as u8);
            return Ok(PictureOwned {
                size: PictureSize { width, height, scale: percent, length },
                about: about(shown, (title, scale)),
                png,
            });
        }
        pixels = halved(&pixels).ok_or(PictureError::TooBig)?;
        scale /= 2.0;
    }
}

/// What was drawn, in points.
struct Shown<'a> {
    /// The timeline.
    looked: Option<Looked>,
    /// The joints of a robot with their values, and where the robot is.
    joints: Option<(Vec<(String, String)>, Rect)>,
    /// The lanes of cameras that are blank.
    cameras: &'a [Rect],
}

/// What the picture shows, a point being `scale` pixels.
fn about(shown: Shown<'_>, (title, scale): (&str, f32)) -> PictureAboutOwned {
    let Shown { looked, joints, cameras } = shown;
    let at = |rect: Rect| rect.is_positive().then(|| on_picture(rect * scale));
    let joints = joints.and_then(|(joints, room)| Some((joints, at(room)?)));
    let (joints, room) = joints.map_or((Vec::new(), None), |(joints, room)| (joints, Some(room)));
    let left_out = joints.len().saturating_sub(PICTURE_WIDGETS_MAX);
    let joints = joints.into_iter().zip(room.into_iter().cycle()).map(|((name, value), rect)| WidgetSeenOwned {
        kind: cut_text("Joint"),
        name: cut_text(&name),
        value: cut_text(&value),
        rect,
        is_enabled: true,
    });
    PictureAboutOwned {
        title: cut_text(title),
        timelines: cut_list(looked.and_then(|looked| looked.told(at))),
        blanked: cut_list::<_, PICTURE_BLANKS_MAX>(cameras.iter().filter_map(|rect| {
            let rect = at(*rect)?;
            Some(Blanked { rect, why: BlankedWhy::Camera })
        })),
        widgets_left_out: Count::new(u32::try_from(left_out).unwrap_or(u32::MAX)),
        widgets: cut_list(joints),
    }
}

/// `pixels` half as wide and high, each the mean of four; `None` once a side is a pixel.
fn halved(pixels: &Pixels) -> Option<Pixels> {
    let image = pixels.image();
    let [width, height] = image.resolution().map(|side| side / 2);
    let mut bytes = Vec::with_capacity(width * height * CHANNELS);
    for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
        let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(right, down)| image[(2 * x + right, 2 * y + down)].to_array());
        bytes.extend((0..CHANNELS).map(|channel| {
            let sum: u16 = four.iter().filter_map(|pixel| pixel.get(channel)).map(|value| u16::from(*value)).sum();
            (sum / 4) as u8
        }));
    }
    Pixels::from_premultiplied([u32::try_from(width).ok()?, u32::try_from(height).ok()?], bytes)
}

#[cfg(test)]
mod tests {
    use super::{PICTURE_PIXELS_MAX, Pixels, halved, scale_of};
    use egui::vec2;
    use ww_si::Percent;

    #[test]
    fn a_picture_past_the_most_pixels_is_drawn_smaller_and_a_small_one_as_asked() {
        assert!((scale_of(vec2(800.0, 300.0), Percent::new(50)) - 0.5).abs() < 1e-6);
        let scale = scale_of(vec2(4096.0, 4096.0), Percent::new(100));
        assert!(4096.0 * 4096.0 * scale * scale <= PICTURE_PIXELS_MAX as f32 * 1.001, "drawn at {scale}");
    }

    #[test]
    fn a_picture_made_half_as_large_holds_the_mean_of_each_four_pixels() {
        let four = [[0, 0, 0, 255], [100, 0, 0, 255], [0, 40, 0, 255], [100, 0, 8, 255]];
        let pixels = Pixels::from_premultiplied([2, 2], four.concat()).expect("four pixels");
        let half = halved(&pixels).expect("a pixel is left");
        assert_eq!(half.size(), [1, 1]);
        assert_eq!(half.image().pixels()[0].to_array(), [50, 10, 2, 255]);
        assert!(halved(&half).is_none(), "nothing smaller than a pixel");
    }
}
