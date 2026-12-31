//! What the film tool points at: it lies over the window while the tool is taken, so a click takes a tile and never presses
//! what is in it.

use egui::{Area, Context, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, ViewportId};
use egui::{Role, WidgetInfo};
use std::collections::BTreeSet;
use sw_api::sw_picture_api::SubjectOwned;
use ve_picture::{Outline, Tool};
use ve_theme::{Tip, Tokens};

/// Something a click films.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// What it is.
    pub of: SubjectOwned,
    /// Where a click takes it: a tile, or the head of a lane.
    pub hit: Rect,
    /// What lights up while the pointer is there: all that is filmed.
    pub lit: Rect,
    /// What it is called.
    pub name: String,
}

/// What the person did with the tool.
#[derive(Debug, Clone, PartialEq)]
pub enum Aimed {
    /// They clicked the target.
    Target(SubjectOwned),
    /// They dragged an area.
    Area(Outline),
    /// They gave the tool back: Esc, or a click beside every target.
    Back,
}

/// Lies over the window `ctx` draws and says what the person did there. Of `targets` that cover each other the first one
/// is taken. Called after the window's tiles, in each frame while the tool is taken.
pub fn aim(ctx: &Context, targets: &[Target]) -> Option<Aimed> {
    if take_escape(ctx) {
        return Some(Aimed::Back);
    }
    let id = Id::unique("sw_video_ui.aim").with(ctx.viewport_id());
    let screen = ctx.content_rect();
    let area = Area::new(id).order(Order::Middle).fixed_pos(screen.min).constrain(false).fade_in(false);
    let shown = area.show(ctx, |ui| over(ui, id, (screen, targets)));
    // above a tile that floats; the tool's menu is on a higher order
    ctx.move_to_top(shown.response.layer_id);
    shown.inner
}

fn over(ui: &mut Ui, id: Id, (screen, targets): (Rect, &[Target])) -> Option<Aimed> {
    let layer = ui.allocate_rect(screen, Sense::click_and_drag()).on_hover_cursor(CursorIcon::Crosshair);
    let target = layer.hover_pos().and_then(|at| targets.iter().find(|target| target.hit.contains(at)));
    let name = target.map_or_else(|| "Pick what to film".to_owned(), |target| format!("Film {}", target.name));
    layer.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, name.clone()));
    let line = follow_line(ui, id, &layer);
    if layer.drag_stopped() {
        let window = ui.ctx().viewport_id();
        return line.and_then(|line| Outline::new(window, Tool::Rectangle, &line)).map(Aimed::Area);
    }
    if layer.clicked() {
        let at = layer.interact_pointer_pos()?;
        let hit = targets.iter().find(|target| target.hit.contains(at));
        return Some(hit.map_or(Aimed::Back, |target| Aimed::Target(target.of.clone())));
    }
    let t = Tokens::of_ui(ui);
    let stroke = Stroke::new(t.stroke.thick, t.colors.accent);
    let lit = line.map(|[from, to]| Rect::from_two_pos(from, to)).or(target.map(|target| target.lit));
    if let Some(lit) = lit {
        ui.painter().rect(lit, t.radius.s, t.colors.accent.gamma_multiply(0.12), stroke, StrokeKind::Inside);
    }
    if line.is_none() && target.is_some() {
        Tip::new(name).text("A click films it. A drag films an area").show(layer);
    }
    None
}

/// Where the drag on `layer` began and where it is; kept under `id` until it is over.
fn follow_line(ui: &Ui, id: Id, layer: &Response) -> Option<[Pos2; 2]> {
    let ctx = ui.ctx();
    if layer.drag_started()
        && let Some(from) = ctx.input(|input| input.pointer.press_origin())
    {
        ctx.data_mut(|data| data.insert_temp(id, from));
    }
    if !layer.dragged() && !layer.drag_stopped() {
        return None;
    }
    let from: Pos2 = ctx.data(|data| data.get_temp(id))?;
    let to = layer.interact_pointer_pos().or_else(|| ctx.pointer_latest_pos())?;
    Some([from, to])
}

/// Whether Esc was pressed in the window `ctx` draws since its last frame of [aim]. No widget saw it, such as a terminal.
fn take_escape(ctx: &Context) -> bool {
    let window = ctx.viewport_id();
    let plugin = ctx.plugin_or_default::<Escape>();
    let mut plugin = plugin.lock();
    plugin.aiming.insert(window);
    plugin.pressed.remove(&window)
}

/// Takes Esc at the start of a frame in the windows the tool is in.
#[derive(Default)]
struct Escape {
    /// The windows [aim] was drawn in last frame.
    aiming: BTreeSet<ViewportId>,
    pressed: BTreeSet<ViewportId>,
}

impl egui::Plugin for Escape {
    fn debug_name(&self) -> &'static str {
        "sw_video_ui::aim escape"
    }

    fn on_begin_pass(&mut self, ui: &mut Ui) {
        let window = ui.ctx().viewport_id();
        self.pressed.remove(&window);
        if self.aiming.remove(&window) && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.pressed.insert(window);
        }
    }
}
