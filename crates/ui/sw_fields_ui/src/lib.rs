//! A field dragged by its name (TL-383): the payload of egui's drag and drop, the places it can be dropped on, and the same
//! as entries of a menu.
//!
//! Wherever a field has a name on screen, its widget calls [pick_up] and [menu]. Whatever takes one calls [offer] each
//! frame with the room it takes it in: that is the one place where a new target joins. A drop and an entry both come to a
//! [Put], which [Puts] sends as a command of `session.fields`.
//!
//! What is picked up at a device is also its [DeviceItem]: a panel whose parts are unlocked takes that by [offer_item] (DEV-43).

mod item;
mod recorded;

use egui::{Context, CursorIcon, DragAndDrop, Id, Popup, PopupAnchor, Rect, RectAlign, Response, StrokeKind, Tooltip, Ui};
use std::sync::Arc;
use sw_across::{Across, time};
use sw_api::Caller;
use sw_api::sw_api_types::{DataRefOwned, EntryRef, FieldRefOwned, SessionId, TrackId, TrackPair};
use sw_api::sw_session_api::{FieldPlaceOwned, FieldShows, Fields as _, TrackFieldInfoOwned, XyAxis};
use sw_panels::{Api, Failed, Started, notice};
use ve_theme::{Tip, Tokens};
use ww_api::prelude::MaxLen;

pub use item::{DeviceItem, dragged_item, offer_item, refuse_item};
pub use recorded::{DeviceFields, of_recorded, pick_up_item};

/// What a notice of a refusal is headed.
const REFUSED: &str = "The fields stay as they were";
/// Why a column does not go where time is.
pub const COLUMN_HAS_NO_TIME: &str = "A column of a table has no time. Drop it on an axis of the plot of its table.";
/// The entry that shows a field in a lane.
pub const AS_LANE: &str = "Show as a lane";
/// The entries that put a field on an axis.
pub const ON_AXES: [(XyAxis, &str); 2] = [(XyAxis::X, "Put on the X axis"), (XyAxis::Y, "Put on the Y axis")];
/// Most XY views the menu offers.
const XY_VIEWS_MAX: usize = 32;
/// How long an XY view that no longer draws is still offered, in seconds of [time].
const XY_STAYS: f64 = 2.0;

/// What the values of a field are: which views take it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKind {
    /// Numbers of the items of a track, in this unit; empty for plain ones.
    Number(String),
    /// States or texts of the items of a track.
    Words,
    /// The samples of a series.
    Samples,
    /// A column of a table.
    Column,
}

/// A field under the pointer, or the one a menu is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraggedField {
    /// Which it is.
    pub field: FieldRefOwned,
    /// What it is called on screen.
    pub name: String,
    /// What its values are.
    pub kind: FieldKind,
    /// The item of a device it was picked up as; `None` for one picked up as a field.
    pub item: Option<DeviceItem>,
}

impl DraggedField {
    /// The field `info` of `track`, whose lane is called `lane`.
    pub fn of_track(track: TrackId, info: &TrackFieldInfoOwned, lane: &str) -> Self {
        let name = if info.path.is_empty() {
            lane.to_owned()
        } else {
            format!("{lane}: {}", info.path.as_str())
        };
        Self {
            field: FieldRefOwned::Track { track, path: info.path.clone() },
            name,
            kind: if info.shows == FieldShows::Number {
                FieldKind::Number(info.unit.as_str().to_owned())
            } else {
                FieldKind::Words
            },
            item: None,
        }
    }

    /// The samples of the series `track`, whose lane is called `lane`: those of `channel`, from 0, where it has several.
    pub fn of_samples(track: TrackId, lane: &str, channel: Option<u16>) -> Self {
        let path = channel.map(|channel| channel.to_string()).unwrap_or_default();
        Self {
            field: FieldRefOwned::Track {
                track,
                path: MaxLen::new(path).expect("a channel has at most five digits"),
            },
            name: match channel {
                Some(channel) => format!("{lane} · channel {}", u32::from(channel) + 1),
                None => lane.to_owned(),
            },
            kind: FieldKind::Samples,
            item: None,
        }
    }

