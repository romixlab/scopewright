//! The last line of the Agent panel (AI-38): the folder and the PC an agent starts on, in words. A click opens the fields that
//! change them.

use super::cards::{left_middle, words_of};
use super::{Place, StartPage, field};
use egui::{Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType, vec2};
use sw_agent::Remote;
use ve_theme::icons::{IconImage, ph};
use ve_theme::{Tip, Tokens, UiExt as _, brand_font};

/// What this PC is called.
const HERE: &str = "This PC";
/// The side of the line's icon and of its caret, points.
const ICON: f32 = 14.0;
const CARET: f32 = 12.0;

impl StartPage {
    /// Draws the line, and the fields under it while the person has them open.
    pub(super) fn place_ui(&mut self, ui: &mut Ui, is_open: &mut bool) {
        *is_open ^= self.place_line(ui, *is_open);
        if !*is_open {
            return;
        }
        let tokens = Tokens::of_ui(ui);
        let edge = egui::Stroke::new(tokens.stroke.thin, tokens.colors.line);
        let frame = egui::Frame::new().fill(tokens.colors.bg).stroke(edge).corner_radius(tokens.radius.m);
        frame.inner_margin(tokens.space.m).show(ui, |ui| {
            if self.picks.place == Place::Here {
                self.folder_ui(ui);
            } else {
                self.far_folder_ui(ui);
            }
            self.pcs_ui(ui);
        });
    }

    /// The folder and the PC, short: "bring-up" and "build". The folder on another PC may be the home folder there.
    fn place_words(&self) -> (&str, String) {
        let (folder, pc) = match self.picks.place {
            Place::There => (self.picks.far.folder.trim(), self.picks.far.short_host()),
            Place::Here | Place::Same => (self.folder.trim(), "this PC".to_owned()),
        };
        let last = folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next();
        (last.filter(|last| !matches!(*last, "" | "~")).unwrap_or("home folder"), pc)
    }

    /// The folder and the PC, whole, for a tooltip.
    pub(super) fn whole_place(&self) -> String {
        match self.picks.place {
            Place::There => {
                let folder = self.picks.far.folder.trim();
                let folder = if folder.is_empty() { "the home folder" } else { folder };
                format!("{folder} on {}", self.picks.far.host.trim())
            }
            Place::Here | Place::Same if self.folder.trim().is_empty() => "the project's folder on this PC".to_owned(),
            Place::Here | Place::Same => format!("{} on this PC", self.folder.trim()),
        }
    }

    /// Draws the line; whether it was clicked.
    fn place_line(&self, ui: &mut Ui, is_open: bool) -> bool {
        let tokens = Tokens::of_ui(ui);
        let colors = &tokens.colors;
        let (folder, pc) = self.place_words();
        let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let label = format!("Folder and PC: {folder} on {pc}");
        response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, is_open, label.as_str()));
        if ui.is_rect_visible(rect) {
            let ground = if response.hovered() {
                colors.hover
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, tokens.radius.m, ground);
            if ve_theme::shows_focus(&response) {
                let ring = egui::Stroke::new(tokens.stroke.thick, colors.focus);
                ui.painter().rect_stroke(rect, tokens.radius.m, ring, egui::StrokeKind::Inside);
            }
            let (is_here, muted) = (self.picks.place != Place::There, colors.text_muted);
            let side = |x: f32, side: f32| Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::splat(side));
            let icon = side(rect.left() + ICON / 2.0, ICON);
            let sign = if is_here { ph::FOLDER } else { ph::DESKTOP };
            IconImage::new(sign).size(ICON).ink(muted).paint(ui.painter(), &tokens, icon);
            let caret = side(rect.right() - CARET / 2.0, CARET);
            let turn = if is_open { ph::CARET_UP } else { ph::CARET_DOWN };
            IconImage::new(turn).size(CARET).ink(muted).paint(ui.painter(), &tokens, caret);
            let step = tokens.type_scale.body;
            let (bold, plain) = (brand_font(ui.ctx(), step.size), step.font_id());
            let room = Rect::from_x_y_ranges(icon.right() + tokens.space.s..=caret.left() - tokens.space.xs, rect.y_range());
            let words = [(folder, bold.clone()), (" on ", plain), (pc.as_str(), bold)];
            let words = words_of(ui, &words, colors.text, room.width());
            ui.painter().galley(left_middle(room, words.size().y), words, colors.text);
        }
        let does = if is_open {
            "A click closes the fields"
        } else {
            "A click opens both for a change"
        };
        let about = format!("Agents start in {}. {does}", self.whole_place());
        Tip::new("Folder and PC").text(about).show(response).clicked()
    }

    /// Draws the PCs an agent may run on: this one, and those where one was started before.
    fn pcs_ui(&mut self, ui: &mut Ui) {
        ui.muted_label("Runs on");
        let mut known: Vec<&Remote> = Vec::new();
        for remote in self.known.remotes.iter().rev() {
            if known.iter().all(|other| other.host != remote.host) {
                known.push(remote);
            }
        }
        let picks = &mut self.picks;
        let is_here = picks.place != Place::There;
        let about = "The agent runs on this PC";
        if Tip::new(HERE).text(about).show(ui.selectable_label(is_here, HERE)).clicked() {
            picks.place = Place::Here;
        }
        for remote in &known {
            let (host, is_it) = (remote.host.trim(), !is_here && picks.far.host == remote.host);
            let about = "The agent runs there, over ssh, and works on this project";
            if Tip::new(host).text(about).show(ui.selectable_label(is_it, host)).clicked() && !is_it {
                picks.far = (*remote).clone();
                picks.place = Place::There;
            }
        }
        if known.is_empty() {
            ui.muted_label("A PC where you started an agent before shows here. All settings has the fields for the first one.");
        }
    }

    /// Draws the folder on the other PC.
    pub(super) fn far_folder_ui(&mut self, ui: &mut Ui) {
        let tip = "The folder on that PC the command starts in; ~ is your home folder there";
        field(ui, &mut self.picks.far.folder, ("Folder there", "Your home folder there", tip));
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, StartPage};

    #[test]
    fn the_line_names_the_folder_and_the_pc_short() {
        let mut page = StartPage {
            folder: "/work/portwright/bring-up/".to_owned(),
            ..StartPage::default()
        };
        assert_eq!(page.place_words(), ("bring-up", "this PC".to_owned()));
        assert_eq!(page.whole_place(), "/work/portwright/bring-up/ on this PC");
        page.picks.place = Place::There;
        page.picks.far.host = "ann@lab-pc.example.org".to_owned();
        for home in ["", "~", "~/"] {
            page.picks.far.folder = home.to_owned();
            assert_eq!(page.place_words(), ("home folder", "lab-pc".to_owned()), "{home:?}");
        }
        page.picks.far.folder = "~/bench".to_owned();
        assert_eq!(
            (page.place_words().0, page.whole_place()),
            ("bench", "~/bench on ann@lab-pc.example.org".to_owned())
        );
    }
}
