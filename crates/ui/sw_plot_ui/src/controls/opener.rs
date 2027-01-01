//! A button that names what is chosen and opens the menu to choose it.

use egui::{Button, Popup, Role, ScrollArea, TextWrapMode, Ui, WidgetInfo};
use ve_theme::Tip;

/// A button named `name` that says `text` and opens a menu; `off` says why it can't be opened now. One that has no room
/// in its line goes to the next: a combo box would not.
pub(crate) fn opens<R>(
    ui: &mut Ui,
    names: (&str, &str),
    text: &str,
    off: Option<&'static str>,
    menu: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    let height_points = ui.spacing().combo_height;
    opens_to(ui, names, (text, off), height_points, menu)
}

/// As [opens], with a menu up to `height_points` high before it scrolls.
pub(crate) fn opens_to<R>(
    ui: &mut Ui,
    (name, about): (&str, &str),
    (text, off): (&str, Option<&'static str>),
    height_points: f32,
    menu: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    let button = Button::new(format!("{name}: {text}"));
    let button = ui.add_enabled(off.is_none(), button);
    button.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, off.is_none(), name);
        info.current_text_value = Some(text.to_owned());
        info
    });
    let chosen = Popup::menu(&button).show(|ui| {
        ScrollArea::vertical()
            .max_height(height_points)
            // also for a list that came after the menu opened, which is as high as what it had
            .min_scrolled_height(height_points)
            .show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
                menu(ui)
            })
            .inner
    });
    Tip::new(name).value(text).text(about).off_because(off).show(button);
    chosen.and_then(|chosen| chosen.inner)
}
