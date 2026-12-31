//! The editor of a row's name (LA-4): a field at the start of the row. It is no window: the lanes stay as they are, and a
//! click beside it leaves it open. Enter sets the name, Esc leaves.

use super::Row;
use egui::{Area, Context, Event, Id, Key, Modifiers, Order, Popup, Pos2, Rect, TextEdit, Ui};
use eventfull_timeline::theme::Theme;
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_session_api::ROW_NAME_MAX;
use sw_api_types::ww_si::Index;
use sw_api_types::ww_si::units::Channel;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::RowAt;
use sw_panels::{Api, Failed, Started};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tokens};
use ww_api::prelude::MaxLen;

/// What the editor's field is to a screen reader.
pub const ROW_NAME: &str = "Row's name";
/// What the button that sets the name is to a screen reader; Enter does the same.
pub const ROW_NAME_SET: &str = "Set the row's name";
/// What the button that leaves the editor is to a screen reader; Esc does the same.
pub const ROW_NAME_LEAVE: &str = "Leave the row's name";

/// The width of the name's field, in points.
const NAME_PX: f32 = 180.0;
/// Why nothing is sent.
const NO_SESSION: &str = "No session answers here";
/// Why a second one waits.
const IS_SENT: &str = "The name is being set";

/// A name for a row; without one it goes back to that of its capture.
type Name = Option<MaxLen<String, ROW_NAME_MAX>>;

/// The editor while it is open.
#[derive(Debug)]
struct Strip {
    lane: LaneTrack,
    channel: Index<Channel, u16>,
    was: Row,
    name: String,
    /// Why the session refused it last.
    refused: Option<String>,
    /// Whether the name is to get the keys.
    wants_keys: bool,
}

/// How a frame of the editor ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Set,
    Left,
}

/// The editor and the name on its way to the session.
#[derive(Default)]
pub(super) struct Naming {
    strip: Option<Strip>,
    waits: Option<(RowAt, Name)>,
    sent: Started<()>,
}

impl Naming {
    /// Opens the editor for another name of the row of `channel` on `lane`, which shows as `was`.
    pub(super) fn open(&mut self, lane: LaneTrack, channel: Index<Channel, u16>, was: &Row) {
        self.strip = Some(Strip {
            lane,
            channel,
            was: was.clone(),
            name: if was.name == was.number { String::new() } else { was.name.clone() },
            refused: None,
            wants_keys: true,
        });
    }

    pub(super) fn is_open(&self) -> bool {
        self.strip.is_some()
    }

    /// The lane and the channel of the row the editor is open for.
    pub(super) fn lane(&self) -> Option<(LaneTrack, Index<Channel, u16>)> {
        self.strip.as_ref().map(|strip| (strip.lane, strip.channel))
    }

    /// Sends what waits over `api` and takes the answers; never blocks.
    pub(super) fn pump(&mut self, ctx: &Context, api: Option<&Api>) {
        if let Some((at, name)) = self.waits.take() {
            let started = api.ok_or_else(|| NO_SESSION.to_owned()).and_then(|api| {
                let call = || sw_panels::spawn(api, "timeline.row_name", |caller| send(caller, at, name));
                self.sent.start(call).map_err(|full| full.to_string())
            });
            if let Err(why) = started {
                self.refuse(ctx, why);
            }
        }
        for done in self.sent.poll() {
            match done {
                Ok(()) => self.strip = None,
                Err(why) => self.refuse(ctx, why.to_string()),
            }
            ctx.request_repaint();
        }
    }

    /// Tells `why` in the editor, or as a notice once that is closed.
    fn refuse(&mut self, ctx: &Context, why: String) {
        match &mut self.strip {
            Some(strip) => {
                strip.refused = Some(why);
                strip.wants_keys = true;
            }
            None => sw_panels::notice::raise(ctx, "The row was not renamed", why),
        }
    }