    /// The column called `column` of `table`; `None` for a name longer than a command takes.
    pub fn of_column(table: &DataRefOwned, column: &str) -> Option<Self> {
        let named = MaxLen::new(column.to_owned()).ok()?;
        Some(Self {
            field: FieldRefOwned::Column { data: table.clone(), column: named },
            name: column.to_owned(),
            kind: FieldKind::Column,
            item: None,
        })
    }

    /// The table and the name of a column; `None` for a field of a track.
    pub fn column(&self) -> Option<(&DataRefOwned, &str)> {
        match &self.field {
            FieldRefOwned::Column { data, column } => Some((data, column.as_str())),
            FieldRefOwned::Track { .. } | FieldRefOwned::Unknown(_) => None,
        }
    }

    /// Its path in the items of its track; `None` for a column.
    pub fn path(&self) -> Option<&str> {
        match &self.field {
            FieldRefOwned::Track { path, .. } => Some(path.as_str()),
            FieldRefOwned::Column { .. } | FieldRefOwned::Unknown(_) => None,
        }
    }

    /// Why no axis of an XY view takes it.
    pub fn off_axis(&self) -> Option<&'static str> {
        self.off_time(Some("It is a state or a text: an axis takes numbers."), None)
    }

    /// Why no lane of its own shows it.
    pub fn off_lane(&self) -> Option<&'static str> {
        self.off_time(None, Some("It is a series of samples: the timeline has its lane already."))
    }

    /// Why a view over time does not take it: a state or a text for the reason `words`, samples for `samples`, a column as it
    /// has no time.
    fn off_time(&self, words: Option<&'static str>, samples: Option<&'static str>) -> Option<&'static str> {
        match self.kind {
            FieldKind::Number(_) => None,
            FieldKind::Words => words,
            FieldKind::Samples => samples,
            FieldKind::Column => Some(COLUMN_HAS_NO_TIME),
        }
    }
}

/// Lets the person drag `field` by the widget `response`, which senses drags, and shows that it can be.
pub fn pick_up(response: &Response, field: impl FnOnce() -> Option<DraggedField>) {
    if response.drag_started()
        && let Some(field) = field()
    {
        DragAndDrop::set_payload(&response.ctx, field);
    }
    if response.dragged() && DragAndDrop::has_payload_of_type::<DraggedField>(&response.ctx) {
        response.ctx.set_cursor_icon(CursorIcon::Grabbing);
    }
}

/// The field under the pointer while one is dragged.
pub fn dragged(ctx: &Context) -> Option<Arc<DraggedField>> {
    DragAndDrop::payload(ctx)
}

/// Offers `rect` to the field that is dragged. It lights up where `takes` is good, and `does` tells what a drop there does.
/// Where it is not, the pointer over it reads why. Gives the field once it is dropped there.
///
/// A new target joins the others by this call alone, with a [Put] of its own.
pub fn offer(ui: &Ui, id: Id, rect: Rect, to: (&str, Result<(), &str>)) -> Option<DraggedField> {
    let field = dragged(ui.ctx())?;
    if !released_on(ui, id, rect, to) {
        return None;
    }
    DragAndDrop::clear_payload(ui.ctx());
    Some(field.as_ref().clone())
}

/// Draws `rect` as a target of what is dragged: lit where `takes` is good, and with what a drop `does` there, or why not,
/// under the pointer. Whether it is let go there.
fn released_on(ui: &Ui, id: Id, rect: Rect, (does, takes): (&str, Result<(), &str>)) -> bool {
    let tokens = Tokens::of_ui(ui);
    if takes.is_ok() {
        ui.painter().rect_filled(rect, tokens.radius.s, tokens.colors.accent.gamma_multiply(0.12));
        let stroke = (tokens.stroke.medium, tokens.colors.accent);
        ui.painter().rect_stroke(rect, tokens.radius.s, stroke, StrokeKind::Inside);
    }
    if !ui.rect_contains_pointer(rect) {
        return false;
    }
    if let Err(why) = takes {
        refused(ui, id, why);
        return false;
    }
    at_pointer(ui, id, does);
    ui.ctx().set_cursor_icon(CursorIcon::Copy);
    ui.input(|input| input.pointer.any_released())
}

