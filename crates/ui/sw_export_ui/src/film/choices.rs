//! What the export window asks of a video: its size, its rate, its speed, how the view follows, its sound and the frame
//! the preview shows.

use super::plan::{Moment, Plan, SPEEDS, speed_of, speed_words, times_of};
use super::{Asked, FilmPart, Heard, RATES, SCALE};
use crate::picture::sides_ui;
use crate::saving::Last;
use egui::{ComboBox, Ui};
use sw_api::sw_picture_api::video::{RENDER_SCALE_MAX, SPEED_MAX, Speed};
use sw_api_types::TrackId;
use sw_api_types::ww_si::{Nanos, Percent};
use ve_theme::props::{PropertyRow, ScalarField, Segmented, hint};
use ve_theme::{Tip, Tokens};

/// Width of a number's field, in points.
const NUMBER_WIDTH: f32 = 120.0;
/// Width of a list that opens, in points.
const LIST_WIDTH: f32 = 160.0;
/// Decimals of a speed typed: down to a thousandth.
const SPEED_DECIMALS: usize = 3;
/// Decimals of a length of time in seconds: to the microsecond.
const TIME_DECIMALS: usize = 6;
/// Half of the last decimal of a length shown: a field left as it was shown changed nothing.
const SAME: f64 = 5e-7;
/// The shortest time a view that follows shows, in seconds: the last decimal of its field.
const SHOWN_MIN: f64 = 1e-6;
/// The longest time a view that follows shows, in seconds: a day.
const SHOWN_MAX: f64 = 86_400.0;
/// Nanoseconds in a second.
const PER_S: f64 = 1e9;
/// Why a video has no sound at another speed.
const ONLY_AS_RECORDED: &str = "A video has a sound only at the speed of the recording";

impl FilmPart {
    /// What is asked of the video, one frame of it small, and how long it gets.
    pub(crate) fn choices(&mut self, ui: &mut Ui, asked: &Asked<'_>) {
        let space = Tokens::of_ui(ui).space;
        sides_ui(ui, &mut self.points, "sw_export_ui.film.size");
        self.scale_ui(ui);
        self.rate_ui(ui, asked);
        self.speed_ui(ui);
        if let Some(lanes) = asked.lanes() {
            self.beside_ui(ui, (lanes, self.beside(asked)));
        }
        if self.has_lane(asked) {
            self.follows_ui(ui, asked);
        }
        self.sound_ui(ui, asked);
        ui.add_space(space.s);
        hint(ui, "The file goes to the folder videos, named after the view and the time.");
        let Ok(plan) = self.plan(asked) else { return };
        self.preview_ui(ui, &plan);
    }

    fn scale_ui(&mut self, ui: &mut Ui) {
        let mut percent = self.how.scale.get();
        PropertyRow::new("Scale").tooltip("How fine the pixels are").inline().show(ui, |ui| {
            let scale = ScalarField::new(&mut percent).unit("%").decimals(0).speed(1.0);
            let scale = scale.range(1.0..=f64::from(RENDER_SCALE_MAX.get())).width(NUMBER_WIDTH);
            ui.add(
                scale
                    .tooltip("Pixels per point: at 100 % one, at 200 % two each way")
                    .id_salt("sw_export_ui.film.scale"),
            );
        });
        if percent != self.how.scale.get() {
            self.how.scale = Percent::new(percent);
            Last::Format(SCALE).keep(ui.ctx(), percent.to_string());
        }
    }

    fn rate_ui(&mut self, ui: &mut Ui, asked: &Asked<'_>) {
        let before = self.how.rate;
        PropertyRow::new("Frames a second")
            .tooltip("How smoothly the playhead moves; more frames take longer to draw")
            .inline()
            .show(ui, |ui| {
                let choice = Segmented::new(&mut self.how.rate).id_salt("sw_export_ui.film.rate");
                let choice = RATES.into_iter().fold(choice, |choice, rate| {
                    let about = format!("{} frames in each second of the video", rate.get());
                    choice.item(rate, rate.get().to_string(), about)
                });
                choice.show(ui);
            });
        if self.how.rate != before {
            Last::Format(asked.rate_sort()).keep(ui.ctx(), self.how.rate.get().to_string());
        }
    }

