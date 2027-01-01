//! The XY view as a picture (TL-61) and its menu's entry "Export…", which offers that and the data of its two series.

use super::{Look, Reading, XyWidget};
use crate::pictures::gpu;
use eventfull_gpu::GpuLanes;
use eventfull_time::Clock;
use eventfull_timeline::phosphor::BeamProvider;
use eventfull_timeline::theme;
use eventfull_timeline::xy::{XyLayer, XyView};
use eventfull_view::xy::{XyLook, XyTransform};
use eventfull_view::{Selection, Shared, ViewContext};
use std::sync::Arc;
use sw_across::Across;
use sw_api_types::{TrackId, TrackPair};
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::Commands;
use sw_export_ui::{DrawsPicture, ExportRequest, FilmView, First, PictureOf, PictureRequest, PictureView, Readiness, RenderState};
use sw_field_views_ui::{on_axes, samples_max};
use sw_linked_ui::exporting::fact;
use sw_linked_ui::exporting::{other_project, range, source, spans};
use sw_linked_ui::linked::{lane_theme, view_context};
use sw_linked_ui::names::times_words;
use sw_settings::XySamplesMax;
use ve_theme::menu::LinkButton;

/// Most pairs whose look is remembered for a picture without a view; the oldest goes.
const LOOKS_MAX: usize = 64;

/// How the XY views drew each pair last, the last drawn last.
#[derive(Default)]
struct Looks(Vec<(TrackPair, Look)>);

/// The views of `pair` draw it as `look`: a picture of the pair for an agent looks the same (AI-33).
pub(super) fn tell_look(ctx: &egui::Context, pair: TrackPair, look: Look) {
    Across::of(ctx).with(|Looks(all)| {
        if all.last() == Some(&(pair, look)) {
            return;
        }
        all.retain(|(of, _)| *of != pair);
        if all.len() >= LOOKS_MAX {
            all.remove(0);
        }
        all.push((pair, look));
    });
}

/// How a view of `pair` drew it last, in whichever runs; `None` where none did.
fn look_of(ctx: &egui::Context, pair: TrackPair) -> Option<Look> {
    let series = |pair: TrackPair| [pair.x, pair.y].map(|side| (side.track, side.channel));
    Across::of(ctx).with(|Looks(all)| {
        let same = all.iter().rev().find(|(of, _)| series(*of) == series(pair));
        same.map(|(_, look)| *look)
    })
}

impl XyWidget {
    /// Offers to export the view just drawn of `pair` in its menu (FILE-15), and shows the windows that ask for it.
    pub(super) fn export(&mut self, ctx: &egui::Context, (commands, captures): (&Commands, &Captures), pair: TrackPair) {
        let drawn = self.shown.as_ref().and_then(|shown| Some((&shown.view, &shown.response.as_ref()?.response)));
        if let Some((view, response)) = drawn {
            let reads = self.shown.as_ref().and_then(|shown| shown.reading.as_ref()?.done()).is_some();
            let off = match view.path() {
                None => Some("The view shows no path yet"),
                Some(_) if reads => Some("The view still reads its path: wait until it has all of it"),
                Some(_) => None,
            };
            let size = response.rect.size();
            if menu(response, off)
                && let Some(path) = Path::of(ctx, captures.clock(), (view, size))
            {
                let project = self.follow.owner(commands).map_or_else(|| commands.session_name(), |owner| owner.name);
                let request = request(ctx, (commands, captures), (pair, self.axes.no_data(pair), path.request(&project, size)));
                self.exports.open(request, Box::new(path));
            }
        }
        if let Some(api) = &self.api {
            self.exports.show(ctx, (api, &self.home));
        }
    }
}

