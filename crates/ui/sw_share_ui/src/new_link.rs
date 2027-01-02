//! "Share this project": what a new link gives, for how long, and the button that makes it.

use crate::model::Act;
use crate::words;
use egui::Ui;
use sw_commands::Commands;
use sw_settings::{ShareLife, ShareSettings};
use sw_share_api::LinkLife;
use ve_theme::props::{Segmented, Switch, notice};
use ve_theme::{ActionButton, Tone, UiExt as _};
use ww_si::Secs;

/// The lives offered beside the one of the settings.
const LIVES: [Secs<u32>; 3] = [Secs::new(3_600), Secs::new(4 * 3_600), Secs::new(24 * 3_600)];

/// The switch of a link that is kept. A switch is one line: a longer one is cut at the left panel's usual width.
const GOES_ON: &str = "Goes on after a close or a restart";

/// What the person chose for the next link; `None`: as the settings say.
#[derive(Default)]
pub(crate) struct NewLink {
    life: Option<ShareLife>,
    kept: Option<bool>,
}

/// Why the project in front cannot be shared.
fn blocked(commands: &Commands) -> Option<&'static str> {
    let Some(info) = commands.session_info(commands.focused()) else {
        return Some("No project is open");
    };
    if info.read_only {
        return Some("This project is only looked at here: share it on the PC, or in the window, that writes it");
    }
    info.path.is_none().then_some("Save the project to a file first: a guest reads that file")
}

impl NewLink {
    /// The section; what the person asks for there. `None` for `settings`: the app shares nothing, and says so elsewhere.
    pub(crate) fn ui(&mut self, ui: &mut Ui, commands: &Commands, settings: Option<&ShareSettings>) -> Option<Act> {
        ui.section_header(
            "Share this project",
            "Makes a link that somebody opens in their own Scopewright, by File, Open link…",
        );
        notice(
            ui,
            Tone::Warn,
            "A guest sees the whole project file, with everything in it, also what you record and write while the link lives, and \
             what you removed as long as the file still holds it. A guest \
             changes nothing. What a guest has seen, a guest can keep.",
        );
        let settings = settings?;
        ui.muted_label(words::relay(settings));
        let mut life = self.life.unwrap_or(settings.life);
        if self.life_ui(ui, &mut life, settings.life) {
            self.life = Some(life);
        }
        let mut is_kept = self.kept.unwrap_or(settings.keep);
        let kept = Switch::new(&mut is_kept, GOES_ON).tooltip(
            "On: the link outlives the project's close and comes back when Scopewright starts again, until its time is over or you end it. Off: closing the project or \
             the app ends it",
        );
        if ui.add(kept).changed() {
            self.kept = Some(is_kept);
        }
        let mut asks = true;
        ui.add(
            Switch::new(&mut asks, "Ask me about each newcomer")
                .tooltip("Nobody sees anything before you say yes")
                .disabled_because(Some("Always on for a whole project file: only you let somebody in")),
        );
        let make = ActionButton::new(
            "Make a link",
            "Makes a link to this project. Nobody has it before you copy it and give it to somebody",
        );
        let clicked = ui.add(make.primary().disabled_because(blocked(commands))).clicked();
        clicked.then_some(Act::Start(
            match life {
                ShareLife::Secs(time) => LinkLife::For { time: Secs::new(time.get()) },
                ShareLife::UntilEnded => LinkLife::UntilEnded,
            },
            is_kept,
        ))
    }

    /// The choice of `life`, with the one of the settings, `usual`, where it is none of the common ones; whether it changed.
    fn life_ui(&self, ui: &mut Ui, life: &mut ShareLife, usual: ShareLife) -> bool {
        let mut lives: Vec<ShareLife> = LIVES.iter().map(|time| ShareLife::Secs(of_settings(*time))).collect();
        if usual != ShareLife::UntilEnded && !lives.contains(&usual) {
            lives.push(usual);
        }
        let mut choice = Segmented::new(life).id_salt("share_life");
        for one in lives {
            let ShareLife::Secs(time) = one else { continue };
            let text = words::time(Secs::new(time.get()));
            let about = format!("The link ends {text} after you made it. The setting share.life says what is chosen at first");
            choice = choice.item(one, text, about);
        }
        let choice = choice.item(ShareLife::UntilEnded, "Until I end it", "The link has no end of its own: you end it here");
        ui.horizontal_wrapped(|ui| {
            ui.label("The link lives");
            choice.show(ui).changed()
        })
        .inner
    }
}

/// `time` as the settings hold it.
fn of_settings(time: Secs<u32>) -> exact_units::Secs<u32> {
    exact_units::Secs::new(time.get())
}
