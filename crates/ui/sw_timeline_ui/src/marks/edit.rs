//! The editor of a marker (TL-377): a strip at the marker's time under the ruler with its kind and its name. It is no
//! window: the lanes stay as they are, and a click beside it leaves it open. Enter sets the marker, Esc leaves.

use super::aim::Aim;
use super::calls::{Call, send};
use super::pin::line;
use super::{Places, along, look};
use egui::{Area, Context, Event, Id, Key, Modifiers, Order, Popup, Pos2, Rect, Role, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};
use eventfull_timeline::theme::Theme;
use eventfull_view::{Orientation, ViewState, Viewport};
use sw_api::sw_view_api::MARKER_NAME_MAX;
use sw_api_types::{EntryRef, MarkerKind};
use sw_capture::Tick;
use sw_panels::{Api, Started};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tokens};
use ww_api::prelude::MaxLen;

/// The kinds a person gives a marker, in the order they show.
pub(super) const KINDS: [MarkerKind; 4] = [MarkerKind::Note, MarkerKind::Flag, MarkerKind::Bookmark, MarkerKind::Issue];
/// What the editor's field is to a screen reader.
pub const MARKER_NAME: &str = "Marker's name";
/// What the button that sets the marker is to a screen reader; Enter does the same.
pub const MARKER_SET: &str = "Set the marker";
/// What the button that leaves the editor is to a screen reader; Esc does the same.
pub const MARKER_LEAVE: &str = "Leave the marker";

/// The side of a kind's button, in points.
const KIND_PX: f32 = 22.0;
/// The width of the name's field, in points.
const NAME_PX: f32 = 180.0;
/// What a notice of a change not made is headed.
const NOT_CHANGED: &str = "The marker did not change";
/// Why nothing is sent.
const NO_SESSION: &str = "No session answers here";
/// Why a second one waits.
const IS_SENT: &str = "The marker is being set";

/// What the editor makes.
#[derive(Debug, Clone, PartialEq)]
enum Of {
    /// A new marker there.
    New(Aim),
    /// Another name of this one, which has this one now.
    Name { marker: EntryRef, was: String },
}

/// The editor while it is open.
#[derive(Debug)]
struct Strip {
    of: Of,
    /// The time it stands at.
    at: Option<Tick>,
    kind: MarkerKind,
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

/// The editor and what of it and of the markers' menus is on its way to the session.
#[derive(Default)]
pub(super) struct Editing {
    strip: Option<Strip>,
    /// What waits to be sent: at most one of the editor and one of a menu in a frame.
    placing: Option<Call>,
    change: Option<Call>,
    placed: Started<()>,
    changed: Started<()>,
}

impl Editing {
    /// Opens the editor for a new marker at `aim`; one open for a new marker moves there with what was typed.
    pub(super) fn open(&mut self, aim: Aim) {
        let at = aim.at;
        match &mut self.strip {
            Some(strip) if matches!(strip.of, Of::New(_)) => {
                strip.of = Of::New(aim);
                strip.at = at;
                strip.wants_keys = true;
            }
            strip => {
                *strip = Some(Strip {
                    of: Of::New(aim),
                    at,
                    kind: MarkerKind::Note,
                    name: String::new(),
                    refused: None,
                    wants_keys: true,
                });
            }
        }
    }

    /// Opens the editor for another name of `marker`, which is of `kind`, called `was` and starts `at`.
    pub(super) fn rename(&mut self, marker: EntryRef, (kind, was, at): (MarkerKind, &str, Tick)) {
        self.strip = Some(Strip {
            of: Of::Name { marker, was: was.to_owned() },
            at: Some(at),
            kind,
            name: was.to_owned(),
            refused: None,
            wants_keys: true,
        });
    }

    /// Sends `call` of a marker's menu with the next frame.
    pub(super) fn change(&mut self, call: Call) {
        self.change = Some(call);
    }