/// What the view of `pair` offers to export: its `picture`, and the data of the one or two tracks.
fn request(
    ctx: &egui::Context,
    (commands, captures): (&Commands, &Captures),
    (pair, no_data, picture): (TrackPair, Option<&'static str>, PictureRequest),
) -> ExportRequest {
    let no_data = no_data.or_else(|| other_project(commands, captures));
    let mut tracks: Vec<TrackId> = vec![pair.x.track, pair.y.track];
    tracks.dedup();
    let selected = view_context(ctx, captures.clock().key()).get().1.selection.range();
    let selected = selected.filter(|span| !span.is_instant());
    ExportRequest {
        sources: tracks.into_iter().map(|track| source(commands, captures, track)).collect(),
        picture,
        first: First::Picture,
        spans: spans(ctx, captures, (selected, "The span selected on the timeline")),
        no_data: no_data.map(str::to_owned),
        film: other_project(commands, captures).map_or(Ok(FilmView::Xy(pair)), Err),
    }
}

/// The menu of the view drawn as `view`, which offers its export; whether that was clicked. `off` says why there is none.
fn menu(view: &egui::Response, off: Option<&str>) -> bool {
    let mut clicked = false;
    let about = "Writes a file: a picture of the view as it shows now, or the data of its series. Asks which, the format and where to.";
    view.context_menu(|ui| {
        if ui.add(LinkButton::new("Export…").tooltip(about).disabled_because(off)).clicked() {
            clicked = true;
            ui.close();
        }
    });
    clicked
}

/// The rest of a path that is read for a picture alone.
struct Rest {
    read: Reading,
    captures: Captures,
    samples_max: XySamplesMax,
}

/// An XY view as it stood when its picture was asked.
pub(crate) struct Path {
    clock: Clock,
    layer: XyLayer,
    /// The track both series are channels of; `None` of two tracks, and of a view that was on screen.
    track: Option<TrackId>,
    look: XyLook,
    cursor: Option<Tick>,
    /// Where the playhead stood when the picture was asked.
    stood: Option<Tick>,
    selection: Selection,
    /// The part shown, and the size it was shown at.
    part: Option<(XyTransform, egui::Vec2)>,
    /// What still reads the path, a step a pass; `None` once it is whole.
    reading: Option<Rest>,
    /// Why the path stops before its run does; `None` where it does not.
    limited: Option<String>,
    /// Why it does not read.
    failed: Option<String>,
    /// The view in the context it was last drawn in.
    built: Option<BuiltPath>,
}

/// The view of a [Path], in one context.
struct BuiltPath {
    ctx: egui::Context,
    /// What the view follows: the playhead moves there.
    own: ViewContext,
    view: XyView,
    lanes: Option<GpuLanes>,
}

impl Path {
    /// A copy of `view`, which `ctx` showed `size` large on `clock`; `None` before it has a path.
    fn of(ctx: &egui::Context, clock: &Clock, (view, size): (&XyView, egui::Vec2)) -> Option<Self> {
        let shared = view_context(ctx, clock.key()).get().1;
        Some(Self {
            clock: clock.clone(),
            layer: view.path()?.clone(),
            track: None,
            look: view.look(),
            cursor: shared.cursor,
            stood: shared.cursor,
            selection: shared.selection,
            part: view.transform().map(|part| (part, size)),
            reading: None,
            limited: None,
            failed: None,
            built: None,
        })
    }

    /// A view of `pair` in the session of `commands`, with the playhead `at`, for a picture without a view on screen: it
    /// looks as the last view of the pair did.
    ///
    /// # Errors
    ///
    /// In words, when the path cannot be read.
    pub(crate) fn alone(ctx: &egui::Context, commands: &Commands, (pair, at): (TrackPair, Option<Tick>)) -> Result<Self, String> {
        let captures = commands.captures();
        let samples_max = samples_max(ctx);
        let (read, layer) =
            Reading::begin((commands, &captures), &on_axes(&captures, pair, pair), (false, samples_max)).map_err(|e| e.to_string())?;
        let first = || {
            if commands.is_demo(commands.focused()) {
                Look::DEMO
            } else {
                Look::default()
            }
        };
        Ok(Self {
            clock: captures.clock().clone(),
            layer,
            track: (pair.x.track == pair.y.track).then_some(pair.x.track),
            look: look_of(ctx, pair).unwrap_or_else(first).into(),
            cursor: at,
            stood: at,
            selection: Selection::default(),
            part: None,
            limited: read.limit(),
            reading: Some(Rest { read, captures, samples_max }).filter(|rest| rest.read.done().is_some()),
            failed: None,
            built: None,
        })
    }

    /// The track both series are channels of; `None` of two tracks.
    pub(crate) fn track(&self) -> Option<TrackId> {
        self.track
    }

    /// The two series, the one across first.
    pub(crate) fn name(&self) -> &str {
        &self.layer.name
    }

    /// The time its path covers, as far as it is read; `None` before it has a point.
    fn covers(&self) -> Option<TickSpan> {
        let ticks = self.layer.path.ticks();
        ticks.first().zip(ticks.last()).and_then(|(from, to)| TickSpan::new(Tick(*from), Tick(*to)))
    }

    /// Moves the playhead: the next pass draws it there, with the light of that time.
    ///
    /// # Errors
    ///
    /// When the view does not take it.
    pub(crate) fn go_to(&mut self, at: Tick) -> Result<(), String> {
        self.cursor = Some(at);
        let Some(built) = &self.built else { return Ok(()) };
        built.own.update(|shared| shared.cursor = Some(at)).map(drop).map_err(|e| e.to_string())
    }

    /// Reads the next step of the path for a film whose playhead goes up to `end`; whether it is whole.
    ///
    /// # Errors
    ///
    /// In words, when it cannot be read, or the run has more samples than a view draws and they stop before `end`.
    pub(crate) fn read_for_film(&mut self, end: Tick) -> Result<bool, String> {
        let is_whole = self.read_on();
        if let Some(why) = &self.failed {
            return Err(why.clone());
        }
        match &self.limited {
            Some(why) if is_whole && self.covers().is_none_or(|covered| covered.end() < end) => Err(why.clone()),
            _ => Ok(is_whole),
        }
    }

    /// What the window asks about, the view being of the project `name` and `points` large on screen.
    fn request(&self, name: &str, points: egui::Vec2) -> PictureRequest {
        let mut facts = vec![fact("Project", name), fact("Series", self.layer.name.as_str())];
        let span = self.covers();
        if let Some(span) = span {
            facts.push(fact("Session time", times_words(span)));
        }
        PictureRequest {
            views: vec![PictureView {
                label: "This view",
                about: "The path as the view shows it now",
                title: format!("{} XY", self.layer.name),
                facts,
                points,
                no_span: Some("The picture is of the path shown: select another span on the timeline to draw that one"),
                extent: span.map(range),
            }],
        }
    }

    /// Reads the next step of the path; whether it is whole.
    fn read_on(&mut self) -> bool {
        let Some(rest) = &mut self.reading else { return true };
        let path = Arc::make_mut(&mut self.layer.path);
        if let Err(why) = rest.read.read_on(&rest.captures, path, (false, rest.samples_max)) {
            self.failed = Some(why.to_string());
            return false;
        }
        if rest.read.done().is_none() {
            self.limited = rest.read.limit();
            self.reading = None;
        }
        self.reading.is_none()
    }

    /// The view for `ctx` in a view context of its own, the part shown scaled to `size`; `None` where its marks are not
    /// taken.
    fn build(&self, ctx: &egui::Context, size: egui::Vec2, state: &RenderState) -> Option<BuiltPath> {
        let own = ViewContext::new(self.clock.key());
        let marks = Shared {
            cursor: self.cursor,
            selection: self.selection.clone(),
            ..Shared::default()
        };
        own.update(|shared| *shared = marks).ok()?;
        let mut view = XyView::new(&own, &self.clock);
        view.set_controls(false);
        view.set_look(self.look);
        view.set_path(Some(self.layer.clone()));
        let part = self.part.and_then(|(part, was)| {
            let by = (size.x / was.x).min(size.y / was.y);
            XyTransform::new(part.center(), part.px_per_unit() * f64::from(by), part.y_axis())
        });
        if let Some(part) = part {
            view.set_transform(part);
        }
        Some(BuiltPath { ctx: ctx.clone(), own, view, lanes: gpu(ctx, state) })
    }
}

impl DrawsPicture for Path {
    fn begin(&mut self, of: PictureOf) -> Result<(), String> {
        self.cursor = of.at.map_or(self.stood, |at| Some(Tick(at.raw())));
        self.built = None;
        Ok(())
    }

    fn failed(&self) -> Option<String> {
        self.failed.clone()
    }

    fn draw(&mut self, ui: &mut egui::Ui, state: &RenderState) -> Readiness {
        if !theme::install_fonts(ui.ctx()) {
            return Readiness::Waiting;
        }
        if !self.read_on() {
            return Readiness::Waiting;
        }
        let rect = ui.available_rect_before_wrap();
        if self.built.as_ref().is_none_or(|built| built.ctx != *ui.ctx()) {
            self.built = self.build(ui.ctx(), rect.size(), state);
        }
        let Some(BuiltPath { view, lanes, .. }) = &mut self.built else {
            return Readiness::Waiting;
        };
        let beams = lanes.as_mut().map(|lanes| lanes as &mut dyn BeamProvider);
        let theme = lane_theme(ui);
        view.show(ui, rect, (&theme, beams), None);
        // a long path is drawn over several passes
        if view.cost().unfinished > 0 {
            Readiness::Waiting
        } else {
            Readiness::Ready
        }
    }
}
