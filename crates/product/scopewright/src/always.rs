//! What agents may do on this PC without a question, on the Agents page of the Settings window: what is always allowed
//! (AI-42), and the list of the scripts that agents on other PCs wrote any of (AI-32).

use sw_across::Across;
use sw_actors_ui::{AlwaysPanel, FarTextsPanel};
use ve_theme::settings::SettingsUi;

/// The Agents page: its key, title and what this part is about.
const PAGE: (&str, &str, &str) = ("mcp", "Agents", "What agents may always do on this PC without asking you");
/// The words that find what is always allowed in the Settings window's search.
const ALWAYS_WORDS: [&str; 7] = ["always", "allow", "grant", "permission", "agent", "ask", "take back"];
/// The words that find the list of scripts there.
const FAR_WORDS: [&str; 7] = ["script", "remote", "other pc", "mark", "full", "clear", "agent"];

/// The parts, which any window of the app may show.
#[derive(Default)]
struct Held {
    always: Option<AlwaysPanel>,
    far_texts: Option<FarTextsPanel>,
}

/// The windows of the app of `ctx` show what `api` reads, a caller that stays as long as the app.
pub(crate) fn use_api(ctx: &egui::Context, api: sw_panels::Api) {
    Across::of(ctx).with(|held: &mut Held| {
        held.always = Some(AlwaysPanel::new(api.clone()));
        held.far_texts = Some(FarTextsPanel::new(api));
    });
}

/// Declares both parts on the Settings window.
pub(crate) fn declare(ctx: &egui::Context, s: &mut SettingsUi<'_>) {
    let (page, title, about) = PAGE;
    s.category(page, title, about, |s| {
        s.custom("mcp.always", &ALWAYS_WORDS, |ui| {
            show(ctx, ui, |held| &mut held.always, AlwaysPanel::ui);
        });
        s.custom("mcp.far_texts", &FAR_WORDS, |ui| {
            show(ctx, ui, |held| &mut held.far_texts, FarTextsPanel::ui);
        });
    });
}

/// Draws the part that `of` finds, by `draw`. It is taken out meanwhile: what it calls may ask for what the windows share.
fn show<P>(ctx: &egui::Context, ui: &mut egui::Ui, of: fn(&mut Held) -> &mut Option<P>, draw: fn(&mut P, &mut egui::Ui)) {
    let across = Across::of(ctx);
    let Some(mut panel) = across.with(|held: &mut Held| of(held).take()) else {
        ui.label("This window has no session, so it lists nothing.");
        return;
    };
    draw(&mut panel, ui);
    across.with(|held: &mut Held| *of(held) = Some(panel));
}