    /// Sends what waits over `api` and takes the answers; never blocks.
    pub(super) fn pump(&mut self, ctx: &Context, api: Option<&Api>) {
        if let Some(call) = self.placing.take()
            && let Err(why) = start(&mut self.placed, api, call)
        {
            self.refuse(ctx, why);
        }
        if let Some(call) = self.change.take()
            && let Err(why) = start(&mut self.changed, api, call)
        {
            sw_panels::notice::raise(ctx, NOT_CHANGED, why);
        }
        for done in self.placed.poll() {
            match done {
                Ok(()) => self.strip = None,
                Err(why) => self.refuse(ctx, why.to_string()),
            }
        }
        for why in self.changed.poll().into_iter().filter_map(Result::err) {
            sw_panels::notice::raise(ctx, NOT_CHANGED, why.to_string());
        }
        if !self.placed.is_empty() || !self.changed.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Says `why` the marker was not set: in the editor, or in a notice once the person left it.
    fn refuse(&mut self, ctx: &Context, why: String) {
        match &mut self.strip {
            Some(strip) => {
                strip.refused = Some(why);
                strip.wants_keys = true;
            }
            None => sw_panels::notice::raise(ctx, "The marker was not set", why),
        }
        ctx.request_repaint();
    }

    /// Leaves the open editor at Esc: see [takes_escape].
    pub(super) fn escape(&mut self, ui: &Ui) {
        if self.strip.is_some() && takes_escape(ui, field_id(ui)) {
            self.strip = None;
        }
    }

    /// Draws the editor at its time on `places` of `view` and takes what the person does in it.
    pub(super) fn show(&mut self, ui: &Ui, theme: &Theme, view: &ViewState, places: &Places) {
        let is_sent = self.placing.is_some() || !self.placed.is_empty();
        let Some(strip) = &mut self.strip else { return };
        let px = strip.at.and_then(|at| place(view, places, at));
        if let Some(px) = px {
            let painter = ui.painter().with_clip_rect(places.ruler.union(places.lanes).intersect(ui.clip_rect()));
            line(&painter, theme, (places, px));
        }
        let (ruler, px) = (places.ruler, px.unwrap_or(0.0));
        let at: Pos2 = match places.orientation {
            Orientation::Horizontal => pos2(ruler.left() + px, ruler.bottom()),
            Orientation::Vertical => pos2(ruler.right(), ruler.top() + px),
        };
        let field = field_id(ui);
        // a layer of its own, so the lanes under it take no click and show no card
        let area = Area::new(ui.scope_id().with("sw-marker-editor"))
            .order(Order::Foreground)
            .fixed_pos(at)
            .constrain_to(places.ruler.union(places.lanes));
        let shown = area.show(ui.ctx(), |ui| {
            let frame = egui::Frame::popup(ui.style()).show(ui, |ui| strip.contents(ui, theme, (field, is_sent)));
            frame.inner
        });
        match shown.inner {
            Some(End::Set) => {
                self.placing = strip.call();
                strip.refused = None;
                ui.ctx().request_repaint();
            }
            Some(End::Left) => {
                self.strip = None;
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }
}

/// Starts `call` on `api` among `calls`.
fn start(calls: &mut Started<()>, api: Option<&Api>, call: Call) -> Result<(), String> {
    let api = api.ok_or_else(|| NO_SESSION.to_owned())?;
    let started = calls.start(|| sw_panels::spawn(api, "timeline.marker", |caller| send(caller, call)));
    started.map_err(|full| full.to_string())
}

/// Takes Esc for the open editor whose field is `field`, unless another field or a menu has it; whether it was pressed.
/// Called before the timeline draws, which would clear the selection with it.
pub(crate) fn takes_escape(ui: &Ui, field: Id) -> bool {
    let ctx = ui.ctx();
    if Popup::is_any_open(ctx) {
        return false;
    }
    // egui takes the focus from a field at Esc before the frame begins
    let is_other = ctx.memory(|memory| memory.focused()).is_some_and(|focused| focused != field);
    !is_other && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
}

/// The id of the name's field of the timeline in `ui`.
fn field_id(ui: &Ui) -> Id {
    ui.scope_id().with("sw-marker-name")
}

/// How far along the ruler `at` shows, held to its ends; `None` when that does not read.
fn place(view: &ViewState, places: &Places, at: Tick) -> Option<f32> {
    let len = along(places.ruler.size().to_pos2(), places.orientation);
    let px = view.px_at_tick(at, Viewport::new(f64::from(len))?).ok()?;
    Some((px as f32).clamp(0.0, len))
}

/// Why `name` is no marker's, if it is not.
fn why_not(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        Some("Type a name first".to_owned())
    } else if name.len() > MARKER_NAME_MAX {
        Some(format!("A name has at most {MARKER_NAME_MAX} bytes, this one {}", name.len()))
    } else {
        None
    }
}

/// The kind `by` places after `kind` among [KINDS], round at the ends.
fn step(kind: MarkerKind, by: usize) -> MarkerKind {
    let now = KINDS.iter().position(|one| *one == kind).unwrap_or(0);
    KINDS.iter().copied().cycle().nth(now + by).unwrap_or(kind)
}

impl Strip {
    /// What sets the marker as it says now; `None` while the name is none.
    fn call(&self) -> Option<Call> {
        let name = MaxLen::new(self.name.trim().to_owned()).ok().filter(|name| !name.is_empty())?;
        Some(match &self.of {
            Of::New(aim) => Call::Put { target: aim.target.clone(), name, kind: self.kind },
            Of::Name { marker, .. } => Call::Rename { marker: *marker, name },
        })
    }

    /// Draws the editor, its name in the field `field`; how it ended, if it did. While it `is_sent` it takes nothing.
    fn contents(&mut self, ui: &mut Ui, theme: &Theme, (field, is_sent): (Id, bool)) -> Option<End> {
        let mut end = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = Tokens::of_ui(ui).space.s;
            if matches!(self.of, Of::New(_)) {
                for kind in KINDS {
                    if self.kind_button(ui, theme, kind) {
                        self.kind = kind;
                        self.wants_keys = true;
                    }
                }
            }
            let is_entered = self.name_field(ui, field);
            let why = is_sent.then(|| IS_SENT.to_owned()).or_else(|| why_not(&self.name));
            if is_entered {
                // a field lets go of the keys at Enter
                self.wants_keys = true;
                if why.is_none() {
                    end = Some(End::Set);
                }
            }
            end = self.end_buttons(ui, why).or(end);
        });
        let what = match &self.of {
            Of::New(aim) => format!("{} {}", look::word(self.kind), aim.what),
            Of::Name { was, .. } => format!("Another name for {was}"),
        };
        ui.colored_label(theme.colors.ink3, what);
        if let Some(refused) = &self.refused {
            ui.colored_label(theme.colors.error, refused);
        }
        end
    }

