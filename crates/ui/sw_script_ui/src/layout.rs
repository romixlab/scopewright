//! The layout as text (PLAT-9): the tree of windows, splits, tabs and tiles in the editor of the scripts. An error stands at
//! its line, and the layout stays as it is until the person applies a text without one.
//!
//! The saved layout keeps that the tile is open, never its text: that would hold itself.

use crate::editor::{Document, Editor};
use crate::tile;
use crate::view::Fault;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api::sw_layouts_api::{LAYOUT_TEXT_MAX, LayoutText as _, LayoutTextErrorOwned, LayoutTextSetOwned, Layouts as _};
use sw_commands::Commands;
use sw_panels::{Api, Started, WidgetKind};
use sw_script_api::TextPlace;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{ActionButton, Tone, UiExt as _};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The widget's kind in a layout.
pub const LAYOUT_TEXT: &str = "layout-text";

const TITLE: &str = "Layout as text";

/// Why a button waits.
const WAITS: &str = "the last request has no answer yet";

inventory::submit!(WidgetInfo {
    base_title: TITLE,
    group_path: "",
    tags: &["layout", "text", "kdl", "tiles", "windows", "monitors", "tree"],
    spawn_fn: || Box::new(LayoutTextWidget::default()),
});

inventory::submit!(WidgetKind {
    kind: LAYOUT_TEXT,
    about: "The layout of now as one text to edit: its windows, splits, tabs and tiles",
    traits: &[],
    spawn: |_source| Box::new(LayoutTextWidget::default()),
});

/// The tile.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutTextWidget {
    #[serde(skip)]
    tile: Option<Tile>,
    #[serde(skip)]
    home: sw_panels::Home,
}

/// A window on a thread of its own takes its tiles along; the web has one thread and its promises stay on it.
#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<LayoutTextWidget>();
};

#[typetag::serde]
impl Widget for LayoutTextWidget {
    fn init(&mut self, cx: &Context) {
        (self.home, self.tile) = tile::opened(cx, Tile::new);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        TITLE.into()
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        sw_panels::show(self.tile.as_mut(), ui, Tile::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The windows, splits, tabs and tiles of now as one text. Edit it and apply it: the tiles change once.".to_owned(),
            ..FrameSpec::default()
        }
    }
}

type Reply<T> = Result<T, CallError<LayoutTextErrorOwned>>;

/// What becomes of the text a read brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Take {
    /// It is shown, whatever the person typed.
    Anew,
    /// It is shown when the layout changed and the person typed nothing.
    Changed,
    /// It says what the layout is after the text shown was applied, whose comments and order stay.
    Known,
}

/// A way from the layout that a text made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// To the one before.
    Undo,
    /// To the one before the first text.
    Back,
}

impl Way {
    /// The command that goes it.
    fn command(self) -> &'static str {
        match self {
            Self::Undo => "layouts.text.undo",
            Self::Back => "layouts.text.back",
        }
    }

    /// What to say once it is gone.
    fn said(self) -> &'static str {
        match self {
            Self::Undo => "Undone",
            Self::Back => "This is the layout as it came",
        }
    }
}

/// What an answer brought.
enum Done {
    Read(Take, Reply<String>),
    /// What is wrong with a text.
    Checked(String, Reply<()>),
    /// The text that was applied.
    Applied(String, Reply<LayoutTextSetOwned>),
    /// The layout is another one again.
    Left(Way, Reply<()>),
}

/// The text in the editor.
#[derive(Default)]
struct Page {
    text: String,
    /// The text that the layout shown is from.
    shown: String,
    /// The layout as it was read last.
    known: String,
    /// The text checked last.
    checked: String,
    fault: Option<Fault>,
}

impl Document for Page {
    fn name(&self) -> &'static str {
        "Layout text"
    }

    fn text(&self) -> &str {
        &self.text
    }

    fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    fn faults(&self) -> Vec<Fault> {
        self.fault.iter().cloned().collect()
    }
}

impl Page {
    fn is_edited(&self) -> bool {
        self.text != self.shown
    }

    /// Takes the layout as `text` from a read.
    fn take(&mut self, take: Take, text: String) {
        let is_shown = match take {
            Take::Anew => true,
            Take::Changed => text != self.known && !self.is_edited(),
            Take::Known => false,
        };
        self.known = text;
        if is_shown {
            self.text.clone_from(&self.known);
            self.shown.clone_from(&self.known);
            self.checked.clone_from(&self.known);
            self.fault = None;
        }
    }

    /// Takes what a check of `text` said; why it could not be made.
    fn check(&mut self, text: String, reply: Reply<()>) -> Option<String> {
        let (fault, failed) = match reply {
            Ok(()) => (None, None),
            Err(CallError::Api(LayoutTextErrorOwned::Wrong { line, column, why })) => (Some(fault(line, column, &why)), None),
            Err(other) => (None, Some(format!("The text is not checked: {other}"))),
        };
        if text == self.text {
            self.fault = fault;
        }
        self.checked = text;
        failed
    }

