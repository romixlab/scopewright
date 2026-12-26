//! What is always allowed on this PC (AI-42), on the Agents page of the Settings window.

use sw_across::Across;
use sw_actors_ui::AlwaysPanel;
use ve_theme::settings::SettingsUi;

/// The Agents page: its key, title and what this part is about.
const PAGE: (&str, &str, &str) = ("mcp", "Agents", "What agents may always do on this PC without asking you");
/// The words that find the list in the Settings window's search.
const KEYWORDS: [&str; 7] = ["always", "allow", "grant", "permission", "agent", "ask", "take back"];

/// The list, which any window of the app may show.
#[derive(Default)]
struct Held(Option<AlwaysPanel>);

/// The windows of the app of `ctx` show the list that `api` reads, a caller that stays as long as the app.
pub(crate) fn use_api(ctx: &egui::Context, api: sw_panels::Api) {
    Across::of(ctx).with(|held: &mut Held| held.0 = Some(AlwaysPanel::new(api)));
}

/// Declares the list on the Settings window.
pub(crate) fn declare(ctx: &egui::Context, s: &mut SettingsUi<'_>) {
    let (page, title, about) = PAGE;
    s.category(page, title, about, |s| {
        s.custom("mcp.always", &KEYWORDS, |ui| {
            // taken out while it draws: what it calls may ask for what the windows share
            let across = Across::of(ctx);
            let Some(mut panel) = across.with(|held: &mut Held| held.0.take()) else {
                ui.label("This window has no session, so it lists nothing.");
                return;
            };
            panel.ui(ui);
            across.with(|held: &mut Held| held.0 = Some(panel));
        });
    });
}
