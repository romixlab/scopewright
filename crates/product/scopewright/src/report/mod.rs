//! The window of a bug report (PLAT-80): what would leave, whole, and the ways out. The app sends nothing by itself: each
//! way out is a click of the person there, or their own command.
//!
//! - [`open`]: any window starts a report, alone or on an area the person drew.
//! - [`Reports`]: the app's end. It draws the window, answers the `reports` commands and carries out what the person
//!   pressed: a file, a file and GitHub's page for a new issue, or the private send to the developers' inbox.
//!
//! One report is open at a time. An agent's draft waits for no answer and opens no second one. What the person wrote
//! outlives the window until it was saved or sent, as long as the app runs.

mod desk;
mod facts;
mod out;
mod own;
#[cfg(not(target_arch = "wasm32"))]
mod private;

use core::time::Duration;
use eframe::egui;
use egui::{Align, CentralPanel, Context, Frame, Layout, Ui, ViewportBuilder, ViewportClass, ViewportCommand, ViewportId};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_across::Across;
use sw_api::sw_report_api::{DraftId, DraftOutcome, ReportError};
use sw_commands::{AreaHold, Commands, ReportAnswer, ReportAsked, ReportDesk, ReportFilled};
use sw_session_ui::{Notice, Picker};
use ve_report_ui::{Outside, Request, Way};
use ve_theme::{ActionButton, Tokens, Tone};
use vhrd_report::Report;

use crate::names::{APP_ID, DISPLAY_NAME};
use desk::{Answered, Ask, Inbox};
pub use facts::ReportFacts;
use out::Work;
use own::Own;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use private::INBOX;

/// Most reports asked for that wait for a frame.
const STARTS_MAX: usize = 8;

/// Most reports the person wrote in and closed that are kept.
const PUT_AWAY_MAX: usize = 8;

/// What closes the window; the tabs have a "Close" of their own.
const CLOSE: &str = "Close the report";

/// The window as it opens, in points.
const WINDOW: egui::Vec2 = egui::vec2(820.0, 860.0);
/// The smallest it works in, in points.
const WINDOW_MIN: egui::Vec2 = egui::vec2(420.0, 320.0);

/// How a report starts.
enum Start {
    /// The person's own, on an area or on none.
    Own(Option<AreaHold>),
    /// The person's own with the note of a crash.
    Crash(String),
    /// One saved before, read only.
    File(PathBuf),
}

/// The reports asked for in any window, until the app's next frame opens them.
#[derive(Default)]
struct Starts(Vec<Start>);

fn start(ctx: &Context, start: Start) {
    Across::of(ctx).change(|Starts(starts)| {
        if starts.len() < STARTS_MAX {
            starts.push(start);
        }
    });
}

/// Opens the report window for the person, on `area` where they drew one. An open report takes the area too.
pub(crate) fn open(ctx: &Context, area: Option<AreaHold>) {
    start(ctx, Start::Own(area));
}

/// Opens the report window with the `note` of a crash in it.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "no launcher watches a page"))]
pub(crate) fn open_crash(ctx: &Context, note: String) {
    start(ctx, Start::Crash(note));
}

/// Shows the saved report `path`, read only.
pub(crate) fn open_file(ctx: &Context, path: PathBuf) {
    start(ctx, Start::File(path));
}

/// What the report window shows.
enum Shown {
    /// The one the person writes.
    Own(Box<Own>),
    /// One from outside, with the name of its file.
    Saved(Outside, String),
}

/// What the reports need of the app in a frame.
pub(crate) struct With<'a> {
    pub(crate) commands: &'a Commands,
    pub(crate) calls: &'a im_promise::Runtime,
    /// What asks for the file to save to; none where the app has no dialogs.
    pub(crate) picker: Option<Arc<dyn Picker>>,
}

/// The folder the files of issues go to, and what shows it to the person.
pub(super) struct Folder {
    pub(super) path: PathBuf,
    pub(super) show: Box<dyn Fn(&Path) -> std::io::Result<()>>,
}

