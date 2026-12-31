//! The skill for coding agents (AI-47), on the Agents page of the Settings window.

use ve_theme::settings::SettingsUi;

/// The Agents page: its key, title and what this part is about.
const PAGE: (&str, &str, &str) = ("mcp", "Agents", "What your coding agents know of Scopewright");
/// The words that find the skill in the Settings window's search.
const KEYWORDS: [&str; 8] = ["skill", "agent", "install", "remove", "claude", "codex", "folder", "link"];

/// Declares the skill on the Settings window.
pub(crate) fn declare(ctx: &egui::Context, s: &mut SettingsUi<'_>) {
    let (page, title, about) = PAGE;
    s.category(page, title, about, |s| {
        s.custom("mcp.skill", &KEYWORDS, |ui| ui_of(ctx, ui));
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn ui_of(ctx: &egui::Context, ui: &mut egui::Ui) {
    if !sw_agent_ui::SkillPanel::show(ctx, ui) {
        off(ui, "This window belongs to no installed release, so it has no skill to install");
    }
}

#[cfg(target_arch = "wasm32")]
fn ui_of(_ctx: &egui::Context, ui: &mut egui::Ui) {
    off(ui, "A browser page cannot write into the folders of your agents: the app on a PC can");
}

/// The button, off for the reason `why`.
fn off(ui: &mut egui::Ui, why: &str) {
    use ve_theme::UiExt as _;
    ui.section_header("Skill for coding agents", "What Scopewright tells the agents of this PC about itself");
    let install = ve_theme::ActionButton::new("Install the skill", "Puts the skill into the folders your agents read");
    ui.add(install.disabled_because(Some(why)));
    ui.muted_label(why);
}
