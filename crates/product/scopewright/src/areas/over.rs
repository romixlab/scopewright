//! What each window draws of the board over its tiles: the drawing just made with its menu, the outlines agents got, each
//! with its link's number, those that wait for an agent, and the notices about them.

use eframe::egui;
use egui::{Context, Event, Id, Key, Popup, Response, ViewportCommand};
use sw_agent::TileId;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_view_api::LinkId;
use sw_areas_ui::menu::{self, MenuEnd};
use sw_commands::Commands;
use ve_picture::{Outline, Place};
use ve_theme::Tip;

use super::board::{self, Did, Done, DrawingId, Mark, Picked, commands, follow_done, follow_drawing, with_board};
use super::wait::WaitId;
use sw_scene_ui::scene;

/// The app's part of the OS window of tiles, which has no menu and no keys of the shell: the keys of the tools work there
/// too, and so do the pictures and the puck.
pub(crate) fn over_tiles(ctx: &Context) {
    let Some(commands) = commands(ctx) else { return };
    follow_drawing(ctx);
    scene::tell_tiles(ctx, &commands);
    sw_scene_ui::videos::follow_drawn(ctx);
    let has_timeline = scene::own(ctx).is_some_and(|shown| shown.tiles.iter().any(|tile| tile.is_timeline));
    sw_areas_ui::tools::keys(ctx, has_timeline);
    sw_scene_ui::pictures::take(ctx);
    crate::puck::frame(ctx);
    over(ctx);
    sw_scene_ui::videos::shown::over(ctx, &commands);
    sw_panels::notice::show(ctx);
}

/// Draws the areas over the window `ctx` draws and follows what the person does with them there. Called once a frame of
/// each window, after its tiles.
pub(crate) fn over(ctx: &Context) {
    let Some(shown) = scene::own(ctx) else { return };
    super::asks::follow_asked(ctx, &shown);
    board::draw_composer(ctx);
    let Some(part) = with_board(ctx, |board| board.part(&shown)) else {
        return;
    };
    for note in part.notes {
        sw_panels::notice::raise(ctx, note.title, note.why);
    }
    if let Some(image) = part.copied {
        ctx.copy_image(image);
    }
    if let Some(tile) = part.keys {
        sw_panels::carry::give_keys(ctx, tile);
        if ctx.input(|input| input.viewport().focused) == Some(false) {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }
    let dropped = part.marks.iter().filter(|mark| draw_mark(ctx, &part.commands, mark));
    let dropped: Vec<(SessionId, LinkId)> = dropped.map(|mark| (mark.session, mark.link)).collect();
    let stopped = part.waits.iter().filter(|(id, spot)| draw_wait(ctx, *id, &spot.outline));
    let done = Done {
        sent: sent_in(ctx, &part.tiles),
        dropped,
        stopped: stopped.map(|(id, _)| *id).collect(),
        did: part.picked.and_then(|picked| draw_picked(ctx, &picked)),
    };
    follow_done(ctx, done);
}

/// The tile among `tiles` whose agent the person sends a message now: Enter goes to its terminal.
fn sent_in(ctx: &Context, tiles: &[(TileId, Place)]) -> Option<TileId> {
    if !was_pressed(ctx, Key::Enter) {
        return None;
    }
    let focused = ctx.memory(|memory| memory.focused()).and_then(|id| ctx.read_response(id))?;
    let at = focused.rect.center();
    tiles.iter().find(|(_, place)| place.rect.contains(at)).map(|(tile, _)| *tile)
}

/// Whether the person pressed `wanted` alone. The widget that has the keyboard took the event itself: what came in still
/// has it.
fn was_pressed(ctx: &Context, wanted: Key) -> bool {
    let is_it = |event: &Event| match event {
        Event::Key { key, pressed: true, repeat: false, modifiers, .. } => *key == wanted && modifiers.is_none(),
        _ => false,
    };
    ctx.input(|input| input.raw.events.iter().any(is_it))
}

/// Draws the drawing just made with its menu; what the person did with it.
fn draw_picked(ctx: &Context, picked: &Picked) -> Option<(DrawingId, Did)> {
    let outline = &picked.spot.outline;
    let mark = ve_picture::Mark::new(Id::unique("sw.areas.picked"), outline, "Selection").lit(picked.has_menu);
    let chip = mark.show(ctx, |_, chip| {
        let tip = Tip::new("Your selection").text("A click opens its menu. Esc or a click beside it lets go of it");
        let chip = tip.show(chip.clone());
        (chip.clicked(), chip.contains_pointer())
    });
    let (is_chip, is_on_chip) = chip.map(|chip| chip.inner).unwrap_or_default();
    let did = if picked.has_menu {
        match menu::beside(ctx, outline.bounds(), &picked.head, &picked.offer)? {
            MenuEnd::Chosen(choice) => Did::Chose(choice),
            // Esc closes the menu first, then ends the selection
            MenuEnd::Closed if was_pressed(ctx, Key::Escape) || is_chip => Did::Menu { is_open: false },
            MenuEnd::Closed => Did::Ended,
        }
    } else if is_chip {
        Did::Menu { is_open: true }
    } else if was_pressed(ctx, Key::Escape) || (!is_on_chip && ctx.input(|input| input.pointer.any_pressed())) {
        Did::Ended
    } else {
        return None;
    };
    Some((picked.id, did))
}

/// Draws the outline of `mark`; whether the person dropped it.
fn draw_mark(ctx: &Context, commands: &Commands, mark: &Mark) -> bool {
    let (session, target) = (mark.session, &mark.target);
    let name = format!("{}{}", sw_api::sw_view_api::LINK_PREFIX, mark.link.0);
    let is_lit = sw_timeline_ui::is_pointed(ctx, commands, (session, target));
    let id = Id::unique(("sw.areas.mark", session.0, mark.link.0));
    let shown = ve_picture::Mark::new(id, &mark.spot.outline, &name).lit(is_lit).show(ctx, |_, chip| {
        if chip.hovered() {
            sw_timeline_ui::point_at(ctx, commands, (session, target));
        }
        let about = "The area an agent got as this link. Its line goes once you send the message. A click opens its menu";
        let does = "Takes it back: the link leads nowhere then, unless a comment or a report has it too";
        entry_of(chip, (&name, about), ("Drop the area", does))
    });
    let is_dropped = shown.is_some_and(|shown| shown.inner);
    if is_dropped {
        commands.drop_area(session, mark.link);
    }
    is_dropped
}

/// Draws the `outline` of the area that waits as `id`; whether the person stopped it.
fn draw_wait(ctx: &Context, id: WaitId, outline: &Outline) -> bool {
    let mark = ve_picture::Mark::new(Id::unique(("sw.areas.wait", id)), outline, "Waits for an agent");
    let shown = mark.show(ctx, |_, chip| {
        let about = "The agent gets a link to this once its prompt is ready. You press Enter. A click opens its menu";
        entry_of(chip, ("Waits for an agent", about), ("Stop waiting", "No agent gets it. The agent's tile stays"))
    });
    shown.is_some_and(|shown| shown.inner)
}

/// The menu of an outline under its `chip`, with one entry; whether the person took it. Both have a name and an
/// explanation.
fn entry_of(chip: &Response, (name, about): (&str, &str), (entry, does): (&str, &str)) -> bool {
    let chip = Tip::new(name).text(about).show(chip.clone());
    let picked = Popup::menu(&chip).show(|ui| Tip::new(entry).text(does).show(ui.button(entry)).clicked());
    picked.is_some_and(|picked| picked.inner)
}