    /// Takes Esc for the open editor, unless another field or a menu has it. Called before the timeline draws, which
    /// would clear the selection with it.
    pub(super) fn escape(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        if self.strip.is_none() || Popup::is_any_open(ctx) {
            return;
        }
        // egui takes the focus from a field at Esc before the frame begins
        let is_other = ctx.memory(|memory| memory.focused()).is_some_and(|focused| focused != field_id(ui));
        if !is_other && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.strip = None;
        }
    }

    /// Draws the editor at the start `at` of its row, at the start of `lanes` while the row is off screen, and takes what
    /// the person does in it.
    pub(super) fn show(&mut self, ui: &Ui, theme: &Theme, at: Option<Pos2>, lanes: Rect) {
        let is_sent = self.waits.is_some() || !self.sent.is_empty();
        let Some(strip) = &mut self.strip else { return };
        let field = field_id(ui);
        // a layer of its own, so the lanes under it take no click and show no card
        let area = Area::new(ui.scope_id().with("sw-row-name-editor"))
            .order(Order::Foreground)
            .fixed_pos(at.unwrap_or(lanes.min))
            .constrain_to(lanes);
        let shown = area.show(ui.ctx(), |ui| {
            let frame = egui::Frame::popup(ui.style()).show(ui, |ui| strip.contents(ui, theme, (field, is_sent)));
            frame.inner
        });
        let Some(end) = shown.inner else { return };
        match end {
            End::Set => {
                self.waits = strip.wanted().ok().map(|name| ((strip.lane.track, strip.channel), name));
                strip.refused = None;
            }
            End::Left => self.strip = None,
        }
        ui.ctx().request_repaint();
    }
}

/// Calls the row `at` by `name`, as the person at the window.
fn send(api: Caller, (track, channel): RowAt, name: Name) -> impl Future<Output = Result<(), Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        api.session().logic().name_row(&cx, track, channel, name).await.map_err(Failed::from)
    }
}

/// The id of the name's field of the timeline in `ui`.
fn field_id(ui: &Ui) -> Id {
    ui.scope_id().with("sw-row-name")
}

impl Strip {
    /// The name as typed; none, for that of the capture, where the field is empty.
    ///
    /// # Errors
    ///
    /// Why it is no name, for the person.
    fn wanted(&self) -> Result<Name, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return if self.was.is_given {
                Ok(None)
            } else {
                Err("Type a name first".to_owned())
            };
        }
        let too_long = |_| format!("A name has at most {ROW_NAME_MAX} bytes, this one {}", name.len());
        MaxLen::new(name.to_owned()).map(Some).map_err(too_long)
    }

    /// Draws the editor, its name in the field `field`; how it ended, if it did. While it `is_sent` it takes nothing.
    fn contents(&mut self, ui: &mut Ui, theme: &Theme, (field, is_sent): (Id, bool)) -> Option<End> {
        let mut end = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = Tokens::of_ui(ui).space.s;
            let is_entered = self.name_field(ui, field);
            let why = is_sent.then(|| IS_SENT.to_owned()).or_else(|| self.wanted().err());
            if is_entered {
                // a field lets go of the keys at Enter
                self.wants_keys = true;
                if why.is_none() {
                    end = Some(End::Set);
                }
            }
            let does = "Calls the row so in every capture on the lane. Enter does the same";
            if ui.add(ActionButton::icon(ph::CHECK, ROW_NAME_SET, does).disabled_because(why)).clicked() {
                end = Some(End::Set);
            }
            if ui.add(ActionButton::icon(ph::X, ROW_NAME_LEAVE, "Changes nothing. Esc does the same")).clicked() {
                end = Some(End::Left);
            }
        });
        let back = if self.was.is_given {
            "; empty: the name of its capture again"
        } else {
            ""
        };
        ui.colored_label(theme.colors.ink3, format!("Another name for channel {}{back}", self.was.number));
        if let Some(refused) = &self.refused {
            ui.colored_label(theme.colors.error, refused);
        }
        end
    }

    /// The field of the name; whether Enter ended it.
    fn name_field(&mut self, ui: &mut Ui, id: Id) -> bool {
        let field = TextEdit::singleline(&mut self.name).id(id).hint_text(ROW_NAME).desired_width(NAME_PX);
        let response = ui.add(field);
        ui.ctx().accesskit_node_builder(id, |node| node.set_label(ROW_NAME));
        let is_enter = |event: &Event| matches!(event, Event::Key { key: Key::Enter, pressed: true, .. });
        let is_entered = response.lost_focus() && ui.input(|input| input.events.iter().any(is_enter));
        if self.wants_keys {
            response.request_focus();
            self.wants_keys = !response.has_focus();
        }
        response.on_hover_text(format!("What the row is called, at most {ROW_NAME_MAX} bytes. Enter sets it, Esc leaves"));
        is_entered
    }
}
