//! A sound file dragged over a sound lane (FILE-4): the lane shows where a drop places it. Its body places the file
//! on that track at the time under the pointer; three zones at the lane's end place it right after the track's end,
//! at the time the file says it was made, or on a track of its own. Each zone says in its tooltip what a drop there
//! does; the file time names what says so, and one taken from the file's modified time says it may be wrong.
//!
//! Nothing pops up over the work: the zones show only while a file is dragged over the lane. The app reads the zone
//! under a drop with [`onto_at`] and sends the command it stands for.

use egui::{Pos2, Rect};
use eventfull_timeline::active::TimelineId;
use sw_api_types::{SessionTime, TrackRef};

/// Where on a sound lane a file is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// The lane's body: on the track, from the time under the pointer.
    At,
    /// On the track, right after its end.
    Append,
    /// On the track, at the time the file says it was made.
    FileTime,
    /// On a track of its own.
    NewTrack,
}

impl Zone {
    /// The words a zone shows: its name for a test to find, too.
    pub const fn label(self) -> &'static str {
        match self {
            Self::At => "At drop time",
            Self::Append => "Append",
            Self::FileTime => "At file time",
            Self::NewTrack => "New track",
        }
    }
}

/// What a drop at a point places: the sound track under it, its zone, and the time under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Onto {
    /// The track the lane shows.
    pub track: TrackRef,
    /// The zone under the pointer.
    pub zone: Zone,
    /// The session time under the pointer.
    pub at: SessionTime,
}

/// The zones of the lane a file hovered at the last frame, kept in egui's memory for [`onto_at`].
#[derive(Clone, Copy)]
struct Shown {
    /// The timeline that shows the lane.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "the browser takes no dropped paths: no lane is shown")
    )]
    timeline: TimelineId,
    /// The track the lane shows.
    track: TrackRef,
    /// The lane's body.
    body: Rect,
    /// The zones at the lane's end, inside its body.
    ends: [(Zone, Rect); 3],
    /// Whether time runs down the lane, not across it.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "the browser takes no dropped paths: no lane is shown")
    )]
    down: bool,
}

impl Shown {
    /// Where the zones at the lane's end start along time, in points.
    #[cfg(not(target_arch = "wasm32"))]
    fn ends_start(&self) -> f32 {
        let starts = self.ends.iter().map(|(_, rect)| if self.down { rect.top() } else { rect.left() });
        starts.fold(f32::INFINITY, f32::min)
    }

    /// The zone at `pos`, inside the body.
    fn zone(&self, pos: Pos2) -> Option<Zone> {
        if !self.body.contains(pos) {
            return None;
        }
        Some(self.ends.iter().find(|(_, rect)| rect.contains(pos)).map_or(Zone::At, |(zone, _)| *zone))
    }
}

/// Where the zones are kept for the app, in egui's memory: the file is dropped on the window that shows them.
fn shown_id() -> egui::Id {
    egui::Id::unique("sw_timeline_ui::onto")
}

/// What a file dropped at `pos` places, by the zones the timeline showed while it was dragged; `None` when it was
/// dragged over no sound lane, or `pos` lies outside it.
pub fn onto_at(ctx: &egui::Context, pos: Pos2) -> Option<Onto> {
    let shown = ctx.data(|data| data.get_temp::<Shown>(shown_id()))?;
    let zone = shown.zone(pos)?;
    let at = crate::hints::time_at(ctx, pos)?;
    Some(Onto { track: shown.track, zone, at })
}

/// Where the zones lie on `body`, the lane of `track` whose time runs as `orientation` says: the three at its end in
/// one column where the lane is wide enough across for them, else side by side along it.
#[cfg(not(target_arch = "wasm32"))]
fn layout((timeline, track): (TimelineId, TrackRef), body: Rect, orientation: eventfull_view::Orientation) -> Shown {
    const ENDS: [Zone; 3] = [Zone::Append, Zone::FileTime, Zone::NewTrack];
    // In points along time and across it, from the body's end and its top or left edge.
    let (along, across) = match orientation {
        eventfull_view::Orientation::Horizontal => (body.width(), body.height()),
        eventfull_view::Orientation::Vertical => (body.height(), body.width()),
    };
    let stacked = across >= 3.0 * ZONE_ACROSS_MIN;
    let size = if stacked {
        egui::vec2((along / 3.0).min(END_WIDTH), across / 3.0)
    } else {
        egui::vec2((along / 4.0).min(END_WIDTH), across)
    };
    let mut ends = [(Zone::Append, Rect::NOTHING); 3];
    for (k, (slot, zone)) in ends.iter_mut().zip(ENDS).enumerate() {
        let k = k as f32;
        // The zone's start from the body's end, and from its edge across.
        let (back, side) = if stacked { (size.x, k * size.y) } else { ((3.0 - k) * size.x, 0.0) };
        let rect = match orientation {
            eventfull_view::Orientation::Horizontal => Rect::from_min_size(egui::pos2(body.right() - back, body.top() + side), size),
            eventfull_view::Orientation::Vertical => {
                Rect::from_min_size(egui::pos2(body.left() + side, body.bottom() - back), egui::vec2(size.y, size.x))
            }
        };
        *slot = (zone, rect);
    }
    let down = matches!(orientation, eventfull_view::Orientation::Vertical);
    Shown { timeline, track, body, ends, down }
}

