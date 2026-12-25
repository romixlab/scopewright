//! The XY view as a picture (TL-61): its menu's entry, and the window that asks for it.

use super::XyWidget;
use crate::linked::{lane_theme, view_context};
use crate::names::times_words;
use crate::pictures::{Drawing, fact, menu};
use eventfull_gpu::GpuLanes;
use eventfull_time::Clock;
use eventfull_timeline::phosphor::BeamProvider;
use eventfull_timeline::theme;
use eventfull_timeline::xy::{XyLayer, XyView};
use eventfull_view::xy::{XyLook, XyTransform};
use eventfull_view::{Selection, Shared, ViewContext};
use sw_capture::{Captures, Tick, TickSpan};
use sw_commands::Commands;
use sw_export_ui::{PictureRequest, Readiness};

impl XyWidget {
    /// Offers the picture of the view just drawn in its menu (TL-61), and shows the window that asks for it.
    pub(super) fn picture(&mut self, ctx: &egui::Context, (commands, captures): (&Commands, &Captures)) {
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
                self.pictures.open(path.request(&project, size), Box::new(path));
            }
        }
        self.pictures.show(ctx);
    }
}

/// An XY view as it stood when its picture was asked.
struct Path {
    clock: Clock,
    layer: XyLayer,
    look: XyLook,
    cursor: Option<Tick>,
    selection: Selection,
    /// The part shown, and the size it was shown at.
    part: Option<(XyTransform, egui::Vec2)>,
    /// The view in the context it was last drawn in.
    built: Option<(egui::Context, XyView, Option<GpuLanes>)>,
}

impl Path {
    /// A copy of `view`, which `ctx` showed `size` large on `clock`; `None` before it has a path.
    fn of(ctx: &egui::Context, clock: &Clock, (view, size): (&XyView, egui::Vec2)) -> Option<Self> {
        let shared = view_context(ctx, clock.key()).get().1;
        Some(Self {
            clock: clock.clone(),
            layer: view.path()?.clone(),
            look: view.look(),
            cursor: shared.cursor,
            selection: shared.selection,
            part: view.transform().map(|part| (part, size)),
            built: None,
        })
    }

    /// What the window asks about, the view being of the project `name` and `points` large on screen.
    fn request(&self, name: &str, points: egui::Vec2) -> PictureRequest {
        let mut facts = vec![fact("Project", name), fact("Series", self.layer.name.as_str())];
        let ticks = self.layer.path.ticks();
        let span = ticks.first().zip(ticks.last()).and_then(|(from, to)| TickSpan::new(Tick(*from), Tick(*to)));
        if let Some(span) = span {
            facts.push(fact("Session time", times_words(span)));
        }
        PictureRequest { title: format!("{} XY", self.layer.name), facts, points }
    }

    /// The view in a context of its own, the part shown scaled to `size`; `None` where its marks are not taken.
    fn build(&self, size: egui::Vec2) -> Option<XyView> {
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
        Some(view)
    }
}

impl Drawing for Path {
    fn draw(&mut self, ui: &mut egui::Ui, gpu: &dyn Fn() -> Option<GpuLanes>) -> Readiness {
        if !theme::install_fonts(ui.ctx()) {
            return Readiness::Waiting;
        }
        let rect = ui.available_rect_before_wrap();
        if self.built.as_ref().is_none_or(|(ctx, ..)| ctx != ui.ctx()) {
            self.built = self.build(rect.size()).map(|view| (ui.ctx().clone(), view, gpu()));
        }
        let Some((_, view, lanes)) = &mut self.built else {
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