    /// Why the text cannot be applied now.
    fn why_not(&self) -> Option<String> {
        if !self.is_edited() {
            return Some("the text says what shows now".to_owned());
        }
        if self.text.len() > LAYOUT_TEXT_MAX {
            return Some("the text is longer than a layout may be".to_owned());
        }
        if self.checked != self.text {
            return Some("the text is being checked".to_owned());
        }
        let at = self.fault.as_ref()?.at?;
        Some(format!("line {} has an error", at.line))
    }
}

fn fault(line: u32, column: u32, why: &str) -> Fault {
    Fault {
        at: Some(TextPlace { line, column }),
        message: why.to_owned(),
        is_error: true,
    }
}

/// The tile over the session's commands.
struct Tile {
    api: Api,
    commands: Commands,
    calls: Started<Done>,
    editor: Editor,
    page: Page,
    /// Whether the layout was asked for.
    is_read: bool,
    /// Whether a check is under way.
    is_checking: bool,
    /// Whether a change of the layout is under way.
    is_changing: bool,
    /// Whether the pointer was over the tile.
    is_under_pointer: bool,
    /// What the last request came to.
    last: Option<Result<String, String>>,
}

impl Tile {
    fn new(api: Api, commands: Commands) -> Self {
        Self {
            api,
            commands,
            calls: Started::new(),
            editor: Editor::default(),
            page: Page::default(),
            is_read: false,
            is_checking: false,
            is_changing: false,
            is_under_pointer: false,
            last: None,
        }
    }

    fn ui(&mut self, ui: &mut Ui) {
        self.poll();
        let was_under_pointer = self.is_under_pointer;
        self.is_under_pointer = ui.rect_contains_pointer(ui.max_rect());
        if !self.is_read {
            self.is_read = self.read(Take::Anew);
        } else if self.is_under_pointer && !was_under_pointer && !self.is_changing {
            // the person moved tiles elsewhere meanwhile
            self.read(Take::Changed);
        }
        self.strip(ui);
        sw_panels::outcome(ui, self.last.as_ref());
        self.editor.ui(ui, &mut self.page, (None, None));
        self.check();
    }

    fn poll(&mut self) {
        for answer in self.calls.poll() {
            match answer {
                Ok(done) => self.take(done),
                Err(failure) => {
                    (self.is_checking, self.is_changing) = (false, false);
                    self.page.checked.clone_from(&self.page.text); // the command that applies it checks it again
                    self.last = Some(Err(format!("The request failed: {failure}")));
                }
            }
        }
    }

    fn take(&mut self, done: Done) {
        match done {
            Done::Read(take, Ok(text)) => self.page.take(take, text),
            Done::Read(_, Err(why)) => self.last = Some(Err(format!("The layout is not read: {why}"))),
            Done::Checked(text, reply) => {
                self.is_checking = false;
                if let Some(why) = self.page.check(text, reply) {
                    self.last = Some(Err(why));
                }
            }
            Done::Applied(text, Ok(set)) => {
                self.is_changing = false;
                self.page.shown = text;
                self.last = Some(Ok(applied(&set)));
                self.read(Take::Known);
            }
            Done::Applied(_, Err(why)) => {
                self.is_changing = false;
                self.last = Some(Err(format!("The layout stays as it is: {why}")));
            }
            Done::Left(way, reply) => {
                self.is_changing = false;
                self.last = Some(reply.map(|()| way.said().to_owned()).map_err(|why| format!("The layout stays as it is: {why}")));
                self.read(Take::Anew);
            }
        }
    }

    /// The buttons above the text.
    fn strip(&mut self, ui: &mut Ui) {
        let waits = self.is_changing.then_some(WAITS);
        let ways = self.commands.layout_text_ways();
        ui.horizontal_wrapped(|ui| {
            let why_not = self.page.why_not();
            let help = "Arranges the windows and tiles as the text says, as one change. The playhead stays where it is.";
            let button = ActionButton::new("Apply", help).primary();
            if ui.add(button.disabled_because(waits.or(why_not.as_deref()))).clicked() {
                self.apply();
            }
            let why = waits.or_else(|| (!ways.undo).then_some("no text changed the layout since"));
            let help = "Takes the last change by a text back";
            if ui.add(ActionButton::new("Undo", help).disabled_because(why)).clicked() {
                self.go(Way::Undo);
            }
            let why = waits.or_else(|| (!ways.back).then_some("no text changed the layout since it came"));
            let help = "Shows the layout as it was before the first text was applied, or as it was loaded. Undo takes this back.";
            if ui.add(ActionButton::new("Back to the layout as it came", help).disabled_because(why)).clicked() {
                self.go(Way::Back);
            }
            let help = "Shows the layout of now in the text. What you typed and did not apply goes.";
            if ui.add(ActionButton::new("Read again", help).disabled_because(waits)).clicked() {
                self.read(Take::Anew);
            }
            if self.page.is_edited() {
                ui.badge("not applied", Tone::Warn, "The text differs from the layout that shows");
            }
        });
    }

