//! The bar over a chart: one row of groups of buttons, whatever stands under it (DATA-5).
//!
//! The one who has a chart says what its [groups](Group) are, [bar] draws them, and the tool that was clicked goes back to
//! it. What cannot be used now stays, off, and says why. With less room the texts go first, then whole groups fold into a
//! button each that opens them as a menu: see [Level].

mod item;
mod opener;
pub mod picture;
pub(crate) mod spot;

pub use item::{Act, Fold, Group, Item, Level, Tool};
pub(crate) use opener::{opens, opens_to};

use egui::{Button, Popup, Stroke, Ui};
use ve_theme::segments::{self, Segment, Segments};
use ve_theme::{Tip, Tokens};

/// How high the bar is, in points.
const HEIGHT: f32 = 28.0;
/// The narrowest the menu of a folded group is, in points.
const WIDTH: f32 = 200.0;
/// What the width of the bar may be off by, in points: a gap that is as wide as the room would break the row.
const SLACK: f32 = 1.0;

/// Draws `groups` in one row as wide as `ui`; the tool that was clicked. `menu` draws what the tool of a menu opens.
///
/// Groups that stand at the end lie at the right edge, whatever is before them, so nothing there moves.
pub fn bar(ui: &mut Ui, id: &str, groups: &[Group], menu: &mut dyn FnMut(&mut Ui, Tool)) -> Option<Tool> {
    let tokens = Tokens::of_ui(ui);
    let room = ui.available_width() - SLACK;
    let (level, width) = fitting(room, |level| groups.iter().map(|group| piece(id, group, level).measure(ui.painter()).x).sum());
    let mut gap = Some((room - width).max(0.0));
    let mut clicked = None;
    let line = Stroke::new(tokens.stroke.thin, tokens.colors.line);
    segments::strip(ui, HEIGHT, (tokens.colors.surface, line), |ui| {
        for group in groups {
            let mut piece = piece(id, group, level);
            if let Some(gap) = gap.take_if(|_| group.is_at_end) {
                ui.add_space(gap);
                piece = piece.left_line();
            }
            let out = piece.show(ui);
            if group.is_folded(level) {
                if let Some(button) = out.segment(&Tool::Folded) {
                    Popup::menu(button).show(|ui| lines(ui, &group.items, menu, &mut clicked));
                }
                continue;
            }
            for item in group.items.iter().filter(|item| item.act == Act::Menu && item.off.is_none()) {
                if let Some(button) = out.segment(&item.tool) {
                    Popup::menu(button).show(|ui| menu(ui, item.tool));
                }
            }
            // a menu opens by itself
            let picked = out.picked.filter(|tool| group.items.iter().any(|item| item.tool == *tool && item.act != Act::Menu));
            clicked = picked.or(clicked);
        }
    });
    clicked
}

/// The first level whose width is within `room`, and that width; the last level where none is.
fn fitting(room: f32, width: impl Fn(Level) -> f32) -> (Level, f32) {
    let mut last = (Level::Texts, 0.0);
    for level in Level::ALL {
        last = (level, width(level));
        if last.1 <= room {
            break;
        }
    }
    last
}

/// `group` of the bar `id` as the piece that `level` makes of it.
fn piece(id: &str, group: &Group, level: Level) -> Segments<Tool> {
    let mut piece = Segments::new(("chart-controls", id, group.id)).in_bar(HEIGHT);
    if let Some(fold) = group.fold.as_ref().filter(|_| group.is_folded(level)) {
        return piece.menus([(Tool::Folded, Segment::picture(fold.picture, fold.name, fold.about))]);
    }
    for section in group.items.chunk_by(|a, b| a.act.is_like(b.act)) {
        let segments = section.iter().map(|item| (item.tool, segment(item, level)));
        piece = match section.first().map(|item| item.act) {
            Some(Act::Toggle(_)) => {
                let on = section.iter().map(|item| item.act.is_on());
                piece.toggles(segments.zip(on).map(|((tool, segment), is_on)| (tool, segment, is_on)))
            }
            Some(Act::Choice(_)) => {
                let picked = section.iter().find(|item| item.act.is_on());
                piece.choice(&picked.map_or(Tool::Folded, |item| item.tool), segments)
            }
            Some(Act::Press) => piece.actions(segments),
            Some(Act::Menu) => piece.menus(segments),
            None => piece,
        };
    }
    piece
}

/// `item` as the bar shows it at `level`.
fn segment(item: &Item, level: Level) -> Segment {
    let about = item.about.as_str();
    let segment = match item.text.as_ref().filter(|_| item.keeps_text || level == Level::Texts) {
        Some(text) => Segment::text(text.as_str(), about).with_picture(item.picture).named(item.name.as_str()),
        None => Segment::picture(item.picture, item.name.as_str(), about),
    };
    let segment = match &item.holds {
        Some(text) if item.keeps_text => segment.holding(text.as_str()),
        _ => segment,
    };
    segment.off_because(item.off.as_deref())
}

/// `items` as the lines of a menu. The one clicked goes to `clicked`.
fn lines(ui: &mut Ui, items: &[Item], menu: &mut dyn FnMut(&mut Ui, Tool), clicked: &mut Option<Tool>) {
    ui.set_min_width(WIDTH);
    for item in items {
        let tip = Tip::new(item.name.as_str()).text(item.about.as_str()).off_because(item.off.as_deref());
        if item.act == Act::Menu {
            let name = match &item.text {
                Some(text) if !item.keeps_text && *text != item.name => format!("{}: {text}", item.name),
                _ => item.name.clone(),
            };
            // spirit-level: allow(ui-disabled-without-reason) the tip shown on it says why, by off_because
            let button = ui.add_enabled_ui(item.off.is_none(), |ui| ui.menu_button(name, |ui| menu(ui, item.tool)).response);
            tip.show(button.inner);
            continue;
        }
        // spirit-level: allow(ui-disabled-without-reason) the tip shown on it says why, by off_because
        let line = ui.add_enabled(item.off.is_none(), Button::selectable(item.act.is_on(), item.name.as_str()));
        if tip.show(line).clicked() {
            *clicked = Some(item.tool);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bar that is 400 points wide with its texts, 300 without them, and 50 less with each group that folds.
    fn width(level: Level) -> f32 {
        match level {
            Level::Texts => 400.0,
            Level::Pictures => 300.0,
            Level::Heights => 250.0,
            Level::Sides => 200.0,
            Level::Case => 150.0,
        }
    }

    #[test]
    fn the_bar_drops_its_texts_before_it_folds_a_group() {
        assert_eq!(fitting(500.0, width), (Level::Texts, 400.0));
        assert_eq!(fitting(399.0, width), (Level::Pictures, 300.0));
        assert_eq!(fitting(299.0, width), (Level::Heights, 250.0));
        assert_eq!(fitting(200.0, width), (Level::Sides, 200.0));
    }

    #[test]
    fn a_bar_that_never_fits_folds_all_it_can() {
        assert_eq!(fitting(20.0, width), (Level::Case, 150.0));
    }

    #[test]
    fn a_group_folds_from_its_own_level_on() {
        let fold = Fold {
            name: "Heights",
            picture: picture::STACK,
            about: "",
            from: Level::Heights,
        };
        let group = Group::new("heights", Vec::new()).folds(fold);
        assert!(!group.is_folded(Level::Pictures));
        assert!(group.is_folded(Level::Heights));
        assert!(group.is_folded(Level::Case));
        assert!(!Group::new("view", Vec::new()).is_folded(Level::Case), "one without a fold stays");
    }
}
