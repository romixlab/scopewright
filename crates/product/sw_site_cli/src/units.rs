//! The units of the pages.

exact_units::unit! {
    /// A count of dots of a picture.
    pub(crate) struct Pixel = "px", base;
    /// A count of figures of a page.
    pub(crate) struct Figure = "figure", base;
    /// A count of numbered chapters of a page.
    pub(crate) struct Chapter = "chapter", base;
    /// A count of board traces of a page.
    pub(crate) struct Trace = "trace", base;
}

/// A width or a height of a picture.
pub(crate) type Px<T> = exact_units::Count<Pixel, T>;
