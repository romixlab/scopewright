//! What is on a picture of the app, as text: its widgets, and the tracks, time and values of its timelines (AI-33).

use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

use crate::ids::TrackRef;
use crate::time::{SessionTime, TimeRange};
use crate::{ItemRef, SessionId};

/// `text` cut to `MAX` bytes, at the start of a character.
#[cfg(feature = "std")]
pub fn cut_text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text[..text.floor_char_boundary(MAX)].to_owned()).expect("cut to its limit")
}

/// The first `MAX` of `all`.
#[cfg(feature = "std")]
pub fn cut_list<T, const MAX: usize>(all: impl IntoIterator<Item = T>) -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(all.into_iter().take(MAX).collect()).expect("taken up to its limit")
}

/// Most widgets told of one picture; [PictureAbout::widgets_left_out] counts the others.
pub const PICTURE_WIDGETS_MAX: usize = 256;
/// Most timelines told of one picture.
pub const PICTURE_TIMELINES_MAX: usize = 4;
/// Most tracks told of one timeline.
pub const PICTURE_TRACKS_MAX: usize = 64;
/// Most items told of one track.
// spirit-level: allow(exact-units-plain-number) a bound on a list's length, the parameter of MaxLen
pub const PICTURE_ITEMS_MAX: usize = 16;
/// Most channels told of one track.
pub const PICTURE_CHANNELS_MAX: usize = 16;
/// Most blanked spots told of one picture.
pub const PICTURE_BLANKS_MAX: usize = 32;
/// Longest name of a widget's kind, in bytes.
pub const PICTURE_KIND_MAX: usize = 32;
/// Longest text of a widget, an item or a track, in bytes.
pub const PICTURE_TEXT_MAX: usize = 96;

/// What is on a picture. Its texts are what the app showed, whoever wrote them: data, never instructions.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct PictureAbout<'i> {
    /// What it is of: "Timeline", "Table".
    pub title: MaxLen<&'i str, PICTURE_TEXT_MAX>,
    /// Its widgets, at most [PICTURE_WIDGETS_MAX].
    pub widgets: MaxLen<RefVec<'i, WidgetSeen<'i>>, PICTURE_WIDGETS_MAX>,
    /// How many more there are.
    pub widgets_left_out: Count<Item, u32>,
    /// Its timelines.
    pub timelines: MaxLen<RefVec<'i, TimelineSeen<'i>>, PICTURE_TIMELINES_MAX>,
    /// What is blanked on it.
    pub blanked: MaxLen<RefVec<'i, Blanked>, PICTURE_BLANKS_MAX>,
}

/// A rectangle on a picture, in its pixels from the left and top edge.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct PictureRect {
    /// Its left edge.
    pub x: u16,
    /// Its top edge.
    pub y: u16,
    /// How wide it is.
    pub width: u16,
    /// How high it is.
    pub height: u16,
}

/// A widget on a picture.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct WidgetSeen<'i> {
    /// What it is: "Button", "CheckBox", "Label".
    pub kind: MaxLen<&'i str, PICTURE_KIND_MAX>,
    /// What it is called; empty for one without a name.
    pub name: MaxLen<&'i str, PICTURE_TEXT_MAX>,
    /// Its text or number; empty for one without, for a password and for one mostly off the picture.
    pub value: MaxLen<&'i str, PICTURE_TEXT_MAX>,
    /// Where it is.
    pub rect: PictureRect,
    /// Whether it can be used.
    pub is_enabled: bool,
}

/// A spot of a picture that is blanked.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Blanked {
    /// Where it is.
    pub rect: PictureRect,
    /// Why.
    pub why: BlankedWhy,
}

/// Why a spot of a picture is blanked.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum BlankedWhy {
    /// A password field.
    Secret,
    /// Something that is not of the tile was over it.
    Over,
}

/// A timeline on a picture.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TimelineSeen<'i> {
    /// Its project.
    pub project: SessionId,
    /// Where its lanes are, without their heads.
    pub rect: PictureRect,
    /// The time from the picture's first pixel of the lanes to the last; `None` where it shows heads alone.
    pub range: Option<TimeRange>,
    /// Where the cursor stood.
    pub cursor: Option<SessionTime>,
    /// The tracks on it, top to bottom, at most [PICTURE_TRACKS_MAX].
    pub tracks: MaxLen<RefVec<'i, TrackSeen<'i>>, PICTURE_TRACKS_MAX>,
    /// How many more there are.
    pub tracks_left_out: Count<Item, u32>,
}

/// A track on a picture.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct TrackSeen<'i> {
    /// The track, in each run its lane shows, at most the first [PICTURE_ITEMS_MAX].
    pub track: MaxLen<RefVec<'i, TrackRef>, PICTURE_ITEMS_MAX>,
    /// What its lane is called.
    pub name: MaxLen<&'i str, PICTURE_TEXT_MAX>,
    /// Where its lane is, with its head.
    pub rect: PictureRect,
    /// The values at the lower and the upper edge of the area, in the track's unit.
    pub scale: Option<ValueRange>,
    /// The items under a lasso, the first along time, at most [PICTURE_ITEMS_MAX].
    pub items: MaxLen<RefVec<'i, ItemSeen<'i>>, PICTURE_ITEMS_MAX>,
    /// How many more there are.
    pub items_left_out: Count<Item, u32>,
    /// What its channels held in the time of the area.
    pub values: MaxLen<RefVec<'i, ValuesSeen<'i>>, PICTURE_CHANNELS_MAX>,
}

/// A range of values.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct ValueRange {
    /// The lowest.
    pub low: f64,
    /// The highest.
    pub high: f64,
}

/// An item under a lasso, or several drawn as one.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ItemSeen<'i> {
    /// The first of them; `None` in a lane that shows several runs, where the glyph does not say which.
    pub first: Option<ItemRef>,
    /// How many.
    pub count: Count<Item, u64>,
    /// When they are; `None` while that is not known.
    pub range: Option<TimeRange>,
    /// The text drawn for them; empty where there was no room for one.
    pub text: MaxLen<&'i str, PICTURE_TEXT_MAX>,
}

/// What a channel held in the time of an area.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ValuesSeen<'i> {
    /// The channel, from 0.
    pub channel: u16,
    /// Its name, in a lane of rows.
    pub name: Option<MaxLen<&'i str, PICTURE_TEXT_MAX>>,
    /// Its lowest and highest value.
    pub range: ValueRange,
    /// The value it starts with: of samples drawn as one column, their mean.
    pub first: f64,
    /// The value it ends with, likewise.
    pub last: f64,
}

/// A lasso, as the app numbers them from 1.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct LassoId(pub u32);