/// The app's end of the reports.
pub(crate) struct Reports {
    inbox: Inbox,
    facts: Box<dyn Fn() -> ReportFacts>,
    /// Where the file of an issue goes; none without a data folder.
    folder: Option<Folder>,
    /// Where a private report goes.
    #[cfg(not(target_arch = "wasm32"))]
    private: private::Private,
    shown: Option<Shown>,
    /// What the person wrote and closed without a way out, or while it was sent, the latest last.
    put_away: Vec<Own>,
    /// The saves and reads on their way.
    works: Vec<Work>,
    /// The number of the report made last.
    serial: u64,
    /// The window opens without the keyboard: an agent asked for it.
    is_quiet: bool,
    /// The window is to come to the front.
    is_raised: bool,
}

impl Reports {
    /// The app's end, and the one to give the session's commands. `build` and `render` are the app's, for its versions.
    pub(crate) fn new(ctx: &Context, render: Option<eframe::egui_wgpu::RenderState>) -> (Self, Arc<dyn ReportDesk>) {
        let (inbox, desk) = Inbox::new(ctx);
        let build = crate::names::build_info();
        let reports = Self {
            inbox,
            facts: Box::new(move || ReportFacts::now(&build, render.as_ref())),
            folder: None,
            #[cfg(not(target_arch = "wasm32"))]
            private: private::Private::new(ctx),
            shown: None,
            put_away: Vec::new(),
            works: Vec::new(),
            serial: 0,
            is_quiet: false,
            is_raised: false,
        };
        (reports, desk)
    }

    /// Reads the facts of the reports to come from `facts`, such as a test's.
    pub(crate) fn use_facts(&mut self, facts: impl Fn() -> ReportFacts + 'static) {
        self.facts = Box::new(facts);
    }

    /// Keeps the file of an issue in the folder `path`, which `show` shows the person then.
    pub(crate) fn use_folder(&mut self, path: PathBuf, show: impl Fn(&Path) -> std::io::Result<()> + 'static) {
        self.folder = Some(Folder { path, show: Box::new(show) });
    }

