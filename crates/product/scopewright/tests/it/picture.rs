//! The app's image snapshots: the bottom bar's size of the session's data is masked in each (PLAT-8). It counts the
//! bytes a dependency allocates, so it moves with a lock file and not with the UI.

use crate::settled::TestSession;
use crate::ui::app_on;
use egui::Rect;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use scopewright::pages::Page;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use sw_capture::{SeriesTrack, Tick, TrackHints};
use ww_si::Magnitude;
use ww_tape::Element;

/// The units a size ends in.
const UNITS: [&str; 5] = [" B", " KiB", " MiB", " GiB", " TiB"];

/// Whether `text` is the readout of the size of a session's data: where it lies, then its bytes.
fn is_size(text: &str) -> bool {
    let kept = ["RAM ", "Saved ", "Untitled ", "Kept "].iter().any(|kept| text.starts_with(kept));
    kept && UNITS.iter().any(|unit| text.ends_with(unit))
}

/// The readouts of the size of a session's data in `h` now: what each says, and where it lies.
fn readouts<S>(h: &Harness<'_, S>) -> Vec<(String, Rect)> {
    let sizes = By::new().predicate(|node| node.value().is_some_and(|text| is_size(&text)));
    h.query_all(sizes).filter_map(|node| Some((node.accesskit_node().value()?, node.rect()))).collect()
}

/// Masks the readouts of the size of a session's data in what `h` shows, until its next step.
fn mask_sizes<S>(h: &mut Harness<'_, S>) {
    for (_, at) in readouts(h) {
        h.mask(at);
    }
}

/// Compares what `h` shows with the snapshot `name`, the size of the session's data masked.
pub(crate) fn picture<S>(h: &mut Harness<'_, S>, name: impl Into<String>) {
    mask_sizes(h);
    h.snapshot_options(name, &sw_ui_testkit::snapshot_options());
}

/// The size the bottom bar says of a session that holds `samples`, and the pixels of its Devices page without and with
/// the mask.
fn shown(samples: &[i16]) -> (String, Vec<u8>, Vec<u8>) {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(crate::agents::StillClock));
    record(&session, samples);
    let mut h = app_on(session);
    h.state_mut().app_mut().show_page(Page::Devices);
    h.run_steps(4);
    let size = readouts(&h).pop().expect("the bar says a size").0;
    let plain = h.render().expect("rendered").into_raw();
    mask_sizes(&mut h);
    (size, plain, h.render().expect("rendered").into_raw())
}

/// Writes `samples` to a run of `session`.
pub(crate) fn record(session: &TestSession, samples: &[i16]) {
    let mut capture = session.commands().captures().begin(7).expect("a run");
    let series = SeriesTrack {
        label: "samples",
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: NonZeroU32::new(1_000).expect("not 0"),
        scale: Magnitude::ONE,
    };
    let (_, mut writer) = capture.add_series(&series, Tick(0), TrackHints::default()).expect("a track");
    writer.push_samples(samples).expect("written");
    writer.seal().expect("sealed");
    drop(writer);
    capture.close().expect("closed");
}

/// Most levels of a colour that one glyph differs by between two places in the font atlas: the digits drawn before it
/// decide its place, and the rasteriser rounds there.
const LEVELS_APART_MAX: u8 = 1;

/// Data the page does not show changes the size alone, as a dependency that allocates more does: the picture stays.
#[test]
fn a_picture_does_not_depend_on_the_size_of_the_data() {
    let noise: Vec<i16> = (0..30_000_i16).map(|n| n.wrapping_mul(7_919)).collect();
    let (small, plain, masked) = shown(noise.get(..100).expect("as many"));
    let (large, plain_large, masked_large) = shown(&noise);
    assert_ne!(small, large, "the sizes differ");
    assert!(plain != plain_large, "the size shows without the mask");
    assert_eq!(masked.len(), masked_large.len(), "the pictures have one size");
    let apart = masked.iter().zip(&masked_large).map(|(one, other)| one.abs_diff(*other)).max();
    assert!(
        apart.is_some_and(|apart| apart <= LEVELS_APART_MAX),
        "with it the pictures are the same: {small} and {large}, {apart:?} levels apart"
    );
}
