//! What the harness in the page tells.

use exact_units::{Hz, Millis};
use serde::Deserialize;

/// One frame of the app's canvas.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Frame {
    /// The frame's number, from 1.
    pub frame: u64,
    /// How long the app took to draw it.
    #[serde(rename = "took_ms")]
    pub took: Millis<f64>,
    /// The time since the frame before.
    #[serde(rename = "gap_ms")]
    pub gap: Millis<f64>,
    /// The backend that drew it.
    pub renderer: String,
    /// What became of the device the page is about: empty while it is being opened, `open`, or why it is not.
    pub device: String,
    /// The title of the page.
    pub title: String,
    /// The start of the address of the page's icon.
    pub icon: String,
    /// How many colours the canvas showed, on the frames looked at.
    pub colours: Option<usize>,
    /// Changes with the picture, on the frames looked at.
    pub hash: Option<u32>,
}

/// Everything told so far.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// The frames, oldest first.
    pub frames: Vec<Frame>,
    /// The errors of the console, the page and its policy.
    pub errors: Vec<String>,
    /// What the test's own scripts in the page told, oldest first.
    pub notes: Vec<String>,
    /// The pictures of the canvas asked for, as PNG.
    pub pictures: Vec<Vec<u8>>,
}

/// One message of the harness.
#[derive(Deserialize)]
#[serde(untagged)]
enum Told {
    Error { error: String },
    Note { note: String },
    Frame(Frame),
}

/// The colours of a canvas that shows more than an empty window.
const COLOURS_MIN: usize = 8;

impl Seen {
    pub(crate) fn take(&mut self, text: &str) {
        match serde_json::from_str(text) {
            Ok(Told::Error { error }) => self.errors.push(error),
            Ok(Told::Note { note }) => self.notes.push(note),
            Ok(Told::Frame(frame)) => self.frames.push(frame),
            Err(error) => self.errors.push(format!("the harness told {text:?}: {error}")),
        }
    }

    /// Whether the canvas showed the app.
    #[must_use]
    pub fn painted(&self) -> bool {
        self.frames.iter().any(|frame| frame.colours.is_some_and(|colours| colours >= COLOURS_MIN))
    }

    /// How many different pictures were seen from frame `from` on.
    #[must_use]
    pub fn pictures_from(&self, from: u64) -> usize {
        let hashes = self.frames.iter().filter(|frame| frame.frame >= from).filter_map(|frame| frame.hash);
        hashes.collect::<std::collections::BTreeSet<_>>().len()
    }

    /// The number of the last frame, 0 before the first.
    #[must_use]
    pub fn last(&self) -> u64 {
        self.frames.last().map_or(0, |frame| frame.frame)
    }

    /// The median and the 95th percentile of the time the app took for a frame from `from` on, and the rate at which
    /// the browser showed them. `None` before the first.
    #[must_use]
    pub fn times_from(&self, from: u64) -> Option<(Millis<f64>, Millis<f64>, Hz<f64>)> {
        let timed: Vec<&Frame> = self.frames.iter().filter(|frame| frame.frame >= from && frame.hash.is_none()).collect();
        let sorted = |of: fn(&Frame) -> Millis<f64>| {
            let mut times: Vec<f64> = timed.iter().map(|frame| of(frame).get()).collect();
            times.sort_by(f64::total_cmp);
            times
        };
        let (took, gaps) = (sorted(|frame| frame.took), sorted(|frame| frame.gap));
        let median = |times: &[f64]| times.get(times.len() / 2).copied();
        let most = *took.get(took.len() * 95 / 100)?;
        let rate = Hz::try_new(1000.0 / median(&gaps)?).ok()?;
        Some((Millis::try_new(median(&took)?).ok()?, Millis::try_new(most).ok()?, rate))
    }
}