    /// The buttons that set the marker, off with the reason `why` it cannot be, and that leave; how one ended the editor.
    fn end_buttons(&self, ui: &mut Ui, why: Option<String>) -> Option<End> {
        let does = match &self.of {
            Of::New(aim) => format!("Puts the marker {}. Enter does the same", aim.what),
            Of::Name { was, .. } => format!("Gives the marker \"{was}\" this name. Enter does the same"),
        };
        let set = ui.add(ActionButton::icon(ph::CHECK, MARKER_SET, does).disabled_because(why));
        let leave = ui.add(ActionButton::icon(ph::X, MARKER_LEAVE, "Changes nothing. Esc does the same"));
        if leave.clicked() {
            return Some(End::Left);
        }
        set.clicked().then_some(End::Set)
    }

    /// The button of `kind` with its shape; whether it was clicked.
    fn kind_button(&self, ui: &mut Ui, theme: &Theme, kind: MarkerKind) -> bool {
        let is_on = self.kind == kind;
        let (rect, response) = ui.allocate_exact_size(vec2(KIND_PX, KIND_PX), Sense::click());
        let word = look::word(kind);
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_on, word));
        let (painter, corner) = (ui.painter(), theme.sizes.corner_px);
        if is_on {
            painter.rect_filled(rect, corner, theme.colors.wash);
        } else if response.hovered() {
            painter.rect_filled(rect, corner, theme.colors.raised);
        }
        if is_on || response.has_focus() {
            let edge = Stroke::new(theme.sizes.emphasis_px, theme.colors.accent);
            painter.line_segment([rect.left_bottom(), rect.right_bottom()], edge);
        }
        let shape = Rect::from_center_size(rect.center(), egui::Vec2::splat(look::GLYPH_PX));
        look::glyph(painter, theme, shape, kind);
        response
            .on_hover_text(format!("Makes it a {word}. Up and Down in the name step through the kinds"))
            .clicked()
    }

    /// The field of the name; whether Enter ended it. Up and Down in it step through the kinds of a new marker.
    fn name_field(&mut self, ui: &mut Ui, id: Id) -> bool {
        if matches!(self.of, Of::New(_)) && ui.memory(|memory| memory.has_focus(id)) {
            let steps = [(Key::ArrowDown, 1), (Key::ArrowUp, KINDS.len() - 1)];
            for (key, by) in steps {
                if ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                    self.kind = step(self.kind, by);
                }
            }
        }
        let hint = format!("{}'s name", look::word(self.kind));
        let field = TextEdit::singleline(&mut self.name).id(id).hint_text(hint).desired_width(NAME_PX);
        let response = ui.add(field);
        ui.ctx().accesskit_node_builder(id, |node| node.set_label(MARKER_NAME));
        let is_enter = |event: &Event| matches!(event, Event::Key { key: Key::Enter, pressed: true, .. });
        let is_entered = response.lost_focus() && ui.input(|input| input.events.iter().any(is_enter));
        if self.wants_keys {
            response.request_focus();
            self.wants_keys = !response.has_focus();
        }
        response.on_hover_text(format!("What the marker is called, at most {MARKER_NAME_MAX} bytes. Enter sets it, Esc leaves"));
        is_entered
    }
}

#[cfg(test)]
mod tests {
    use super::{KINDS, step, why_not};
    use sw_api_types::MarkerKind;

    #[test]
    fn up_and_down_go_through_the_kinds_and_round() {
        let down: Vec<MarkerKind> = (0..KINDS.len()).map(|by| step(MarkerKind::Note, by)).collect();
        assert_eq!(down, KINDS);
        assert_eq!(step(MarkerKind::Issue, 1), MarkerKind::Note);
        assert_eq!(step(MarkerKind::Note, KINDS.len() - 1), MarkerKind::Issue);
    }

    #[test]
    fn a_blank_name_and_one_too_long_are_told() {
        assert_eq!(why_not(" boot "), None);
        assert!(why_not("  ").is_some());
        assert!(why_not(&"x".repeat(64)).is_none());
        assert!(why_not(&"x".repeat(65)).is_some_and(|why| why.contains("64")));
    }
}
