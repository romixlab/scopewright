//! The reader of samples without a header, by settings.

use core::num::{NonZeroU16, NonZeroU32};

use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, Sure};
use eventfull_reader_module::{Desk, Group, Reader, Result as ReadResult, Work, settings};
use eventfull_sound::SoundShape;
use shrink_wrap::prelude::*;
use sw_sound_files::{ByteOrder, Number, RawLayout, Sign, SoundFile, told};
use ww_si::units::Channel;
use ww_si::{Bytes, Count, Hz};

use crate::RAW;
use crate::blocks::Blocks;
use crate::recognise::extension;
use crate::sound::{give, refused};

/// The extensions of files of nothing but samples.
const EXTENSIONS: [&str; 2] = ["raw", "pcm"];
/// The most channels.
const CHANNELS_MAX: Count<Channel, u16> = Count::new(1024);
/// The id of the settings: that of the module, a dot and a word.
const GROUP: &str = "tech.vhrd.scopewright-readers.sound.raw";

/// How a file of nothing but samples is laid out. The channels of each sample stand one after the other.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct RawSettings {
    /// Samples a second, each with every channel.
    pub rate: Hz<u32>,
    /// The channels, 1 to 1024.
    // spirit-level: allow(C0035) a person types it: one out of range is refused beside its field, in words
    pub channels: Count<Channel, u16>,
    /// How a value is stored.
    pub number: RawNumber,
    /// Which byte of a value comes first.
    pub order: RawOrder,
}

/// How a value is stored.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum RawNumber {
    /// An integer of 8 bits, 128 being silence.
    U8,
    /// An integer of 8 bits, 0 being silence.
    I8,
    /// An integer of 16 bits.
    #[default]
    I16,
    /// An integer of 24 bits in 3 bytes.
    I24,
    /// An integer of 32 bits.
    I32,
    /// A float of 32 bits, full scale 1.
    F32,
    /// A float of 64 bits, full scale 1.
    F64,
    /// G.711 A-law in a byte.
    ALaw,
    /// G.711 µ-law in a byte.
    MuLaw,
}

/// Which byte of a value comes first.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum RawOrder {
    /// The lowest, as in a WAV file.
    #[default]
    Little,
    /// The highest, as in an AIFF file.
    Big,
}

impl Default for RawSettings {
    fn default() -> Self {
        Self {
            rate: Hz::new(48_000),
            channels: Count::new(1),
            number: RawNumber::default(),
            order: RawOrder::default(),
        }
    }
}

impl Group for RawSettings {
    const ID: &'static str = GROUP;
    const LABEL: &'static str = "Raw samples";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::RawSettings);

    fn check(&self) -> core::result::Result<(), (&'static str, String)> {
        self.layout().map(|_| ())
    }
}

impl RawSettings {
    /// The layout these settings say.
    ///
    /// # Errors
    ///
    /// The field that cannot be used, and why, as a sentence.
    fn layout(&self) -> core::result::Result<RawLayout, (&'static str, String)> {
        let rate = NonZeroU32::new(self.rate.get()).ok_or_else(|| ("rate", "A sound has at least one sample a second.".to_owned()))?;
        let channels = NonZeroU16::new(self.channels.get()).filter(|_| self.channels <= CHANNELS_MAX);
        let channels = channels.ok_or_else(|| ("channels", format!("A sound has 1 to {} channels.", CHANNELS_MAX.get())))?;
        let number = self.number.number().ok_or_else(|| newer("number"))?;
        let order = match self.order {
            RawOrder::Little => ByteOrder::Little,
            RawOrder::Big => ByteOrder::Big,
            RawOrder::Unknown(_) => return Err(newer("order")),
        };
        Ok(RawLayout { shape: SoundShape { rate, channels }, number, order })
    }
}

impl RawNumber {
    /// The same for the reader of the bytes; none for a choice of a newer version.
    const fn number(self) -> Option<Number> {
        Some(match self {
            Self::U8 => Number::U8,
            Self::I8 => Number::I8,
            Self::I16 => Number::I16,
            Self::I24 => Number::I24,
            Self::I32 => Number::I32,
            Self::F32 => Number::F32,
            Self::F64 => Number::F64,
            Self::ALaw => Number::ALaw,
            Self::MuLaw => Number::MuLaw,
            Self::Unknown(_) => return None,
        })
    }
}

/// The error of `field`, whose choice is one of a newer version.
fn newer(field: &'static str) -> (&'static str, String) {
    (field, "This version does not know the choice.".to_owned())
}

/// Reads samples without a header.
pub(crate) struct Raw;

impl Reader for Raw {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: RAW.to_owned(),
            label: "Raw samples".to_owned(),
            about: "Reads a file of nothing but samples as sound. The file does not say its rate, channels and kind of number: \
                    the settings do."
                .to_owned(),
            extensions: EXTENSIONS.map(str::to_owned).to_vec(),
            signatures: vec![],
            settings: vec![RawSettings::ID.to_owned()],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        let is_named = extension(&file.file.name).is_some_and(|own| EXTENSIONS.iter().any(|name| own.eq_ignore_ascii_case(name)));
        // samples may look like frames of MP3 by chance, and never like a mark
        let mark = told(&file.head, Bytes::new(file.file.size)).filter(|told| matches!(told.sign, Sign::Mark | Sign::Tags));
        (is_named && !file.head.is_empty() && mark.is_none()).then(|| {
            let why = "Only the ending of the file says that it holds samples. Set their rate, channels and kind of number.";
            (Sure::Perhaps, why.to_owned())
        })
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(async move {
            let settings = settings::<RawSettings>(&request.settings)?;
            let layout = settings.layout().map_err(|(_, why)| eventfull_reader_module::failed(why))?;
            let blocks = Blocks::new(Bytes::new(desk.size()));
            let file = SoundFile::open_raw(blocks.source(), layout).map_err(|error| refused(&error))?;
            give(desk, (file, blocks), &request.file.name).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{RawNumber, RawOrder, RawSettings};
    use crate::MODULE;
    use eventfull_reader_module::Group as _;
    use ww_si::{Count, Hz};

    #[test]
    fn settings_that_make_no_sound_are_refused() {
        let right = RawSettings::default();
        assert_eq!(right.check(), Ok(()));
        let field = |settings: RawSettings| settings.check().map_err(|(field, _)| field);
        assert_eq!(field(RawSettings { rate: Hz::new(0), ..right }), Err("rate"));
        assert_eq!(field(RawSettings { channels: Count::new(0), ..right }), Err("channels"));
        assert_eq!(field(RawSettings { channels: Count::new(1024), ..right }), Ok(()));
        assert_eq!(field(RawSettings { channels: Count::new(1025), ..right }), Err("channels"));
        assert_eq!(field(RawSettings { number: RawNumber::MuLaw, order: RawOrder::Big, ..right }), Ok(()));
    }

    #[test]
    fn the_id_of_the_settings_is_one_of_the_module() {
        assert_eq!(RawSettings::ID, format!("{MODULE}.raw"));
    }
}
