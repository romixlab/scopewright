//! How an XY view draws its path, as `set_xy_tube` and `set_xy_grid` take it (TL-262).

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