    /// Asks for the layout of now; whether it was asked.
    fn read(&mut self, take: Take) -> bool {
        let api = &self.api;
        let started = self.calls.start(|| {
            api.run(Spec::read("layouts.text.get"), move |root, cx| async move {
                let text = root.layouts().text().get(&cx).await;
                Ok(Done::Read(take, text.map(MaxLen::into_inner)))
            })
        });
        started.is_ok()
    }

    /// Has the text checked, once it changed and the last check ended.
    fn check(&mut self) {
        if self.is_checking || self.page.checked == self.page.text {
            return;
        }
        let Ok(text) = MaxLen::<String, LAYOUT_TEXT_MAX>::new(self.page.text.clone()) else {
            return;
        };
        let api = &self.api;
        let started = self.calls.start(|| {
            api.run(Spec::read("layouts.text.check"), move |root, cx| {
                let text = text.clone();
                async move {
                    let checked = root.layouts().text().check(&cx, text.clone()).await;
                    Ok(Done::Checked(text.into_inner(), checked))
                }
            })
        });
        self.is_checking = started.is_ok();
    }

    fn apply(&mut self) {
        let Ok(text) = MaxLen::<String, LAYOUT_TEXT_MAX>::new(self.page.text.clone()) else {
            return;
        };
        let api = &self.api;
        let started = self.calls.start(|| {
            api.run(Spec::command("layouts.text.set"), move |root, cx| {
                let text = text.clone();
                async move {
                    let set = root.layouts().text().set(&cx, text.clone()).await;
                    Ok(Done::Applied(text.into_inner(), set))
                }
            })
        });
        self.is_changing = started.is_ok();
    }

    fn go(&mut self, way: Way) {
        let api = &self.api;
        let started = self.calls.start(|| {
            api.run(Spec::command(way.command()), move |root, cx| async move {
                let gone = match way {
                    Way::Undo => root.layouts().text().undo(&cx).await,
                    Way::Back => root.layouts().text().back(&cx).await,
                };
                Ok(Done::Left(way, gone))
            })
        });
        self.is_changing = started.is_ok();
    }
}

/// What to say of a text that was applied.
fn applied(set: &LayoutTextSetOwned) -> String {
    if set.left_out.is_empty() {
        return "Applied".to_owned();
    }
    let projects: Vec<String> = set.left_out.iter().map(|project| sw_panels::shown(project)).collect();
    format!("Applied. These projects are not open, so their windows are left out: {}", projects.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(page: &mut Page, take: Take, text: &str) {
        page.take(take, text.to_owned());
    }

    #[test]
    fn what_the_person_types_stays_when_the_layout_changes() {
        let mut page = Page::default();
        read(&mut page, Take::Anew, "one");
        assert!(!page.is_edited());
        read(&mut page, Take::Changed, "two");
        assert_eq!(page.text, "two", "nothing was typed");
        page.text.push_str(" // mine");
        read(&mut page, Take::Changed, "three");
        assert_eq!(page.text, "two // mine");
        page.shown.clone_from(&page.text);
        read(&mut page, Take::Known, "four");
        read(&mut page, Take::Changed, "four");
        assert_eq!(page.text, "two // mine", "its comment stays while the layout is what it made");
        read(&mut page, Take::Anew, "five");
        assert_eq!(page.text, "five");
    }

    #[test]
    fn a_text_with_an_error_is_not_applied() {
        let mut page = Page::default();
        read(&mut page, Take::Anew, "one");
        assert_eq!(page.why_not().as_deref(), Some("the text says what shows now"));
        "two".clone_into(&mut page.text);
        assert_eq!(page.why_not().as_deref(), Some("the text is being checked"));
        let why = MaxLen::new("no such word".to_owned()).expect("short");
        let wrong = || Err(CallError::Api(LayoutTextErrorOwned::Wrong { line: 3, column: 1, why: why.clone() }));
        assert_eq!(page.check("two".to_owned(), wrong()), None);
        assert_eq!(page.why_not().as_deref(), Some("line 3 has an error"));
        assert_eq!(page.faults().len(), 1);
        assert_eq!(page.check("two".to_owned(), Ok(())), None);
        assert_eq!(page.why_not(), None);
        assert_eq!(page.faults(), []);
    }

    #[test]
    fn the_saved_layout_holds_no_text() {
        let saved = serde_json::to_value(LayoutTextWidget::default()).expect("it is saved");
        assert_eq!(saved, serde_json::json!({}));
    }
}
