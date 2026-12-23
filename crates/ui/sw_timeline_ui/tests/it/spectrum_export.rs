//! The Spectrum view's way out (FILE-15): Copy puts the table shown on the clipboard; Export… opens the export window,
//! which writes the file the person's dialog answered, asks before it writes over one it did not ask about, and keeps
//! a control that cannot be used in its place.

use crate::session::TestSession;
use crate::sound::{RATE, opened_in, person_at_held};
use crate::spectrogram::choose;
use crate::spectrum::{select, sound, tone};
use crate::views::beside;
use crate::{Side, State, harness_stepped, settle};
use egui::OutputCommand;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_export_ui::SavePicker;
use sw_timeline_ui::{SpectrumWidget, TimelinePanel};
use wire_weaver::call::BoxFuture;

/// Room for the whole export window.
const SIZE: [f32; 2] = [1100.0, 900.0];
/// Against a hang only: a call or a job answers within a few frames.
const FRAMES_MAX: usize = 200;

/// Answers the save dialog with one path.
struct Answers(PathBuf);

impl SavePicker for Answers {
    fn save(&self, _suggested: PathBuf, _label: String, _extension: String) -> BoxFuture<'static, Option<PathBuf>> {
        let path = self.0.clone();
        Box::pin(async move { Some(path) })
    }
}

/// The Spectrum view of a tone beside its timeline, with a span selected.
fn shown(dir: &Path) -> Harness<'static, State> {
    let (actors, clock) = person_at_held();
    let commands = TestSession::on_files(actors, clock, sw_paths::Folders::under(dir.to_owned()));
    let track = opened_in(&commands, dir, RATE, &tone());
    let mut h = harness_stepped(commands.clone(), TimelinePanel::default(), (SIZE, 1.0 / 60.0));
    settle(&mut h);
    select(&mut h, track);
    beside(&mut h, Side::Spectrum(Box::new(SpectrumWidget::on(sound(&commands, track)))));
    h.run_steps(3);
    h
}

/// Steps until `done` holds.
fn until(h: &mut Harness<'static, State>, what: &str, done: impl Fn(&Harness<'static, State>) -> bool) {
    for _ in 0..FRAMES_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    let shown: Vec<_> = h.root().children_recursive().filter_map(|node| node.accesskit_node().label()).collect();
    panic!("never: {what}; shown: {shown:?}");
}

/// Whether the button `label` is there and can be clicked.
fn ready(h: &Harness<'static, State>, label: &str) -> bool {
    h.query_by_label(label).is_some_and(|node| !node.accesskit_node().is_disabled())
}

/// Opens the export window and waits for its preview.
fn open(h: &mut Harness<'static, State>) {
    // A dialog closed last frame still covers the view in this one.
    h.run_steps(2);
    choose(h, "Export…");
    until(h, "a preview", |h| h.query_by_label("Frequency (Hz)").is_some());
    h.run_steps(3);
}

/// Waits until the export window is gone, whichever of its stages it was in.
fn closed(h: &mut Harness<'static, State>) {
    let buttons = ["Close", "Replace file", "Cancel export"];
    until(h, "the window closed", |h| buttons.iter().all(|label| h.query_by_label(label).is_none()));
}

#[test]
fn copy_puts_the_table_on_the_clipboard() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut h = shown(dir.path());
    h.get_by_label("Copy").click();
    let mut copied = None;
    for _ in 0..FRAMES_MAX {
        h.step();
        copied = h.output().platform_output.commands.iter().find_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        });
        if copied.is_some() {
            break;
        }
    }
    let copied = copied.expect("text on the clipboard");
    let mut lines = copied.lines();
    assert!(
        lines.next().is_some_and(|head| head.starts_with("Frequency") && head.contains('\t')),
        "{copied:.200}"
    );
    assert!(lines.next().is_some_and(|row| row.starts_with("0\t")), "{copied:.200}");
}

#[test]
fn the_window_writes_the_file_the_dialog_answered() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut h = shown(dir.path());
    let to = dir.path().join("tone.csv");
    sw_export_ui::set_picker(&h.ctx, Arc::new(Answers(to.clone())));
    open(&mut h);
    h.snapshot_options("spectrum_export", &sw_ui_testkit::snapshot_options());

    choose(&mut h, "Browse…");
    h.run_steps(5);
    choose(&mut h, "Export");
    until(&mut h, "the file", |_| to.exists());
    let written = std::fs::read_to_string(&to).expect("the file");
    assert!(written.starts_with("# Project: "), "{written:.300}");
    assert!(written.contains("\n# FFT size: "), "{written:.600}");
    closed(&mut h);
}

#[test]
fn the_window_asks_before_it_replaces_a_file() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut h = shown(dir.path());
    open(&mut h);
    choose(&mut h, "Export");
    closed(&mut h);
    let to = dir.path().join("projects").join("Sound spectrum.csv");
    assert!(to.is_file(), "a path that starts at no root is in the projects folder");
    std::fs::write(&to, "another").expect("written");

    open(&mut h);
    choose(&mut h, "Export");
    until(&mut h, "the question", |h| h.query_by_label("Replace file").is_some());
    h.run_steps(2);
    assert_eq!(std::fs::read_to_string(&to).expect("the file"), "another", "nothing written before the answer");
    choose(&mut h, "Replace file");
    closed(&mut h);
    let written = std::fs::read_to_string(&to).expect("the file");
    assert!(written.starts_with("# Project: "), "{written:.300}");
}

#[test]
fn a_window_closed_exports_nothing() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut h = shown(dir.path());
    open(&mut h);
    assert!(ready(&h, "Export"));
    choose(&mut h, "Close");
    closed(&mut h);
}
