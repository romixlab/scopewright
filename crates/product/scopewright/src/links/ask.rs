//! The windows of a link: the field for one, the question about the file it names, and the project that is missing.

use eframe::egui::{self, TextEdit, Ui};
use sw_address::{ADDRESS_MAX, Place, Read};
use ve_theme::{ActionButton, Dialog, DialogOutcome, Tip, Tokens, Tone};

/// The title of the window that asks for a link.
pub const TYPE_TITLE: &str = "Open a link";
/// The title of the question about a file.
pub const AGREE_TITLE: &str = "Open the file this link names?";
/// The title of the window about a missing project.
pub const MISSING_TITLE: &str = "The project of this link is not here";
/// The field for a link, for a screen reader and a test.
pub const LINK_FIELD: &str = "Link";
/// The button that opens the link or the file.
pub const OPEN_IT: &str = "Open";
/// The button that opens nothing.
pub const DONT_OPEN: &str = "Don't open";
/// The button that asks for the project's file.
pub const FIND: &str = "Find the project…";

/// The width of the windows, in points: a path stands on few lines.
const WIDTH: f32 = 520.0;

/// What the person answered.
pub(super) enum Answer {
    /// Nothing is opened.
    Close,
    /// The link they typed.
    Link(Box<Read>),
    /// The link to a shared project they typed.
    Shared(String),
    /// The file is opened.
    Open,
    /// They look for the project.
    Find,
}

/// The answer of a window that closed.
fn answered(outcome: DialogOutcome<Option<Answer>>) -> Answer {
    match outcome {
        DialogOutcome::Answer(answer) => answer.unwrap_or(Answer::Close),
        DialogOutcome::Dismissed => Answer::Close,
    }
}

/// The name of the project of `place`, or its id when the link has no name.
pub(super) fn project_name(place: &Place) -> String {
    if place.name.is_empty() {
        format!("{:032x}", u128::from_be_bytes(place.project.0))
    } else {
        sw_panels::shown(&place.name)
    }
}

/// What the text in the field is.
enum Typed {
    /// A link to a place.
    Place(Box<Read>),
    /// A link to a project shared by another PC (SHR-2).
    Shared,
}

/// The window that asks for a link, while it is open.
#[derive(Default)]
pub(super) struct LinkAsk {
    text: String,
    /// The field had the keyboard once.
    had_focus: bool,
}

impl LinkAsk {
    /// Draws the window; the answer once there is one.
    pub(super) fn ui(&mut self, ctx: &egui::Context) -> Option<Answer> {
        let outcome = Dialog::new("scopewright_open_link", TYPE_TITLE).width(WIDTH).show(ctx, |ui, answers| {
            let read = self.body_ui(ui);
            let why = read.as_ref().err().cloned();
            answers.button(ActionButton::new(DONT_OPEN, "Close this window and open nothing (Esc)"), None);
            let open = ActionButton::new(
                OPEN_IT,
                "Look for the project of the link and show the place. A file is opened only after a question",
            );
            let link = read.ok().map(|typed| match typed {
                Typed::Place(read) => Answer::Link(read),
                Typed::Shared => Answer::Shared(String::new()),
            });
            answers.button(open.primary().disabled_because(why), link);
        })?;
        let mut answer = answered(outcome);
        // taken once the window closes: its buttons are made in every frame
        if let Answer::Shared(link) = &mut answer {
            *link = core::mem::take(&mut self.text);
        }
        Some(answer)
    }

    /// The field and what the link names; the link, or why it is none.
    fn body_ui(&mut self, ui: &mut Ui) -> Result<Typed, String> {
        ui.label(
            "Paste a link to a place in a recording, or one to a project that somebody shares from another PC. Copy link in the menu \
             of a lane or a selection makes the first.",
        );
        ui.add_space(Tokens::of_ui(ui).space.m);
        // one past the limit can be typed, so the refusal shows
        let is_shared = sw_share_ui::is_link(&self.text);
        let field = TextEdit::singleline(&mut self.text)
            .char_limit(ADDRESS_MAX + 1)
            // it holds a secret, which no picture of the window is to show
            .password(is_shared)
            .desired_width(f32::INFINITY)
            .hint_text("scopewright:place?…");
        let field = Tip::new(LINK_FIELD)
            .text("A link that starts with scopewright:place? or with https://scopewright.vhrd.tech/s#")
            .show(ui.add(field));
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, LINK_FIELD));
        if !core::mem::replace(&mut self.had_focus, true) {
            field.request_focus();
        }
        if self.text.trim().is_empty() {
            return Err("Paste a link first".to_owned());
        }
        if is_shared {
            ui.label("It leads to a project on another PC. You are asked before this PC connects to it.");
            return Ok(Typed::Shared);
        }
        let read = sw_address::read(&self.text).map_err(|why| why.to_string());
        match &read {
            Ok(read) => {
                ui.label(format!("It leads into the project {}", project_name(&read.place)));
            }
            Err(why) => {
                ve_theme::props::notice(ui, Tone::Warn, why.as_str());
            }
        }
        read.map(|read| Typed::Place(Box::new(read)))
    }
}

/// The button that looks for the project's file, off for the reason `blocked`.
fn find_button(blocked: Option<&'static str>) -> ActionButton {
    ActionButton::new(FIND, "Pick the project's file yourself. The link is followed once the project is open").disabled_because(blocked)
}

/// Asks whether the file at `path`, which the link to `place` names, is opened. Enter opens nothing: the link may have come
/// while the person typed.
pub(super) fn agree_ui(ctx: &egui::Context, (place, path): (&Place, &str), blocked: Option<&'static str>) -> Option<Answer> {
    let outcome = Dialog::new("scopewright_link_agree", AGREE_TITLE).width(WIDTH).show(ctx, |ui, answers| {
        let space = Tokens::of_ui(ui).space;
        ui.label(format!("The project {} was never opened here. The link says it is this file:", project_name(place)));
        ui.add_space(space.m);
        ui.monospace(sw_panels::shown(path));
        ui.add_space(space.m);
        ui.label("Open it only if you know the file or trust who sent the link.");
        answers.button(ActionButton::new(DONT_OPEN, "Leave the file unread (Esc)"), Some(Answer::Close));
        answers.button(find_button(blocked), Some(Answer::Find));
        answers.button(
            ActionButton::new(OPEN_IT, "Open this file, when it is the link's project, and show the place"),
            Some(Answer::Open),
        );
    })?;
    Some(answered(outcome))
}

/// Says that the project of `place` is not here, and `why` when more is known.
pub(super) fn missing_ui(ctx: &egui::Context, (place, why): (&Place, Option<&str>), blocked: Option<&'static str>) -> Option<Answer> {
    let outcome = Dialog::new("scopewright_link_missing", MISSING_TITLE).width(WIDTH).show(ctx, |ui, answers| {
        ui.label(format!("The link leads into the project {}. It is not open.", project_name(place)));
        ui.label("Open the project's file and the link is followed.");
        if let Some(why) = why {
            ve_theme::props::notice(ui, Tone::Warn, sw_panels::shown(why));
        }
        answers.button(ActionButton::new(DONT_OPEN, "Leave the link (Esc)"), Some(Answer::Close));
        answers.button(find_button(blocked).primary(), Some(Answer::Find));
    })?;
    Some(answered(outcome))
}
