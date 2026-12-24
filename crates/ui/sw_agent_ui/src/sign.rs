//! The signs of the programs a tile runs (AI-38), drawn for this app: a pen nib, braces, a pair of pillars, a prompt. None is
//! a logo of its maker. A program without a sign gets two letters on a chip.

use egui::{Align2, Color32, FontId, Rect, Response, Sense, Ui, Widget, vec2};
use sw_agent::Preset;
use ve_theme::Tokens;
use ve_theme::icons::{IconImage, SvgIcon};
use ve_widget::ve_frame::TitleIcon;

static CLAUDE: SvgIcon = SvgIcon::new("agent-claude", include_str!("../icons/claude.svg"));
static CODEX: SvgIcon = SvgIcon::new("agent-codex", include_str!("../icons/codex.svg"));
static GEMINI: SvgIcon = SvgIcon::new("agent-gemini", include_str!("../icons/gemini.svg"));
static SHELL: SvgIcon = SvgIcon::new("agent-shell", include_str!("../icons/shell.svg"));
static CHIP: SvgIcon = SvgIcon::new("agent-chip", include_str!("../icons/chip.svg"));

/// Most letters on a chip.
const LETTERS_MAX: usize = 2;

/// The height of the letters, and the middle of them, as parts of the chip's side.
const LETTERS: f32 = 0.53;
const LETTERS_AT: f32 = 0.58;

/// The side of a sign in a line of text, points.
const IN_LINE: f32 = 16.0;

/// What stands for a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sign {
    icon: &'static SvgIcon,
    /// What the chip says; empty beside a drawing.
    letters: String,
    preset: Preset,
}

impl Sign {
    /// The sign of `preset`; `name` gives the letters of a program without a drawing.
    pub(crate) fn of(preset: Preset, name: &str) -> Self {
        let icon = match preset {
            Preset::Claude => &CLAUDE,
            Preset::Codex => &CODEX,
            Preset::Gemini => &GEMINI,
            Preset::Shell => &SHELL,
            Preset::Other => &CHIP,
        };
        let letters = if preset == Preset::Other { letters(name) } else { String::new() };
        Self { icon, letters, preset }
    }

    /// Its colour, the same wherever the program is named; never one that says how the program does.
    pub(crate) fn color(&self, tokens: &Tokens) -> Color32 {
        let [violet, teal, _, pink, _] = tokens.colors.cat;
        match self.preset {
            Preset::Claude => violet,
            Preset::Codex => teal,
            Preset::Gemini => pink,
            Preset::Shell | Preset::Other => tokens.colors.title,
        }
    }

    /// It for the title of the tile, in its own colour.
    pub(crate) fn title_icon(self) -> TitleIcon {
        TitleIcon::new(IN_LINE, move |ui, rect, _ink| self.paint(ui, rect, self.color(&Tokens::of_ui(ui))))
    }

    /// Paints it in `ink` in the middle of `rect`, as high as that.
    pub(crate) fn paint(&self, ui: &Ui, rect: Rect, ink: Color32) {
        let tokens = Tokens::of_ui(ui);
        let side = rect.height();
        IconImage::new(self.icon).size(side).ink(ink).paint(ui.painter(), &tokens, rect);
        if !self.letters.is_empty() {
            let at = egui::pos2(rect.center().x, side.mul_add(LETTERS_AT, rect.top()));
            let font = FontId::monospace(side * LETTERS);
            ui.painter().text(at, Align2::CENTER_CENTER, &self.letters, font, tokens.on(ink));
        }
    }
}

impl Widget for Sign {
    /// Draws it in its colour, as high as a line of text; the program's name stands beside it.
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(vec2(IN_LINE, IN_LINE), Sense::hover());
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, self.color(&Tokens::of_ui(ui)));
        }
        response
    }
}

/// The first letters of `name`, the first one large: "Op" for "opencode".
fn letters(name: &str) -> String {
    let mut plain = name.chars().filter(|c| c.is_alphanumeric());
    let first = plain.next().into_iter().flat_map(char::to_uppercase);
    first.chain(plain.flat_map(char::to_lowercase)).take(LETTERS_MAX).collect()
}

#[cfg(test)]
mod tests {
    use super::{Sign, letters};
    use sw_agent::Preset;
    use ve_theme::icons::rasterise;

    #[test]
    fn every_program_has_a_drawing_and_one_without_a_sign_two_letters() {
        for preset in Preset::ALL {
            let sign = Sign::of(preset, "opencode");
            assert!(rasterise(sign.icon.svg, 24).is_ok(), "{}", preset.name());
            assert_eq!(sign.letters.is_empty(), preset != Preset::Other, "{}", preset.name());
        }
    }

    #[test]
    fn a_chip_says_the_first_letters_of_the_name() {
        assert_eq!(letters("opencode"), "Op");
        assert_eq!(letters("./q"), "Q");
        assert_eq!(letters("7Z"), "7z");
        assert_eq!(letters(""), "");
    }

    #[test]
    fn no_program_has_the_colour_of_a_state() {
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let tokens = ve_theme::Tokens::of(&egui::Context::default(), theme);
            let states = [tokens.colors.good, tokens.colors.warn, tokens.colors.crit];
            for preset in Preset::ALL {
                let color = Sign::of(preset, "x").color(&tokens);
                assert!(!states.contains(&color), "{} in {theme:?}", preset.name());
            }
        }
    }
}