    /// The speed: one of a list, or typed.
    fn speed_ui(&mut self, ui: &mut Ui) {
        let about = "How fast time runs in the video: at 1× as it was recorded, at 1/10× ten times slower";
        PropertyRow::new("Speed").tooltip(about).inline().show(ui, |ui| {
            let mut times = times_of(self.how.speed);
            let field = ScalarField::new(&mut times).unit("×").decimals(SPEED_DECIMALS).speed(0.01);
            let field = field.range(1.0 / f64::from(SPEED_MAX)..=f64::from(SPEED_MAX)).width(NUMBER_WIDTH);
            let typed = ui.add(field.tooltip("Times as fast as recorded").id_salt("sw_export_ui.film.times"));
            if typed.changed() {
                self.how.speed = speed_of(times);
            }
            let list = ComboBox::from_id_salt("sw_export_ui.film.speed").width(LIST_WIDTH);
            let list = list.selected_text(speed_words(self.how.speed)).show_ui(ui, |ui| {
                for speed in SPEEDS {
                    let option = ui.selectable_label(self.how.speed == speed, speed_words(speed));
                    if option.clicked() {
                        self.how.speed = speed;
                    }
                    Tip::new(speed_words(speed)).text(speed_about(speed)).show(option);
                }
            });
            Tip::new("Speed").text("Opens the list of speeds").show(list.response);
        });
    }

    /// The lane drawn below a robot, one of `lanes`: `chosen` now.
    fn beside_ui(&mut self, ui: &mut Ui, (lanes, chosen): (&[(TrackId, String)], Option<TrackId>)) {
        const NONE: &str = "None";
        PropertyRow::new("Lane below").tooltip("The lane drawn below the robot").inline().show(ui, |ui| {
            let name = lanes.iter().find(|(track, _)| Some(*track) == chosen).map_or(NONE, |(_, name)| name.as_str());
            let list = ComboBox::from_id_salt("sw_export_ui.film.beside").width(LIST_WIDTH);
            let list = list.selected_text(name).show_ui(ui, |ui| {
                let all = lanes
                    .iter()
                    .map(|(track, name)| (Some(*track), name.as_str(), "Its playhead stands at the time of the pose"));
                for (track, name, about) in [(None, NONE, "The robot alone fills the video")].into_iter().chain(all) {
                    let option = ui.selectable_label(chosen == track, name);
                    if option.clicked() {
                        self.beside = Some(track);
                    }
                    Tip::new(name).text(about).show(option);
                }
            });
            Tip::new("Lane below").text("Opens the list of the lanes of the project").show(list.response);
        });
    }

    /// Whether the view of a lane stands still or moves along, and how much it shows then.
    fn follows_ui(&mut self, ui: &mut Ui, asked: &Asked<'_>) {
        let before = (self.follows, self.shown);
        PropertyRow::new("View").tooltip("What moves in the video").inline().show(ui, |ui| {
            Segmented::new(&mut self.follows)
                .id_salt("sw_export_ui.film.follows")
                .item(false, "The whole span, the playhead moves", "The lane stands still and shows all of the span")
                .item(
                    true,
                    "The view follows the playhead",
                    "The lane shows a part of the span and moves along, the playhead in its middle",
                )
                .show(ui);
        });
        if let (true, Ok(span)) = (self.follows, &asked.span) {
            let shown = self.shown_of(*span).get() as f64 / PER_S;
            let mut typed = shown;
            PropertyRow::new("Shown at once").tooltip("How much time the view shows").inline().show(ui, |ui| {
                let field = ScalarField::new(&mut typed).unit("s").decimals(TIME_DECIMALS).speed(0.01);
                let field = field.range(SHOWN_MIN..=SHOWN_MAX).width(NUMBER_WIDTH);
                ui.add(field.tooltip("The time from the left edge to the right one").id_salt("sw_export_ui.film.shown"));
            });
            if (typed - shown).abs() > SAME {
                self.shown = Some(Nanos::new(((typed * PER_S).round() as u64).max(1)));
            }
        }
        if (self.follows, self.shown) != before {
            self.keep_follows(ui.ctx());
        }
    }

