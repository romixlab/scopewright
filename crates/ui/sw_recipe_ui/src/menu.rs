//! The steps of every module in use as a menu, each under the name of its module.

use egui::{Button, ScrollArea, TextWrapMode, Ui};
use sw_modules::StepModule;
use ve_theme::props::hint;
use ve_theme::{Tip, UiExt as _};

/// The share of the window that a menu of steps may take before it scrolls.
const HEIGHT_SHARE: f32 = 0.6;

/// A step by the ids a recipe keeps of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepName {
    /// The id of its module.
    pub module: String,
    /// Its id in the module.
    pub step: String,
}

impl StepName {
    /// The step at `at` among those of `module`.
    pub fn of(module: &StepModule, at: usize) -> Option<Self> {
        let step = module.offers.get(at)?;
        Some(Self { module: module.id.clone(), step: step.id.clone() })
    }

    /// Its module among `modules`, and its place there; `None` where it is not in use.
    pub fn among<'m>(&self, modules: &'m [StepModule]) -> Option<(&'m StepModule, usize)> {
        let module = modules.iter().find(|module| module.id == self.module)?;
        let at = module.offers.iter().position(|step| step.id == self.step)?;
        Some((module, at))
    }
}

/// The name of `module` over its steps, and where the table goes.
pub fn module_ui(ui: &mut Ui, module: &StepModule) {
    ui.horizontal_wrapped(|ui| {
        let name = ui.strong(sw_panels::shown_name(&module.label));
        let text = format!("Version {}", sw_panels::shown_name(&module.version));
        Tip::new("The module").text(text).show(name);
        if module.has_network {
            let told = ui.strong("has the network");
            Tip::new("The network")
                .text("A program you allowed to open connections. It gets the columns that go into its step and may send them on")
                .show(told);
        } else if module.is_program {
            ui.muted_label("a program");
        }
    });
}

/// The steps of `modules`, those of each under its name; the one that was clicked.
pub fn steps_ui(ui: &mut Ui, modules: &[StepModule]) -> Option<StepName> {
    let mut chosen = None;
    let height_points = ui.ctx().content_rect().height() * HEIGHT_SHARE;
    ScrollArea::vertical().id_salt("steps-menu").max_height(height_points).show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        for module in modules {
            module_ui(ui, module);
            for (at, step) in module.offers.iter().enumerate() {
                let label = sw_panels::shown_name(&step.label);
                let button = ui.push_id((&module.id, at), |ui| ui.add(Button::selectable(false, label.as_str()))).inner;
                if Tip::new(label).text(crate::words::said(&step.about)).show(button).clicked() {
                    chosen = StepName::of(module, at);
                }
            }
        }
        if modules.iter().all(|module| module.offers.is_empty()) {
            hint(ui, "No module in use has a step.");
        }
    });
    chosen
}

#[cfg(test)]
mod tests {
    use super::StepName;
    use sw_modules::InUse;

    #[test]
    fn a_step_is_found_by_its_ids_while_its_module_is_in_use() {
        let modules = InUse::own().steps;
        let name = StepName::of(&modules[0], 1).expect("the app has several steps");
        let (module, at) = name.among(&modules).expect("in use");
        assert_eq!((module.id.as_str(), at), (name.module.as_str(), 1));
        assert!(name.among(&[]).is_none());
        assert_eq!(StepName::of(&modules[0], usize::MAX), None);
    }
}
