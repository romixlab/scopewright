//! The choice of the model: the built-in body, or a mesh file of the project (TL-385). It is kept with the project, for the lane too.

use crate::reading::Around;
use egui::{ComboBox, Role, Ui, WidgetInfo};
use sw_api::sw_data_api::{Data as _, SETTING_KEY_MAX, SETTING_VALUE_MAX};
use sw_api_types::DataRoot;
use sw_data::track_settings::{model_key, model_value};
use sw_mesh::Format;
use sw_models_ui::Shape;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::{Tip, Tone};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// The name of the model that every track has by itself.
const BUILT_IN: &str = "Built-in body";
/// Most files looked through for meshes.
const FILES_MAX: Count<Item, u32> = Count::new(10_000);

/// The choice, and the change of it on its way.
#[derive(Default)]
pub(crate) struct Choice {
    sent: Option<Promise<(), Failed>>,
    /// Why the last change was not taken.
    refused: Option<String>,
}

/// The mesh file at `path` of a project, as a person reads it.
fn name_of(path: &str) -> String {
    sw_panels::shown(path.strip_prefix(DataRoot::Files.prefix()).unwrap_or(path))
}

/// Whether the file at `path` holds a mesh, by its name.
fn is_mesh(path: &str) -> bool {
    let ending = path.rsplit_once('.').map(|(_, ending)| ending);
    let mut endings = Format::ALL.into_iter().flat_map(|format| format.extensions().iter());
    ending.is_some_and(|ending| endings.any(|known| ending.eq_ignore_ascii_case(known)))
}

impl Choice {
    /// Draws the menu with the model `own` chosen, the built-in one for none.
    pub(crate) fn ui(&mut self, ui: &mut Ui, (around, api): (Around<'_>, Option<&Api>), own: Option<&str>) {
        self.take_answer(ui.ctx());
        let off = if api.is_none() {
            Some("No session: the app gave this view no command API")
        } else if around.commands.focused() != around.project {
            Some("The project of this view is not the one in front: bring that to the front to change the model")
        } else if self.sent.is_some() {
            Some("The last choice is still being written")
        } else {
            None
        };
        let shown = own.map_or_else(|| BUILT_IN.to_owned(), name_of);
        let mut chosen = None;
        let list = ui.add_enabled_ui(off.is_none(), |ui| {
            let list = ComboBox::from_id_salt("orientation.model").selected_text(&shown);
            let list = list.show_ui(ui, |ui| chosen = entries(ui, around, own)).response;
            list.widget_info(|| WidgetInfo::labeled(Role::ComboBox, list.enabled(), "Model"));
            list
        });
        Tip::new("Model")
            .value(shown.as_str())
            .text("What turns, here and on the lane: the built-in body, or a mesh file of the project with X as its nose and Z as its top")
            .off_because(off)
            .show(list.inner);
        if let Some((api, chosen)) = api.zip(chosen) {
            self.send(api, model_key(around.track.track), chosen);
        }
    }

    /// Says what is wrong with the model: `shape` is what is known of its file.
    pub(crate) fn problems(&self, ui: &mut Ui, shape: Option<&Shape>) {
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, format!("The model was not changed: {why}"));
        }
        match shape {
            Some(Shape::Failed(why)) => {
                ve_theme::props::notice(ui, Tone::Warn, format!("The built-in body is shown: the mesh file does not read: {why}"));
            }
            Some(Shape::Ready(loaded)) if loaded.is_coarse => {
                ve_theme::props::notice(ui, Tone::Neutral, "The model is drawn coarse: its file has too many triangles");
            }
            _ => {}
        }
    }

    /// Takes the answer to the last change.
    fn take_answer(&mut self, ctx: &egui::Context) {
        let Some(sent) = &mut self.sent else { return };
        if sent.is_waiting() {
            ctx.request_repaint();
            return;
        }
        let answer = sent.take();
        self.sent = None;
        self.refused = answer.and_then(Result::err).map(|why| why.to_string());
    }

    /// Sets `key` to the file `chosen`, or takes it out for the built-in body.
    fn send(&mut self, api: &Api, key: String, chosen: Option<String>) {
        let key = MaxLen::<_, SETTING_KEY_MAX>::new(key);
        let value = chosen.map(|path| MaxLen::<_, SETTING_VALUE_MAX>::new(model_value(&path))).transpose();
        let (Ok(key), Ok(value)) = (key, value) else {
            self.refused = Some("the path of the file is too long".to_owned());
            return;
        };
        self.refused = None;
        self.sent = Some(sw_panels::run(api, Spec::command("data.set_setting"), move |caller| {
            let (key, value) = (key.clone(), value.clone());
            async move { Ok(caller.data().set_setting(&caller.cx(), key, value).await?) }
        }));
    }
}

/// The entries of the open menu; the one clicked: a file, or none for the built-in body.
fn entries(ui: &mut Ui, around: Around<'_>, own: Option<&str>) -> Option<Option<String>> {
    let mut chosen = None;
    if ui.selectable_label(own.is_none(), BUILT_IN).clicked() {
        chosen = Some(None);
    }
    let page = around.captures.store().paths_below(DataRoot::Files.prefix(), None, FILES_MAX);
    let is_cut = page.more;
    let meshes: Vec<String> = page.paths.into_iter().filter(|path| is_mesh(path)).collect();
    for path in &meshes {
        if ui.selectable_label(own == Some(path.as_str()), name_of(path)).clicked() {
            chosen = Some(Some(path.clone()));
        }
    }
    if meshes.is_empty() {
        ui.weak("The project has no mesh file: bring one in by File > Import > Robot or mesh");
    }
    if is_cut {
        ui.weak(format!("Only the first {} files of the project were looked through", FILES_MAX.get()));
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mesh_is_told_by_its_ending() {
        assert!(is_mesh("files/models/Board.STL"));
        assert!(is_mesh("files/models/case.glb"));
        assert!(!is_mesh("files/models/arm.urdf"), "a robot is no model of one part");
        assert!(!is_mesh("files/notes"));
    }

    #[test]
    fn a_file_is_named_below_the_files_of_the_project() {
        assert_eq!(name_of("files/models/case.glb"), "models/case.glb");
    }
}