/// Says at the pointer why it is over no target.
fn refused(ui: &Ui, id: Id, why: &str) {
    at_pointer(ui, id, &format!("Not here: {why}"));
    ui.ctx().set_cursor_icon(CursorIcon::NoDrop);
}

fn at_pointer(ui: &Ui, id: Id, text: &str) {
    Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, PopupAnchor::Pointer).show(|ui| ui.label(text));
}

/// Where a field goes: a command of `session.fields`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Put {
    /// Into a lane of its own.
    NewLane,
    /// Over the fields of this lane.
    Over(EntryRef),
    /// Into a new lane, over this field.
    With(FieldRefOwned),
    /// On an axis of the XY views bound to this pair.
    Axis(TrackPair, XyAxis),
}

/// An XY view on screen, as it told of itself.
struct OpenXy {
    project: SessionId,
    pair: TrackPair,
    name: String,
    at: f64,
}

/// The XY views of every window that a field can go to.
#[derive(Default)]
struct OpenXys(Vec<OpenXy>);

/// Tells that an XY view of `pair` of `project`, called `name`, is on screen: the menu of a field offers its axes. The view
/// calls it each frame.
pub fn tell_xy(ctx: &Context, project: SessionId, (pair, name): (TrackPair, &str)) {
    let at = time(ctx);
    Across::of(ctx).with(|OpenXys(views): &mut OpenXys| {
        views.retain(|view| at - view.at <= XY_STAYS && (view.project, view.pair) != (project, pair));
        if views.len() < XY_VIEWS_MAX {
            views.push(OpenXy { project, pair, name: name.to_owned(), at });
        }
    });
}

/// The XY views of `project` on screen, by name.
fn xy_views(ctx: &Context, project: SessionId) -> Vec<(TrackPair, String)> {
    let now = time(ctx);
    let mut views: Vec<_> = Across::of(ctx).with(|OpenXys(views): &mut OpenXys| {
        let own = views.iter().filter(|view| view.project == project && now - view.at <= XY_STAYS);
        own.map(|view| (view.pair, view.name.clone())).collect()
    });
    views.sort_by(|a: &(TrackPair, String), b| a.1.cmp(&b.1));
    views
}

/// The entries of a menu that put `field` of `project` where a drag puts it; the one chosen.
pub fn entries(ui: &mut Ui, project: SessionId, field: &DraggedField) -> Option<Put> {
    let mut put = None;
    let off = field.off_lane();
    let lane = ui.add_enabled(off.is_none(), egui::Button::new(AS_LANE));
    let about = format!("Draws {} in a lane of its own on the timeline. Undo takes it back.", field.name);
    if Tip::new(AS_LANE).text(about).off_because(off).show(lane).clicked() {
        put = Some(Put::NewLane);
    }
    let views = xy_views(ui.ctx(), project);
    let none = views
        .is_empty()
        .then_some("No XY view is on screen: open one from the menu of a series lane, Analyse, XY with.");
    let off = field.off_axis().or(none);
    for (axis, label) in ON_AXES {
        if let Some(why) = off {
            let entry = ui.add_enabled(false, egui::Button::new(label));
            Tip::new(label).text("Draws the field in an XY view").off_because(Some(why)).show(entry);
        } else if let [(pair, name)] = views.as_slice() {
            if on_axis(ui, label, name) {
                put = Some(Put::Axis(*pair, axis));
            }
        } else {
            ui.menu_button(label, |ui| {
                for (pair, name) in &views {
                    if on_axis(ui, name, name) {
                        put = Some(Put::Axis(*pair, axis));
                    }
                }
            });
        }
    }
    if put.is_some() {
        Popup::close_all(ui.ctx());
    }
    put
}

/// An entry called `label` for an axis of the XY view `view`; whether it was chosen.
fn on_axis(ui: &mut Ui, label: &str, view: &str) -> bool {
    let entry = ui.button(label);
    let about = format!("Shows the field on this axis of {view}. Undo takes it back.");
    Tip::new(label).text(about).show(entry).clicked()
}

