//! What a person draws on the axis across: places, regions and bands (DATA-18).
//!
//! Values apart from the drawing: the handles change them, and whatever paints a plot reads them.

use eventfull_table_api::{DrawnBandsOwned, DrawnPlacesOwned, DrawnRegionsOwned};

/// A setting drawn in a plot. Each knows the unit of the axis it was drawn on.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    /// Single places, such as the knots of a baseline.
    Places(DrawnPlacesOwned),
    /// Stretches, such as what a baseline leaves out.
    Regions(DrawnRegionsOwned),
    /// Bands, such as those a fit starts from.
    Bands(DrawnBandsOwned),
}

impl Drawn {
    /// How many there are.
    pub fn len(&self) -> usize {
        match self {
            Self::Places(drawn) => drawn.places.len(),
            Self::Regions(drawn) => drawn.regions.len(),
            Self::Bands(drawn) => drawn.bands.len(),
        }
    }

    /// Whether nothing is drawn.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The unit of the axis it was drawn on, empty for none.
    pub fn unit(&self) -> &str {
        match self {
            Self::Places(drawn) => &drawn.unit,
            Self::Regions(drawn) => &drawn.unit,
            Self::Bands(drawn) => &drawn.unit,
        }
    }
}
