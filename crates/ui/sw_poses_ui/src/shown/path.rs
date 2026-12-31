//! The path of a point of the robot (FILE-37): read off the window's thread up to the playhead, and drawn as pieces.

use crate::legend::swatch;
use crate::model::{Model, answer};
use crate::scene::{Built, placed};
use crate::words;
use egui::{Color32, Ui};
use std::sync::Arc;
use sw_api::Caller;
use sw_api_types::{SessionSpan, SessionTime};
use sw_commands::{Commands, Posed};
use sw_panels::Failed;
use sw_poses::moment::Moment;
use sw_poses_api::{PosePoint, TraceAtOwned, TraceBindingOwned};
use sw_robot::{Place, Position, Turn};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::{Tip, Tokens, Tone, UiExt as _};
use ve_view3d::glam::Vec3;
use ve_view3d::{Mark, Part};

/// Which path is read.
#[derive(Clone)]
struct Wanted {
    at: SessionTime,
    posed: Arc<Posed>,
    /// How often the tracks changed before.
    changes: u64,
}

impl PartialEq for Wanted {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at && self.changes == other.changes && Arc::ptr_eq(&self.posed, &other.posed)
    }
}

/// The path of a view.
#[derive(Default)]
pub(crate) struct Paths {
    read: Option<(Wanted, TraceAtOwned)>,
    reading: Option<(Wanted, Option<Promise<TraceAtOwned, Failed>>)>,
    unread: Option<(Wanted, String)>,
}

impl Paths {
    /// Takes the path that was read, and reads the one up to `head` where another one shows.
    pub(crate) fn follow(&mut self, (model, commands): (&Model, &Commands), head: Option<SessionTime>) {
        if let Some((wanted, mut call)) = self.reading.take() {
            match answer(&mut call) {
                Some(Ok(path)) => (self.read, self.unread) = (Some((wanted, path)), None),
                Some(Err(why)) => (self.read, self.unread) = (None, Some((wanted, why))),
                None => self.reading = call.map(|call| (wanted, Some(call))),
            }
        }
        let traced = model.posed().filter(|posed| posed.set.trace.is_some());
        let Some((at, posed)) = head.zip(traced) else {
            (self.read, self.unread) = (None, None);
            return;
        };
        // an earlier moment of the same path stands until the next answer, the path of another point does not
        self.read
            .take_if(|(read, _)| read.posed.set.trace != posed.set.trace || read.posed.reading.robot != posed.reading.robot);
        let (_, changes) = model.changes();
        let wanted = Wanted { at, posed: Arc::clone(posed), changes };
        let is_read = self.read.as_ref().is_some_and(|(read, _)| *read == wanted);
        let is_failed = self.unread.as_ref().is_some_and(|(failed, _)| *failed == wanted);
        if self.reading.is_some() || is_read || is_failed {
            return;
        }
        let (commands, of) = (commands.clone(), wanted.clone());
        let call = move |_: Caller| {
            let (commands, wanted) = (commands.clone(), of.clone());
            async move { commands.traced(wanted.posed, wanted.at).await.map_err(Failed::from) }
        };
        let call = sw_panels::run(model.api(), Spec::read("poses.trace"), call);
        self.reading = Some((wanted, Some(call)));
    }

    /// The path that was read last.
    pub(crate) fn path(&self) -> Option<&TraceAtOwned> {
        self.read.as_ref().map(|(_, path)| path)
    }

    /// Why the last one did not read.
    pub(crate) fn failure(&self) -> Option<String> {
        self.unread.as_ref().map(|(_, why)| format!("The path is not drawn: {why}"))
    }
}

/// The colour of a path.
pub(crate) const fn ink(tokens: &Tokens) -> Color32 {
    let [_, teal, ..] = tokens.colors.cat;
    teal
}

/// The pieces of `path`, which turns with the root part as `moment` has it, and the name of its point at its end.
pub(crate) fn drawn(
    (built, moment): (&Built, &Moment),
    (path, of): (&TraceAtOwned, &TraceBindingOwned),
    colour: Color32,
) -> (Vec<Part>, Vec<Mark>) {
    let turn = moment.turn().unwrap_or(Turn::NONE);
    let at = |PosePoint { x, y, z }: PosePoint| placed(Place { at: turn.apply(Position { x, y, z }), turn: Turn::NONE }).0;
    let mut parts = Vec::with_capacity(path.points.len());
    let mut before: Option<Vec3> = None;
    for point in path.points.iter() {
        let here = at(point.point);
        if let Some(before) = before.filter(|before| !point.is_start && *before != here) {
            parts.push(built.guides.piece((before, here), colour));
        }
        before = Some(here);
    }
    let name = format!("path of {}", sw_panels::shown(of.part.as_str()));
    let end = before.map(|end| Mark::point(end, name).color(colour));
    (parts, end.into_iter().collect())
}

/// How long the path goes back, or why there is none.
pub(crate) fn legend(ui: &mut Ui, of: Option<&TraceBindingOwned>, (path, failure): (Option<&TraceAtOwned>, Option<String>)) {
    let Some(of) = of else { return };
    let tokens = Tokens::of_ui(ui);
    if let Some(why) = failure {
        ve_theme::props::notice(ui, Tone::Crit, why);
        return;
    }
    let part = sw_panels::shown(of.part.as_str());
    let back = words::span(of.span);
    let Some(path) = path else {
        ui.muted_label(format!("path of {part}: not read yet"));
        return;
    };
    if !path.unbound.is_empty() {
        let joint = sw_panels::shown(path.unbound.as_str());
        ui.muted_label(format!("No path of {part}: no track moves {joint}, which is on the way to it."));
        return;
    }
    if path.points.is_empty() {
        ui.muted_label(format!(
            "No path of {part}: a joint on the way to it has no value in the {back} before the playhead."
        ));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let about = "Where the point was, as seen from the root part. It is broken where a joint had no value.";
        swatch(ui, (ink(&tokens), &format!("path of {part}: {back} before the playhead")), about);
        let points = format!("{} points", path.points.len());
        let about = format!("Drawn with so many points out of the {} that were found", path.found.get());
        Tip::new("Points").value(points.as_str()).text(about).show(ui.muted_label(&points));
    });
}

/// `seconds` as a span; `None` for a number that is none.
pub(crate) fn span_of(seconds: f64) -> Option<SessionSpan> {
    let nanoseconds = (seconds * 1e9).round();
    (nanoseconds.is_finite() && nanoseconds > 0.0 && nanoseconds < 1e18).then(|| SessionSpan::new(nanoseconds as i64))
}