/// The menu of the widget `response` with the name of a track or a field on it, for its `fields`; what was chosen. A click
/// with the second button opens it.
pub fn menu(response: &Response, project: SessionId, fields: &[DraggedField]) -> Option<(DraggedField, Put)> {
    shown_in(Popup::context_menu(response), project, fields)
}

/// [menu], which any click opens: for a widget that a click does nothing else on, so the keyboard reaches it too.
pub fn click_menu(response: &Response, project: SessionId, fields: &[DraggedField]) -> Option<(DraggedField, Put)> {
    if response.secondary_clicked() {
        Popup::open_id(&response.ctx, Popup::default_response_id(response));
    }
    shown_in(Popup::menu(response), project, fields)
}

/// [click_menu] beside `rect`, for a widget in a card that lies over menus.
pub fn menu_beside(response: &Response, rect: Rect, (project, fields): (SessionId, &[DraggedField])) -> Option<(DraggedField, Put)> {
    if response.secondary_clicked() {
        Popup::open_id(&response.ctx, Popup::default_response_id(response));
    }
    shown_in(Popup::menu(response).anchor(rect).align(RectAlign::RIGHT_START), project, fields)
}

fn shown_in(popup: Popup<'_>, project: SessionId, fields: &[DraggedField]) -> Option<(DraggedField, Put)> {
    let mut chosen = None;
    popup.show(|ui| match fields {
        [] => {
            let entry = ui.add_enabled(false, egui::Button::new(AS_LANE));
            let why = "The track has no field that a view shows, or nothing recorded yet";
            Tip::new(AS_LANE).text("Draws a field in a lane of its own").off_because(Some(why)).show(entry);
        }
        [field] => chosen = entries(ui, project, field).map(|put| (field.clone(), put)),
        several => {
            for field in several {
                ui.menu_button(field.name.as_str(), |ui| {
                    if let Some(put) = entries(ui, project, field) {
                        chosen = Some((field.clone(), put));
                    }
                });
            }
        }
    });
    chosen
}

/// The commands a widget sent for fields dropped on it or chosen in its menus.
#[derive(Default)]
pub struct Puts(Started<()>);

impl Puts {
    /// Puts `field` where `put` says, as one command.
    pub fn send(&mut self, ctx: &Context, api: Option<&Api>, (field, put): (DraggedField, Put)) {
        self.start(ctx, api, move |caller| async move { sent(&caller, field.field, put).await });
    }

    /// Removes the lane of fields `lane`, as one command.
    pub fn remove_lane(&mut self, ctx: &Context, api: Option<&Api>, lane: EntryRef) {
        self.start(ctx, api, move |caller| async move {
            caller.session().fields().remove_lane(&caller.cx(), lane).await.map_err(Failed::from)
        });
    }

    /// Has the axis of the XY views of `view` show its channel again, as one command.
    pub fn clear_axis(&mut self, ctx: &Context, api: Option<&Api>, (view, axis): (TrackPair, XyAxis)) {
        self.start(ctx, api, move |caller| async move {
            caller.session().fields().clear_axis(&caller.cx(), view, axis).await.map_err(Failed::from)
        });
    }

    fn start<F>(&mut self, ctx: &Context, api: Option<&Api>, call: impl FnOnce(Caller) -> F)
    where
        F: Future<Output = Result<(), Failed>> + Send + 'static,
    {
        let Some(api) = api else { return };
        if let Err(full) = self.0.start(|| sw_panels::spawn(api, "session.fields", call)) {
            notice::raise(ctx, REFUSED, full.to_string());
        }
    }

    /// Tells in a notice why a command was refused. Called each frame.
    pub fn frame(&mut self, ctx: &Context) {
        for failure in self.0.poll().into_iter().filter_map(Result::err) {
            notice::raise(ctx, REFUSED, failure.to_string());
        }
    }
}

