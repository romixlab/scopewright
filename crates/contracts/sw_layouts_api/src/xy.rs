//! How an XY view draws its path, as `set_xy_tube`, `set_xy_grid` and `set_xy_screen` take it (TL-262).

use ww_api::prelude::*;

/// What an XY view draws its path as: a plain line, or the light of a CRT with one of the phosphors scopes had.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum XyTube {
    /// No tube: a line through the samples.
    Lines,
    /// Phosphor in the path's own colour; it keeps the persistence the view has.
    Own,
    /// P1: green, tens of milliseconds.
    P1,
    /// P3: amber, tens of milliseconds.
    P3,
    /// P4: white, tens of milliseconds.
    P4,
    /// P7: a blue flash, then a yellow-green afterglow for seconds.
    P7,
    /// P11: blue, a fast one.
    P11,
    /// P31: bright green, a fast one.
    P31,
    /// P39: green, a long afterglow.
    P39,
}

/// The ground an XY view draws its path on, chosen apart from its tube.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum XyScreen {
    /// A dark screen under a tube's light, otherwise the theme's ground.
    AsTube,
    /// The theme's ground, whatever the tube.
    Theme,
    /// Black.
    Black,
    /// Grey green: P31 or P1 behind clear glass.
    P31Clear,
    /// Deep green: a green filter.
    GreenFilter,
    /// Deep blue green: P31 behind a blue filter.
    BlueFilter,
    /// Dark amber: P7 behind an amber filter.
    AmberFilter,
    /// Blue grey: P11 behind clear glass.
    P11Clear,
    /// Grey white: P4 without a filter.
    P4Bare,
    /// Pale yellow: P7 without a filter.
    P7Bare,
}

/// The grid under an XY view's path.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum XyGrid {
    /// None.
    None,
    /// Lines on round values.
    Lines,
    /// Dots where those lines would cross.
    Dots,
    /// The graticule of a scope: 10 by 8 divisions, fixed in the view.
    Scope,
    /// Circles and spokes around zero.
    Polar,
    /// The points and decision borders of a modulation.
    Constellation {
        /// Which one.
        modulation: XyModulation,
    },
}

/// The modulation whose constellation an XY view draws.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum XyModulation {
    /// 2 points.
    Bpsk,
    /// 4 points.
    Qpsk,
    /// 8 points on a circle.
    Psk8,
    /// 16 points in a square.
    Qam16,
    /// 64 points in a square.
    Qam64,
    /// 256 points in a square.
    Qam256,
}