/// The widest a zone at the lane's end is along time, in points.
#[cfg(not(target_arch = "wasm32"))]
const END_WIDTH: f32 = 112.0;
/// The least a zone is across time to stack in a column, in points: two lines of small text.
#[cfg(not(target_arch = "wasm32"))]
const ZONE_ACROSS_MIN: f32 = 36.0;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use hover::Hover;

#[cfg(not(target_arch = "wasm32"))]
mod hover {
    use super::{Shown, Zone, layout, shown_id};
    use crate::notes::source;
    use egui::{Pos2, Rect, Ui};
    use eventfull_timeline::widget::Timeline;
    use eventfull_view::Orientation;
    use std::path::PathBuf;
    use sw_api::Caller;
    use sw_api::sw_session_api::{FilePathOwned, FileTime, FileTimeSource, PROJECT_PATH_MAX};
    use sw_api_types::{SessionTime, TrackRef};
    use sw_capture::eventfull_store::Store;
    use sw_panels::{Api, Started, clock};
    use ve_theme::Tokens;
    use ww_api::prelude::MaxLen;

    /// What `session.tapes.file_time` answered for a file: `None` when it holds no date.
    type Read = Result<Option<FileTime>, String>;

    /// The zones over the lane a file hovers, and the time the first file hovered says it was made.
    #[derive(Default)]
    pub(crate) struct Hover {
        /// The reads of a file's time on their way.
        calls: Started<(PathBuf, Read)>,
        /// The file asked about last, and its answer once it came.
        known: Option<(PathBuf, Option<Read>)>,
    }

    impl Hover {
        /// Shows the zones over the sound lane under the pointer of `timeline` over `store`, whose time runs as
        /// `orientation` says, while a file is dragged there; asks `api` the time the file says it was made. Keeps
        /// the zones for [`super::onto_at`] at the frame a file is dropped, and forgets them once nothing hovers.
        pub(crate) fn frame(&mut self, ui: &mut Ui, api: Option<&Api>, (timeline, store, orientation): (&Timeline, &Store, Orientation)) {
            for done in self.calls.poll() {
                match done {
                    Ok((file, read)) => {
                        if let Some((known, answer)) = &mut self.known
                            && *known == file
                        {
                            *answer = Some(read);
                        }
                    }
                    // A read that failed this way names no file: it can only be the one asked about last.
                    Err(failure) => {
                        if let Some((_, answer @ None)) = &mut self.known {
                            *answer = Some(Err(failure.to_string()));
                        }
                    }
                }
            }
            if !self.calls.is_empty() {
                ui.ctx().request_repaint();
            }
            let (hovered, count, dropped) = ui.ctx().input(|input| {
                let first = input.raw.hovered_files.first().and_then(|file| file.path.clone());
                (first, input.raw.hovered_files.len(), !input.raw.dropped_files.is_empty())
            });
            // The drop reads the zones of the frame before: it comes with nothing hovered.
            if dropped {
                return;
            }
            let pos = ui.ctx().input(|input| input.pointer.hover_pos());
            let lane = pos.and_then(|pos| lane_under(timeline, store, pos).map(|(track, body)| (track, body, pos)));
            let (Some(file), Some((track, body, pos))) = (hovered, lane) else {
                // the lane hovered may be another timeline's
                ui.ctx().data_mut(|data| {
                    if data.get_temp::<Shown>(shown_id()).is_some_and(|shown| shown.timeline == timeline.id()) {
                        data.remove::<Shown>(shown_id());
                    }
                });
                return;
            };
            self.ask(api, &file);
            let shown = layout((timeline.id(), track), body, orientation);
            let at = crate::hints::time_at(ui.ctx(), pos);
            let named = if count > 1 {
                format!("the {count} files")
            } else {
                file_name(&file)
            };
            let time = self.known.as_ref().and_then(|(_, read)| read.clone());
            draw(ui, &shown, (pos, at), (&named, time.as_ref()));
            ui.ctx().data_mut(|data| data.insert_temp(shown_id(), shown));
        }

