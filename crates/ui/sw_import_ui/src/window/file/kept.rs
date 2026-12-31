//! What a file is that the project keeps as it is, in words.

use egui::Ui;
use sw_modules::Kept;
use ve_theme::Tone;
use ve_theme::props::{hint, notice};

/// Says what the file of `size` is and what the project does with it. Only one that nothing shows is worth a warning.
pub(super) fn show(ui: &mut Ui, kept: Kept, size: &str) {
    match kept {
        Kept::Shown(viewer) => {
            hint(ui, format!("A {}, {size}. The project keeps it as it is and shows it.", viewer.holds));
        }
        Kept::NotDrawn(format) => {
            let text = format!(
                "A {format} picture, {size}. The project keeps it as it is but can't draw this format: its bytes can be looked at."
            );
            notice(ui, Tone::Warn, text);
        }
        Kept::Unknown => {}
    }
}

/// Why a file that no reader takes makes no tables, without a full stop.
pub(super) fn no_tables(kept: Kept) -> String {
    match kept {
        Kept::Shown(viewer) => format!("It holds a {}, no tables", viewer.holds),
        Kept::NotDrawn(_) => "It holds a picture, no tables".to_owned(),
        Kept::Unknown => "No reader takes this file".to_owned(),
    }
}