    /// What is heard: at another speed than the recording's nothing, and what was chosen comes back with that speed.
    fn sound_ui(&mut self, ui: &mut Ui, asked: &Asked<'_>) {
        let other_speed = (self.how.speed != Speed::RECORDED).then_some(ONLY_AS_RECORDED);
        let chosen = self.heard(asked);
        let mut heard = if other_speed.is_some() { Heard::Nothing } else { chosen };
        let not_own = if asked.across().is_some() {
            "The view shows two lanes: choose one of them as another lane's"
        } else if asked.is_xy() || asked.lanes().is_some() {
            "The view shows no sound"
        } else {
            "This lane is no sound"
        };
        let own_off = other_speed.or((!asked.is_sound()).then_some(not_own));
        let other_off = other_speed.or(asked.sounds().is_empty().then_some("The project has no other lane that is a sound"));
        PropertyRow::new("Sound").tooltip("What is heard in the video").inline().show(ui, |ui| {
            Segmented::new(&mut heard)
                .id_salt("sw_export_ui.film.sound")
                .item_if(Heard::Own, "Its own", "The sound of what the video shows", own_off)
                .item_if(Heard::Other, "Another lane's", "The sound of the lane chosen below, over the same time", other_off)
                .item(Heard::Nothing, "None", "A video without a sound")
                .show(ui);
        });
        if let Some(why) = other_speed {
            hint(ui, why);
            return;
        }
        if heard != chosen {
            self.heard = Some(heard);
        }
        if heard == Heard::Other {
            self.other_ui(ui, asked);
        }
    }

    /// The lane that is heard in place of the one shown.
    fn other_ui(&mut self, ui: &mut Ui, asked: &Asked<'_>) {
        let sounds = asked.sounds();
        self.other = self.other.or_else(|| sounds.first().map(|(track, _)| *track));
        PropertyRow::new("Heard").tooltip("The lane whose sound is heard").inline().show(ui, |ui| {
            let name = sounds.iter().find(|(track, _)| Some(*track) == self.other).map_or("", |(_, name)| *name);
            let list = ComboBox::from_id_salt("sw_export_ui.film.heard").width(LIST_WIDTH);
            let list = list.selected_text(name).show_ui(ui, |ui| {
                for (track, name) in &sounds {
                    let option = ui.selectable_label(self.other == Some(*track), *name);
                    if option.clicked() {
                        self.other = Some(*track);
                    }
                    Tip::new(*name).text("The sound of this lane").show(option);
                }
            });
            Tip::new("Heard").text("Opens the list of the lanes that are a sound").show(list.response);
        });
    }

    /// One frame of the video small, which one, and how long the video of `plan` gets.
    fn preview_ui(&mut self, ui: &mut Ui, plan: &Plan) {
        PropertyRow::new("Preview").tooltip("The frame shown below").inline().show(ui, |ui| {
            Segmented::new(&mut self.moment)
                .id_salt("sw_export_ui.film.moment")
                .item(Moment::First, "First", "The first frame of the video")
                .item(Moment::Middle, "Middle", "The frame in the middle of the video")
                .item(Moment::Last, "Last", "The last frame of the video")
                .show(ui);
        });
        // a video that cannot be made has no preview: the line at the buttons says why
        if plan.fault().is_none() && !self.is_undrawable {
            self.thumb.ui(ui, "video");
        }
        hint(ui, plan.words());
    }
}

/// What `speed` does.
fn speed_about(speed: Speed) -> String {
    match speed {
        Speed { times: 1, over: 1 } => "As fast as it was recorded".to_owned(),
        Speed { times, over: 1 } => format!("{times} times faster than recorded"),
        Speed { over, .. } => format!("{over} times slower than recorded"),
    }
}