async fn sent(api: &Caller, field: FieldRefOwned, put: Put) -> Result<(), Failed> {
    let (cx, session) = (api.cx(), api.session());
    let place = match put {
        Put::NewLane => FieldPlaceOwned::NewLane,
        Put::Over(lane) => FieldPlaceOwned::Over(lane),
        Put::With(under) => FieldPlaceOwned::With(under),
        Put::Axis(view, axis) => return session.fields().put_on_axis(&cx, view, axis, field).await.map_err(Failed::from),
    };
    session.fields().show(&cx, field, place).await.map(drop).map_err(Failed::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{RawInput, Sense, vec2};

    fn field(kind: FieldKind) -> DraggedField {
        DraggedField {
            field: FieldRefOwned::Track { track: TrackId(1), path: MaxLen::default() },
            name: "Volts".to_owned(),
            kind,
            item: None,
        }
    }

    fn volts() -> DraggedField {
        field(FieldKind::Number("V".to_owned()))
    }

    /// Offers a rect with the pointer in it and its button let go, while `carry` puts something in the hand; what `target`
    /// gave.
    fn let_go<T>(carry: impl Fn(&Context), target: impl Fn(&Ui, Rect) -> Option<T>) -> Option<T> {
        let ctx = Context::default();
        let at = egui::pos2(10.0, 10.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut out = None;
        for events in [vec![egui::Event::PointerMoved(at), button(true)], vec![button(false)]] {
            let mut drawn = ctx.run_ui(RawInput { events, ..RawInput::default() }, |ui| {
                carry(ui.ctx());
                let (rect, _) = ui.allocate_exact_size(vec2(100.0, 100.0), Sense::hover());
                if let Some(taken) = target(ui, rect) {
                    out = Some(taken);
                }
            });
            drawn.textures_delta.clear();
        }
        out
    }

    fn carry(field: Option<DraggedField>) -> impl Fn(&Context) {
        move |ctx| {
            if let Some(field) = &field {
                DragAndDrop::set_payload(ctx, field.clone());
            }
        }
    }

    fn dropped(carried: Option<DraggedField>, takes: Result<(), &str>) -> Option<DraggedField> {
        let_go(carry(carried), |ui, rect| offer(ui, Id::unique("target"), rect, ("Shows it", takes)))
    }

    #[test]
    fn a_target_gets_the_field_only_where_it_takes_it() {
        assert_eq!(dropped(Some(volts()), Ok(())), Some(volts()));
        assert_eq!(dropped(Some(volts()), Err("another unit")), None);
        assert_eq!(dropped(None, Ok(())), None);
    }

    #[test]
    fn a_panel_gets_the_item_of_a_device_recorded_or_not() {
        let item = DeviceItem { role: "psu0".to_owned(), path: "output.voltage".to_owned() };
        let take = |ui: &Ui, rect: Rect| offer_item(ui, Id::unique("panel"), rect, ("Adds it", Ok(())));
        let recorded = DraggedField { item: Some(item.clone()), ..volts() };
        assert_eq!(let_go(carry(Some(recorded)), take), Some(item.clone()));
        assert_eq!(let_go(carry(Some(volts())), take), None, "a field of no device");
        let lone = item::LoneItem { item: item.clone(), why: "not recorded" };
        let carry_lone = move |ctx: &Context| DragAndDrop::set_payload(ctx, lone.clone());
        assert_eq!(let_go(&carry_lone, take), Some(item));
        let lane = |ui: &Ui, rect: Rect| offer(ui, Id::unique("lane"), rect, ("Shows it", Ok(())));
        assert_eq!(let_go(&carry_lone, lane), None, "a lane takes fields alone");
    }

    #[test]
    fn an_axis_takes_numbers_of_tracks_alone() {
        assert_eq!(volts().off_axis(), None);
        assert_eq!(field(FieldKind::Samples).off_axis(), None);
        assert!(field(FieldKind::Words).off_axis().is_some(), "a state is no number");
        assert_eq!(field(FieldKind::Column).off_axis(), Some(COLUMN_HAS_NO_TIME));
    }

    #[test]
    fn a_lane_takes_fields_of_items_alone() {
        assert_eq!(volts().off_lane(), None);
        assert_eq!(field(FieldKind::Words).off_lane(), None);
        assert!(field(FieldKind::Samples).off_lane().is_some(), "a series has its lane");
        assert_eq!(field(FieldKind::Column).off_lane(), Some(COLUMN_HAS_NO_TIME));
    }
}
