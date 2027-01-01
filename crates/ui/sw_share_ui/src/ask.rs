//! The question before this PC connects to that of a link: it says what the other side learns, and asks for a name.

use crate::model::Act;
use egui::{Context, TextEdit, Ui};
use sw_share_api::{LinkTextOwned, NAME_MAX};
use ve_theme::{ActionButton, Dialog, DialogOutcome, Tip, Tokens};
use ww_api::prelude::MaxLen;

/// The title of the question.
pub const JOIN_TITLE: &str = "Look at a project of another PC?";
/// The field for the person's name, for a screen reader and a test.
pub const NAME_FIELD: &str = "Your name";
/// The button that connects.
pub const CONNECT: &str = "Ask to look";

/// The width of the window, in points.
const WIDTH: f32 = 520.0;
/// The most characters typed: what the PC of a link takes unless its owner chose otherwise.
const NAME_CHARS_MAX: usize = 32;

/// The question, while it is open.
pub(crate) struct JoinAsk {
    link: LinkTextOwned,
    name: String,
    had_focus: bool,
}

impl JoinAsk {
    /// The question about `link`, with `name` to begin with.
    pub(crate) fn new(link: LinkTextOwned, name: String) -> Self {
        Self { link, name, had_focus: false }
    }

    /// Draws the question; `Some` once it is answered, with the command to send for a yes.
    pub(crate) fn ui(&mut self, ctx: &Context) -> Option<Option<Act>> {
        let outcome = Dialog::new("scopewright_share_join", JOIN_TITLE).width(WIDTH).show(ctx, |ui, answers| {
            let name = self.body_ui(ui);
            answers.button(ActionButton::new("Don't connect", "Close this window; nothing is sent (Esc)"), None);
            let why = name.is_none().then_some("Type the name the owner is to see");
            let ask = ActionButton::new(CONNECT, "Connects to the other PC and asks its owner to let you look");
            let act = name.map(|name| Act::Join(self.link.clone(), name));
            answers.button(ask.primary().disabled_because(why), act);
        })?;
        Some(match outcome {
            DialogOutcome::Answer(act) => act,
            DialogOutcome::Dismissed => None,
        })
    }

    /// The text and the field; the name once one is typed.
    fn body_ui(&mut self, ui: &mut Ui) -> Option<MaxLen<String, NAME_MAX>> {
        ui.label("This link leads to a project that is open on another PC. You see the project and change nothing there.");
        ui.label(
            "Its owner is asked first and sees the name you type here. The other PC may learn your IP address, and so may the relay \
             the link names.",
        );
        ui.label(
            "While you look, the owner sees where you point, what you select and what time you look at, and so do the other guests \
             unless the owner keeps you apart. The timeline has a switch that stops it.",
        );
        ui.label("Connect only if you know who gave you the link.");
        ui.add_space(Tokens::of_ui(ui).space.m);
        let field = TextEdit::singleline(&mut self.name).char_limit(NAME_CHARS_MAX).hint_text("your name");
        let field = Tip::new(NAME_FIELD)
            .text("What the owner of the project and the other guests see of you. Nothing proves it")
            .show(ui.add(field));
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, NAME_FIELD));
        if !core::mem::replace(&mut self.had_focus, true) {
            field.request_focus();
        }
        let name = self.name.trim();
        (!name.is_empty()).then(|| MaxLen::new(name.to_owned()).ok()).flatten()
    }
}