        /// Asks `api` when `file` was made, unless it was asked already.
        fn ask(&mut self, api: Option<&Api>, file: &std::path::Path) {
            if self.known.as_ref().is_some_and(|(known, _)| known == file) {
                return;
            }
            let Some(api) = api else { return };
            let path = file.to_path_buf();
            self.known = Some((path.clone(), None));
            let call = |caller: Caller| async move {
                let read = file_time(&caller, &path).await;
                Ok((path, read))
            };
            if self.calls.start(|| sw_panels::spawn(api, "session.tapes.file_time", call)).is_err() {
                let file = file.to_path_buf();
                self.known = Some((file, Some(Err("too many reads of a file's time wait".to_owned()))));
            }
        }
    }

    /// `session.tapes.file_time` of `file`.
    async fn file_time(api: &Caller, file: &std::path::Path) -> Read {
        let text = file.to_str().ok_or_else(|| "its path is not text".to_owned())?;
        let path = MaxLen::<String, PROJECT_PATH_MAX>::new(text.to_owned())
            .map_err(|e| format!("a path is at most {PROJECT_PATH_MAX} bytes: {e}"))?;
        api.session().tapes().file_time(&api.cx(), FilePathOwned(path)).await.map_err(|e| e.to_string())
    }

    /// The sound track whose lane body holds `pos`, and the body.
    fn lane_under(timeline: &Timeline, store: &Store, pos: Pos2) -> Option<(TrackRef, Rect)> {
        let groups = timeline.lanes().groups.iter();
        let entries = groups.flat_map(|group| group.pinned.iter().chain(&group.entries));
        let lanes = entries.filter_map(|entry| match entry {
            // A lane of a project kept apart, or pinned to one run, is no track a file joins.
            eventfull_view::lanes::Entry::Track { track, .. } if track.project.is_none() && track.run.is_none() => Some(track.track),
            _ => None,
        });
        let (track, body) = lanes
            .filter_map(|track| Some((track, timeline.lane_rect(track)?)))
            .find(|(_, body)| body.contains(pos))?;
        Some((sw_jobs::spectrogram::sound_of(store, track)?, body))
    }