    /// Lets a private report go to the inbox at `to`, such as a test's on this machine.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn use_inbox(&mut self, to: vhrd_report::Address) {
        self.private.to = Some(to);
    }

    /// Takes what was asked and what is done, and draws the window while a report is open. Called at the end of the main
    /// window's frame. Gives what the main window tells.
    pub(crate) fn frame(&mut self, ctx: &Context, with: &With<'_>) -> Vec<Notice> {
        let mut notices = Vec::new();
        for start in Across::of(ctx).show(ctx, |Starts(starts)| std::mem::take(starts)) {
            if let Err(why) = self.begin(start, with) {
                notices.push(Notice::new(Tone::Warn, why));
            }
        }
        for Ask { asked, answer } in self.inbox.take() {
            self.follow(ctx, asked, (answer, with));
        }
        self.finish_works(ctx, with, &mut notices);
        #[cfg(not(target_arch = "wasm32"))]
        self.finish_sends(with, &mut notices);
        self.window(ctx, with, &mut notices);
        notices
    }

    /// Opens what `start` says.
    fn begin(&mut self, start: Start, with: &With<'_>) -> Result<(), String> {
        match start {
            Start::File(path) => self.read(path, None, with).map_err(|_| "Too many files are read: try again".to_owned()),
            Start::Crash(note) => {
                self.own(None)?.set_crash(&note);
                Ok(())
            }
            Start::Own(area) => self.own(area).map(|_| ()),
        }
    }

    /// The person's report on screen, which now has `area` too: the open one, the one they closed, or a new one.
    fn own(&mut self, area: Option<AreaHold>) -> Result<&mut Own, String> {
        self.is_quiet = false;
        self.is_raised = true;
        let (own, area) = match self.shown.take() {
            Some(Shown::Own(own)) => (own, area),
            Some(Shown::Saved(..)) | None => match self.taken_up(area.is_some()) {
                Some(own) => (Box::new(own), area),
                None => (Box::new(self.made((area.into_iter().collect(), false))), None),
            },
        };
        let Shown::Own(own) = self.shown.insert(Shown::Own(own)) else {
            return Err("The report did not open".to_owned());
        };
        if let Some(area) = area {
            own.add_area(area)?;
        }
        Ok(own)
    }

    /// The report closed last. One that was sent takes no new area: it is there for its receipt.
    fn taken_up(&mut self, has_area: bool) -> Option<Own> {
        let at = self.put_away.iter().rposition(|own| !(has_area && own.is_sent))?;
        Some(self.put_away.remove(at))
    }

    /// A new report on the `areas` of an agent or of the person.
    fn made(&mut self, areas: (Vec<AreaHold>, bool)) -> Own {
        self.serial = self.serial.wrapping_add(1);
        Own::new((self.facts)(), areas, self.serial)
    }

    /// Does what a command `asked`; `answer` gets what came of it, at once or once a file is written or read.
    fn follow(&mut self, ctx: &Context, asked: ReportAsked, (answer, with): (futures_channel::oneshot::Sender<Answered>, &With<'_>)) {
        let now = match asked {
            ReportAsked::Fill(filled) => self.fill(*filled, Duration::try_from_secs_f64(ctx.input(|input| input.time)).unwrap_or_default()),
            ReportAsked::Set { part, on } => match &mut self.shown {
                Some(Shown::Own(own)) => own.draft.switch(&part, on).then_some(ReportAnswer::Done).ok_or(ReportError::UnknownPart),
                Some(Shown::Saved(..)) | None => Err(ReportError::NoneOpen),
            },
            ReportAsked::Save(path) => return self.leave((Way::Save, Some(path.into())), Some(answer), with),
            ReportAsked::Issue => return self.leave((Way::Issue, None), Some(answer), with),
            ReportAsked::Send => return self.leave((Way::Send, None), Some(answer), with),
            ReportAsked::Open(path) => match self.read(path.into(), Some(answer), with) {
                Ok(()) => return,
                Err(answer) => {
                    let _unheard = answer.map(|answer| answer.send(Err(ReportError::Busy)));
                    return;
                }
            },
        };
        ctx.request_repaint();
        // a caller gone meanwhile wants no answer
        let _unheard = answer.send(now);
    }

    /// Shows what an agent filled in at `now`: a new report, or the one it opened before.
    fn fill(&mut self, filled: ReportFilled, now: Duration) -> Answered {
        match &mut self.shown {
            Some(Shown::Own(own)) if own.id == Some(filled.id) => {
                if !own.takes_words(now) {
                    return Err(ReportError::NotNow);
                }
                own.fill(filled, now);
            }
            Some(_) => return Err(ReportError::Busy),
            // the person may write in this one too, and then it needs a place among those they closed
            None if self.put_away.len() >= PUT_AWAY_MAX => return Err(ReportError::Busy),
            None => {
                let mut own = Box::new(self.made((filled.areas.clone(), true)));
                own.fill(filled, now);
                self.is_quiet = true;
                self.shown = Some(Shown::Own(own));
            }
        }
        Ok(ReportAnswer::Done)
    }

    /// Lets the open report leave by `way` for a command of the person: a save goes to the path given.
    fn leave(&mut self, (way, path): (Way, Option<PathBuf>), answer: out::Heard, with: &With<'_>) {
        let ways = self.ways(with);
        let refused = match &mut self.shown {
            Some(Shown::Own(_)) if way == Way::Send && ways.private.is_err() => ReportError::NoInbox,
            Some(Shown::Own(own)) => match own.draft.ask(way, &ways) {
                Ok(request) => return self.carry_out(request, (path, answer), with),
                Err(_) if way == Way::Send && own.is_sent => ReportError::SentAlready,
                Err(_) => ReportError::NotNow,
            },
            Some(Shown::Saved(..)) | None => ReportError::NoneOpen,
        };
        let _unheard = answer.map(|answer| answer.send(Err(refused)));
    }

    /// Keeps that `own` left as the report `out`, unless it is gone since, and tells the session what became of the draft.
    fn became(own: Option<&mut Own>, out: Report, (id, outcome): (Option<DraftId>, DraftOutcome), with: &With<'_>) {
        if let Some(own) = own {
            own.out = Some(out);
        }
        if let Some(id) = id {
            with.commands.report_became(id, outcome);
        }
    }

    /// The report `serial`, on screen or put away.
    fn known(&mut self, serial: u64) -> Option<&mut Own> {
        let shown = match &mut self.shown {
            Some(Shown::Own(own)) => Some(&mut **own),
            Some(Shown::Saved(..)) | None => None,
        };
        shown.into_iter().chain(&mut self.put_away).find(|own| own.serial == serial)
    }

    /// Draws the window while a report is open, and follows what the person does there.
    fn window(&mut self, ctx: &Context, with: &With<'_>, notices: &mut Vec<Notice>) {
        let title = match &self.shown {
            None => return,
            Some(Shown::Own(_)) => format!("Report a bug · {DISPLAY_NAME}"),
            Some(Shown::Saved(_, name)) => format!("{name}, read only · {DISPLAY_NAME}"),
        };
        let id = ViewportId::from_hash_of("sw.report");
        let builder = ViewportBuilder::default()
            .with_title(title)
            .with_app_id(APP_ID)
            .with_inner_size(WINDOW)
            .with_min_inner_size(WINDOW_MIN)
            .with_active(!self.is_quiet);
        let ways = self.ways(with);
        let (mut is_closed, mut request) = (false, None);
        ve_native::show_window(ctx, id, builder, |ui, class| {
            let (closed, asked) = self.content(ui, &ways, class);
            // egui may draw a frame in two passes, and one alone sees the click
            is_closed |= closed;
            request = request.take().or(asked);
        });
        if std::mem::take(&mut self.is_raised) {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        if let Some(request) = request {
            self.carry_out(request, (None, None), with);
            ctx.request_repaint();
        }
        if is_closed {
            self.close(with, notices);
            ctx.request_repaint();
        }
    }

    /// The window's content: whether the person closes it, and what they pressed.
    fn content(&mut self, ui: &mut Ui, ways: &ve_report_ui::Ways, class: ViewportClass) -> (bool, Option<Request>) {
        let mut is_closed = class != ViewportClass::EmbeddedWindow && ui.ctx().input(|input| input.viewport().close_requested());
        let mut request = None;
        let mut draw = |ui: &mut Ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let close =
                    ActionButton::new(CLOSE, "Closes the report. Nothing leaves, and what you wrote is there when you open it again");
                is_closed |= ui.add(close).clicked();
            });
            match &mut self.shown {
                Some(Shown::Own(own)) => request = own.draft.show(ui, ways),
                Some(Shown::Saved(view, _)) => view.show(ui),
                None => {}
            }
        };
        if class == ViewportClass::EmbeddedWindow {
            ui.set_min_size(WINDOW.min(ui.ctx().content_rect().size() * 0.9));
            draw(ui);
        } else {
            let frame = Frame::central_panel(ui.style()).inner_margin(Tokens::of_ui(ui).space.m);
            // spirit-level: allow(egui-panel-api) this egui shows a panel in a Ui with `show`
            CentralPanel::default().frame(frame).show(ui, draw);
        }
        (is_closed, request)
    }

    /// Closes the report. One the person wrote in is put away unless it left the app, and so is one on its way to the
    /// inbox; an agent hears that its draft was closed, and later that it was sent.
    fn close(&mut self, with: &With<'_>, notices: &mut Vec<Notice>) {
        let Some(Shown::Own(mut own)) = self.shown.take() else { return };
        // from here on it is the person's alone
        if let Some(id) = own.id.take() {
            with.commands.report_became(id, DraftOutcome::Closed);
        }
        let is_on_its_way = own.is_on_its_way();
        if is_on_its_way || own.is_unsaved() {
            let kept = if is_on_its_way {
                "Your report is on its way to the inbox. Its receipt number comes here"
            } else if self.put_away.is_empty() {
                "Your report is kept until you quit: Help, Report a bug opens it again"
            } else {
                "Your report is kept until you quit: Help, Report a bug opens it again, and those before it once it is saved or sent"
            };
            self.make_room();
            self.put_away.push(*own);
            notices.push(Notice::new(Tone::Neutral, kept.to_owned()));
        }
    }

    /// Lets the oldest report go that was sent and says nothing new since, when as many are put away as can be.
    fn make_room(&mut self) {
        if self.put_away.len() < PUT_AWAY_MAX {
            return;
        }
        if let Some(oldest) = self.put_away.iter().position(|own| own.is_sent && !own.is_unsaved()) {
            self.put_away.remove(oldest);
        }
    }
}
