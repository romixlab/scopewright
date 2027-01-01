//! One frequency shown everywhere (TL-291): the pointer over a spectrum marks its frequency on the spectrogram lanes of
//! the timeline, and the pointer over a spectrogram lane marks its own on the spectra.

use sw_across::Across;

/// Where a frequency is pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// On a spectrum, the view of this id.
    Spectrum(egui::Id),
    /// On the lanes of a timeline.
    Lanes(egui::Id),
}

/// The frequency under the pointer, in hertz, and where the pointer is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pointed(Option<(f64, On)>);

/// Says that the pointer `on` a view is at frequency `at`, or at none; only the view that said one takes it back.
pub fn point(ctx: &egui::Context, on: On, at: Option<f64>) {
    let across = Across::of(ctx);
    match at {
        Some(at) => across.give(Pointed(Some((at, on)))),
        None if across.with(|held: &mut Pointed| held.0.is_some_and(|(_, by)| by == on)) => across.give(Pointed(None)),
        None => {}
    }
}

/// The frequency pointed at in another view than `on`, in hertz.
pub fn pointed(ctx: &egui::Context, on: On) -> Option<f64> {
    let held = Across::of(ctx).show(ctx, |held: &mut Pointed| *held);
    held.0.filter(|(_, by)| *by != on).map(|(at, _)| at)
}
