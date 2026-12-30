//! What the tests of the export window share: the file dialog answered, the choices of the window and the file it wrote.

use crate::State;
use crate::spectrogram::choose;
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_export_ui::SavePicker;
use wire_weaver::call::BoxFuture;

/// Room for the whole export window.
pub(crate) const SIZE: [f32; 2] = [1100.0, 900.0];
/// Against a hang only: a call answers within a few frames, and a view is laid out over several, then drawn and written
/// on other threads.
const FRAMES_MAX: usize = 2_000;
/// The buttons of the window, one at least in each of its stages.
const BUTTONS: [&str; 3] = ["Close", "Replace file", "Cancel export"];

/// Answers the save dialog with one path.
struct Answers(PathBuf);

impl SavePicker for Answers {
    fn save(&self, _suggested: PathBuf, _label: String, _extension: String) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        let path = self.0.clone();
        Box::pin(async move { Ok(Some(path)) })
    }
}

/// Has the save dialog answer `to` from now on.
pub(crate) fn answer_with(h: &Harness<'static, State>, to: &Path) {
    sw_export_ui::set_picker(&h.ctx, Arc::new(Answers(to.to_owned())));
}

/// Steps until `done` holds.
pub(crate) fn until(h: &mut Harness<'static, State>, what: &str, done: impl Fn(&Harness<'static, State>) -> bool) {
    for _ in 0..FRAMES_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    let shown: Vec<_> = h.root().children_recursive().filter_map(|node| node.accesskit_node().label()).collect();
    panic!("never: {what}; shown: {shown:?}");
}

/// The choice `label` of the window: a lane may have the same name.
fn choice<'h>(h: &'h Harness<'static, State>, label: &'h str) -> Option<egui_kittest::Node<'h>> {
    h.query_all_by_label(label).find(|node| node.accesskit_node().toggled().is_some())
}

/// Whether the choice `label` is the one chosen.
pub(crate) fn chosen(h: &Harness<'static, State>, label: &str) -> bool {
    choice(h, label).is_some_and(|node| node.accesskit_node().toggled() == Some(Toggled::True))
}

/// Whether the choice `label` is there and cannot be clicked.
pub(crate) fn is_off(h: &Harness<'static, State>, label: &str) -> bool {
    choice(h, label).is_some_and(|node| node.accesskit_node().is_disabled())
}

/// Takes the choice `label` of the window.
pub(crate) fn pick(h: &mut Harness<'static, State>, label: &str) {
    until(h, label, |h| choice(h, label).is_some());
    // a window just opened finds its place over the first frames: a click goes where the choice stands then
    h.run_steps(3);
    choice(h, label).expect("it is there").click();
    h.run_steps(3);
}

/// Whether the button `label` is there and can be clicked.
pub(crate) fn ready(h: &Harness<'static, State>, label: &str) -> bool {
    h.query_by_label(label).is_some_and(|node| !node.accesskit_node().is_disabled())
}

/// Waits until the export window is gone, whichever of its stages it was in.
pub(crate) fn closed(h: &mut Harness<'static, State>) {
    until(h, "the window closed", |h| BUTTONS.iter().all(|label| h.query_by_label(label).is_none()));
}

/// Has the window take `to` from the save dialog. The dialog answers on another thread: the field has to show it first.
pub(crate) fn browse_to(h: &mut Harness<'static, State>, to: &Path) {
    answer_with(h, to);
    until(h, "the file's field", |h| ready(h, "Browse…"));
    h.run_steps(3);
    choose(h, "Browse…");
    let picked = to.to_string_lossy().into_owned();
    until(h, "the path of the dialog in its field", |h| h.query_by_value(&picked).is_some());
}

/// Has the window just opened write the file `to`, as it is set: the file's bytes.
pub(crate) fn written(h: &mut Harness<'static, State>, to: &Path) -> Vec<u8> {
    browse_to(h, to);
    until(h, "an export that can start", |h| ready(h, "Export"));
    choose(h, "Export");
    until(h, "the file", |_| to.exists());
    closed(h);
    std::fs::read(to).expect("the file")
}
