//! What one kind of input adds to the panel: a sound card its gain, its knob and its driver.

use crate::model::Ask;
use egui::{Context, Ui};
use sw_api::sw_session_api::{InputInfoOwned, SourceInfoOwned};
use ve_theme::Tone;

/// An input as the panel hands it to its parts.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    /// The input, as the session lists it.
    pub source: &'a SourceInfoOwned,
    /// What it told as an input; `None` until its device tells.
    pub info: Option<&'a InputInfoOwned>,
    /// Why nothing of its set-up changes now, such as a recording that runs; `None` when it can. A control that is
    /// off says it in its tooltip.
    pub off: Option<&'a str>,
}

/// What sets the level of an input: the advice on its loudness names it (REC-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelControl {
    /// The gain in the computer is the device's only one.
    Gain,
    /// A knob on the device; the gain in the computer stays at 0 dB.
    Knob,
    /// Nobody told.
    Unknown,
}

/// A line about something that is wrong with an input, drawn alike for every kind of input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    /// How bad it is.
    pub tone: Tone,
    /// What is wrong and what it does to the recording, in one sentence.
    pub text: String,
    /// The button that helps; `None` where none does.
    pub help: Option<Help>,
}

/// The button of a [Trouble].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Help {
    /// What [InputParts::act] gets when it is clicked.
    pub action: &'static str,
    /// The button's label.
    pub label: String,
    /// What a click does.
    pub tip: String,
    /// Why the button is off, in its tooltip; `None` while it works.
    pub off: Option<String>,
}

/// What one kind of input adds to the panel. The panel asks each part it was given, in order, and takes the first that
/// claims an input. A part keeps what it reads of its inputs by role; nothing here blocks.
pub trait InputParts: Send {
    /// Whether `source` is an input of this kind.
    fn claims(&self, source: &SourceInfoOwned) -> bool;

    /// Reads what changed of `inputs`, those this part claims that the panel shows, and takes the answers that came.
    /// Called once a frame before anything is drawn.
    fn poll(&mut self, ctx: &Context, inputs: &[&SourceInfoOwned]);

    /// The rows it adds to Set up, under the common ones; what the person asked of the session.
    fn set_up(&mut self, ui: &mut Ui, input: Input<'_>) -> Option<Ask>;

    /// The rows it adds to Technical details.
    fn details(&mut self, ui: &mut Ui, input: Input<'_>);

    /// What is wrong with `input` that only this part knows, the worst first; empty while all is well.
    fn trouble(&self, input: Input<'_>) -> Vec<Trouble>;

    /// Draws the question before a dangerous call of the part about `input`, while one waits for the person's answer (DEV-27).
    /// It shows with the input, also while Set up and the details are closed.
    fn question(&mut self, _ui: &mut Ui, _input: Input<'_>) {}

    /// Does `action`, the [Help::action] the person clicked beside a trouble of `input`.
    fn act(&mut self, input: Input<'_>, action: &'static str);

    /// What sets the level of `source`.
    fn level_control(&self, source: &SourceInfoOwned) -> LevelControl;

    /// Draws a camera, which has no level, under the name of its row: how it stands, its preview and what is wrong with it. Its
    /// first line and Set up stay the panel's.
    fn picture(&mut self, _ui: &mut Ui, _input: Input<'_>, _place: PicturePlace) -> Option<Ask> {
        None
    }

    /// What the panel says under its list of this kind of input as a whole, such as why the system offers none.
    fn note(&self) -> Option<String> {
        None
    }

    /// Why the camera of `source` cannot start to record now; `None` when it can.
    fn why_not(&self, _source: &SourceInfoOwned) -> Option<String> {
        None
    }
}

/// Where a camera is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PicturePlace {
    /// In its row, the picture with it.
    Row,
    /// In its row while the picture stands beside the list.
    RowBeside,
    /// Beside the list.
    Large,
}

/// The parts handed to the panel.
#[derive(Default)]
pub(crate) struct Parts(Vec<Box<dyn InputParts>>);

impl Parts {
    pub(crate) fn new(parts: Vec<Box<dyn InputParts>>) -> Self {
        Self(parts)
    }

    /// The part that claims `source`; `None` for an input with the common rows alone.
    pub(crate) fn of(&mut self, source: &SourceInfoOwned) -> Option<&mut (dyn InputParts + 'static)> {
        self.0.iter_mut().find(|part| part.claims(source)).map(Box::as_mut)
    }

    /// What the parts say of their kinds of input, under the list.
    pub(crate) fn notes(&self) -> Vec<String> {
        self.0.iter().filter_map(|part| part.note()).collect()
    }

    /// Why the camera of `source` cannot start to record now.
    pub(crate) fn why_not(&self, source: &SourceInfoOwned) -> Option<String> {
        self.0.iter().find(|part| part.claims(source))?.why_not(source)
    }

    /// Lets each part read what it shows of `sources`.
    pub(crate) fn poll(&mut self, ctx: &Context, sources: &[SourceInfoOwned]) {
        let mut left: Vec<&SourceInfoOwned> = sources.iter().collect();
        for part in &mut self.0 {
            let (claimed, others) = left.into_iter().partition::<Vec<_>, _>(|source| part.claims(source));
            part.poll(ctx, &claimed);
            left = others;
        }
    }
}
