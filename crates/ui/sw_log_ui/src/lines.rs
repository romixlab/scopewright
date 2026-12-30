//! The lines of a log, drawn: time, a bar for trouble, the words (LOG-1).

use egui::{Align, Color32, Label, Layout, RichText, ScrollArea, Sense, TextStyle, Ui, vec2};
use sw_log::lines::{Level, Line, What};
use ve_theme::{Tip, Tokens, UiExt as _};

/// The room of a line's time.
const TIME: f32 = 64.0;
/// The bar before a line in trouble.
const BAR: f32 = 3.0;
/// The most lines in sight; the older ones are a scroll away.
const IN_SIGHT: f32 = 12.0;

/// Which messages are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Show {
    /// Every line.
    #[default]
    All,
    /// Warnings and errors.
    Warnings,
    /// Only errors.
    Errors,
}

impl Show {
    /// Every choice with its name and what it means, in the order they stand.
    pub const ALL: [(Self, &'static str, &'static str); 3] = [
        (Self::All, "all", "Every line."),
        (Self::Warnings, "warnings", "Warnings and errors."),
        (Self::Errors, "errors", "Only errors."),
    ];

    /// The least level it lets through.
    fn least(self) -> Option<Level> {
        match self {
            Self::All => None,
            Self::Warnings => Some(Level::Warn),
            Self::Errors => Some(Level::Error),
        }
    }
}

/// Draws those of `lines` that `show` lets through, the newest in sight; greyed when the device is not `is_live`.
pub fn draw(ui: &mut Ui, lines: &[Line], show: Show, is_live: bool) {
    let least = show.least();
    let shown: Vec<&Line> = lines.iter().filter(|line| line.what.is_from(least)).collect();
    if shown.is_empty() {
        ui.muted_label("Nothing of this kind.");
        return;
    }
    let height = ui.text_style_height(&TextStyle::Monospace);
    let tall = IN_SIGHT * (height + ui.spacing().item_spacing.y);
    let area = ScrollArea::vertical()
        .id_salt("log lines")
        .max_height(tall)
        .auto_shrink([false, true])
        .stick_to_bottom(true);
    area.show_rows(ui, height, shown.len(), |ui, rows| {
        for line in shown.get(rows).unwrap_or_default() {
            row(ui, line, height, is_live);
        }
    });
}

/// How a line looks: its words, their colour, the bar's, and what the tooltip says.
struct Look {
    text: String,
    ink: Color32,
    bar: Option<Color32>,
    about: String,
}

impl Look {
    fn of(what: &What, t: &Tokens) -> Self {
        let warned = |text: String, about: String| Self { text, ink: t.colors.warn, bar: Some(t.colors.warn), about };
        match what {
            What::Message { level: Some(Level::Warn), text } => warned(flat(text), format!("warning: {text}")),
            What::Message { level: Some(Level::Error), text } => Self {
                text: flat(text),
                ink: t.colors.crit,
                bar: Some(t.colors.crit),
                about: format!("error: {text}"),
            },
            What::Message { level, text } => {
                let about = level.map_or_else(|| text.clone(), |level| format!("{}: {text}", level.word()));
                Self { text: flat(text), ink: t.colors.text, bar: None, about }
            }
            What::Bytes { hex, why } => {
                let (text, about) = match why {
                    Some(why) => (format!("{hex} ({why})"), format!("A frame as its bytes: {why}.\n{hex}")),
                    None => (hex.clone(), format!("A frame as its bytes.\n{hex}")),
                };
                Self { text, ink: t.colors.text_muted, bar: None, about }
            }
            What::Lost(frames) => {
                let about = "The device logged faster than its lines could be fetched.".to_owned();
                warned(format!("lost here: {}", frames.get()), about)
            }
        }
    }
}

/// `text` on one line.
fn flat(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

fn row(ui: &mut Ui, line: &Line, height: f32, is_live: bool) {
    let t = Tokens::of_ui(ui);
    let look = Look::of(&line.what, &t);
    let quiet = t.colors.text_muted;
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.allocate_ui_with_layout(vec2(TIME, height), Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_width(TIME);
            if let Some(time) = &line.time {
                let time = Label::new(RichText::new(time).monospace().color(quiet)).truncate();
                Tip::new("Time").text("The device's own time.").show(ui.add(time));
            }
        });
        let (bar, _) = ui.allocate_exact_size(vec2(BAR, height), Sense::hover());
        if let Some(ink) = look.bar {
            ui.painter().rect_filled(bar, 0.0, if is_live { ink } else { quiet });
        }
        let ink = if is_live { look.ink } else { quiet };
        let shown = ui.add(Label::new(RichText::new(look.text).monospace().color(ink)).truncate());
        Tip::new("Line").text(look.about).show(shown);
    });
}

#[cfg(test)]
mod tests {
    use super::{Show, draw};
    use egui_kittest::Harness;
    use std::sync::Arc;
    use sw_log::firmware::Firmware;
    use sw_log::fixture::elf;
    use sw_log::lines::{Line, Lines};
    use sw_log::log::{FRAMES, Log};
    use sw_panel_testkit::{shows, snapshot_options};
    use sw_tree::live::Model as _;
    use sw_tree::typed::Value;
    use wire_weaver::prelude::MaxLen;
    use ww_log::DefmtFramesOwned;
    use ww_si::Second;

    /// One line of each level, as a firmware file reads them.
    fn lines() -> Vec<Line> {
        let entries = [("defmt_info", "up"), ("defmt_warn", "hub silent"), ("defmt_error", "HardFault")];
        let elf = elf(&[], "raw", &entries).expect("the file is written");
        let firmware = Arc::new(Firmware::parse("app.elf", &elf).expect("the file is read"));
        let frames = DefmtFramesOwned {
            bytes: MaxLen::new(vec![1, 0, 2, 0, 3, 0]).expect("short frames"),
        };
        let mut log = Log::default();
        log.take(&Value::of(FRAMES, Some(Second::base(0.25)), &frames).expect("frames are written"))
            .expect("frames are read");
        let mut lines = Lines::default();
        lines.follow(&log, Some(&firmware));
        lines.all().to_vec()
    }

    fn drawn(show: Show, is_live: bool) -> Harness<'static> {
        let lines = lines();
        let mut h = Harness::builder()
            .with_context_setup(ve_theme::setup)
            .with_size(egui::vec2(360.0, 120.0))
            .wgpu()
            .build_ui(move |ui| draw(ui, &lines, show, is_live));
        h.run();
        h
    }

    #[test]
    fn each_choice_shows_its_levels() {
        let seen = |show| ["up", "hub silent", "HardFault"].map(|text| shows(&drawn(show, true), text));
        assert_eq!(seen(Show::All), [true, true, true]);
        assert_eq!(seen(Show::Warnings), [false, true, true]);
        assert_eq!(seen(Show::Errors), [false, false, true]);
    }

    #[test]
    fn trouble_has_its_colour_and_a_device_that_left_has_none() {
        let mut live = drawn(Show::All, true);
        live.snapshot_options("lines", &snapshot_options());
        let mut gone = drawn(Show::All, false);
        gone.snapshot_options("lines_gone", &snapshot_options());
        let mut pictures = live.take_snapshot_results();
        pictures.extend(gone.take_snapshot_results());
    }
}