    /// Draws `shown` with the pointer at `pos`, over time `at`, for `named` whose time is `time`.
    fn draw(ui: &mut Ui, shown: &Shown, (pos, at): (Pos2, Option<SessionTime>), (named, time): (&str, Option<&Read>)) {
        let tokens = Tokens::of_ui(ui);
        let c = &tokens.colors;
        let under = shown.zone(pos);
        let painter = ui.painter().clone();
        let font = egui::TextStyle::Small.resolve(ui.style());
        let radius = egui::CornerRadius::same(tokens.radius.m);
        painter.rect(
            shown.body,
            radius,
            c.accent.gamma_multiply(0.12),
            (tokens.stroke.thin, c.accent),
            egui::StrokeKind::Inside,
        );
        let at_text = at.map_or_else(|| "the time under the pointer".to_owned(), clock::text);
        let body = ui.interact(shown.body, ui.scope_id().with("onto.body"), egui::Sense::hover());
        body.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Unknown, true, Zone::At.label()));
        if under == Some(Zone::At) {
            let stroke = (tokens.stroke.medium, c.accent);
            let text = format!("{} · {at_text}", Zone::At.label());
            let galley = painter.layout_no_wrap(text, font.clone(), c.text);
            let gap = tokens.space.s;
            let place = if shown.down {
                painter.hline(shown.body.x_range(), pos.y, stroke);
                // Above the line where the zones at the end leave no room under it.
                let room = shown.ends_start() - pos.y;
                let y = if room > galley.size().y + gap {
                    pos.y + gap
                } else {
                    pos.y - gap - galley.size().y
                };
                egui::pos2(shown.body.left() + tokens.space.xs, y)
            } else {
                painter.vline(pos.x, shown.body.y_range(), stroke);
                // Left of the line where the zones at the end leave no room right of it.
                let room = shown.ends_start() - pos.x;
                let x = if room > galley.size().x + gap {
                    pos.x + gap
                } else {
                    pos.x - gap - galley.size().x
                };
                egui::pos2(x, shown.body.top() + tokens.space.xs)
            };
            painter.galley(place, galley, c.text);
            ve_theme::Tip::new(Zone::At.label()).text(tooltip(Zone::At, named, (time, &at_text))).show(body);
        }
        for (zone, rect) in shown.ends {
            let hovered = under == Some(zone);
            let fill = if hovered { c.accent } else { c.surface_raised };
            painter.rect(rect.shrink(1.0), radius, fill, (tokens.stroke.thin, c.line_strong), egui::StrokeKind::Inside);
            let ink = tokens.on(fill);
            let detail = (zone == Zone::FileTime).then(|| time_detail(time));
            let text = detail
                .as_ref()
                .map_or_else(|| zone.label().to_owned(), |detail| format!("{}\n{detail}", zone.label()));
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, font.clone(), ink);
            let response = ui.interact(rect, ui.scope_id().with(("onto", zone.label())), egui::Sense::hover());
            response.widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(egui::Role::Button, true, zone.label());
                // The file's time, for a screen reader and a test.
                info.current_text_value.clone_from(&detail);
                info
            });
            ve_theme::Tip::new(zone.label()).text(tooltip(zone, named, (time, &at_text))).show(response);
        }
    }

    /// The name of `file` for a zone's words.
    fn file_name(file: &std::path::Path) -> String {
        file.file_name()
            .map_or_else(|| file.display().to_string(), |name| name.to_string_lossy().into_owned())
    }

    /// The second line of the file time's zone: the time and its source, or why there is none yet.
    fn time_detail(time: Option<&Read>) -> String {
        match time {
            None => "reading…".to_owned(),
            Some(Ok(Some(time))) if time.source == FileTimeSource::Modified => format!("{}, may be wrong", clock::text(time.at)),
            Some(Ok(Some(time))) => clock::text(time.at),
            Some(Ok(None)) => "no date".to_owned(),
            Some(Err(_)) => "unknown".to_owned(),
        }
    }

    /// What a drop on `zone` does with `named`, whose time is `time`, the pointer over `at`.
    fn tooltip(zone: Zone, named: &str, (time, at): (Option<&Read>, &str)) -> String {
        match zone {
            Zone::At => format!("Place {named} on this track from {at}: the files already on it show around it"),
            Zone::Append => format!("Place {named} on this track right after its end: after the last file on it"),
            Zone::FileTime => match time {
                None => format!("Place {named} on this track at the time it says it was made: its time is being read"),
                Some(Ok(None)) => format!(
                    "{named} holds no date: its header has none, and its modified time is the zero of an unset clock. \
                     A drop here is refused."
                ),
                Some(Ok(Some(time))) => {
                    let (source, doubt) = source(time.source);
                    format!("Place {named} on this track at {}, the time {source} says.{doubt}", clock::text(time.at))
                }
                Some(Err(error)) => format!("{named} says no time it was made: {error}. A drop here is refused."),
            },
            Zone::NewTrack => format!("Open {named} as a track of its own, from the time its header says, else now"),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{source, time_detail};
        use sw_api::sw_session_api::{FileTime, FileTimeSource};
        use sw_api_types::SessionTime;
        use sw_api_types::ww_si::Nanos;

        #[test]
        fn a_modified_time_says_it_may_be_wrong_a_header_does_not() {
            let at = SessionTime::new(Nanos::new(1_500_000_000));
            let modified = FileTime { at, source: FileTimeSource::Modified };
            let bext = FileTime { at, source: FileTimeSource::Bext };
            assert_eq!(time_detail(Some(&Ok(Some(modified)))), "00:00:01.500, may be wrong");
            assert_eq!(time_detail(Some(&Ok(Some(bext)))), "00:00:01.500");
            assert_eq!(time_detail(Some(&Ok(None))), "no date", "a file that holds no date");
            let before = FileTime {
                at: SessionTime::new(Nanos::new(-77_410_943_000_000)),
                source: FileTimeSource::Bext,
            };
            assert_eq!(time_detail(Some(&Ok(Some(before)))), "-21:30:10.943", "a day before the session's start");
            assert!(source(FileTimeSource::Modified).1.contains("may be wrong"));
            assert_eq!(source(FileTimeSource::Bext).1, "");
        }
    }
}
