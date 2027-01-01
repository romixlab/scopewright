//! The film tool in a window: its button, its menu, what a click or a drag of it films, and the calls that begin a film.

use super::{NOT_DONE, NOT_STARTED, Shared, Starting, Voiced, person};
use egui::{Context, Id, Order, Rect, Ui};
use im_promise::{Promise, Runtime};
use std::sync::Arc;
use std::time::Duration;
use sw_across::{Across, WindowId};
use sw_api::sw_api_types::{PictureRect, TimelineSeenOwned, TrackSeenOwned};
use sw_api::sw_picture_api::SubjectOwned;
use sw_api::sw_picture_api::video::{ClipId, ClipInfoOwned, ClipStateOwned};
use sw_areas_ui::tools::{self, WindowTool};
use sw_commands::{AreaHold, Commands};
use sw_panels::notice;
use sw_timeline_ui::{Look, look_at, looked};
use sw_video::Looks;
use sw_video_ui::{Aimed, Chosen, Ears, Filmed, Target, ToolMenu, aim, how, outline, tool_button};
use ve_picture::Outline;

use crate::scene;

/// The key of the film tool, as its tooltip writes it.
const KEY: &str = "Alt+5";

/// Most films of the person on their way at once.
const STARTING_MAX: usize = 4;

/// How often a window looks whether its film began.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// An area dragged with the film tool: it is kept as any other drawing is, then filmed.
pub struct Dragged {
    /// The window it was dragged in.
    pub window: WindowId,
    pub outline: Outline,
    /// The card of the person's voice.
    pub voice: Option<Chosen>,
}

/// What the person films.
enum Wanted {
    Of(SubjectOwned),
    Window,
    Area(Outline),
}

/// Draws the film tool's button, last among the tools of the window's bottom bar.
pub fn tool(ui: &mut Ui) {
    let (button, clicked) = tool_button(ui, KEY, WindowTool::Film.off(true));
    // the id asks the context for its window, so it is made before the context is locked
    let id = button_id(ui.ctx());
    ui.ctx().data_mut(|data| data.insert_temp(id, button));
    if clicked && let Err(why) = tools::take(ui.ctx(), WindowTool::Film, true) {
        notice::raise(ui.ctx(), NOT_STARTED, why);
    }
}

fn button_id(ctx: &Context) -> Id {
    Id::unique("sw.videos.button").with(ctx.viewport_id())
}

/// Draws the films' part of the window `ctx` draws, after its tiles, and follows the film tool there. `commands` are those
/// of the window's own connection.
pub fn over(ctx: &Context, commands: &Commands) {
    let (across, here) = (Across::of(ctx), WindowId::of(ctx));
    let filmed: Vec<Filmed> = across.show(ctx, |shared: &mut Shared| {
        let here = shared.filmed.iter().filter(|(window, _)| *window == here);
        here.map(|(_, filmed)| filmed.clone()).collect()
    });
    for filmed in &filmed {
        outline(ctx, filmed);
    }
    follow_starting(ctx, here);
    let Some(taker) = tools::filming(ctx) else {
        // the card closes without the lock
        let closed = across.with(|shared: &mut Shared| shared.menu.take());
        drop(closed);
        return;
    };
    if let Some(clip) = running_of_person(commands) {
        // the key and the button stop the film that runs
        tools::end_film(ctx);
        let Some(calls) = calls(ctx) else { return };
        let stopping = stop(commands, &calls, clip);
        across.with(|shared: &mut Shared| shared.starting.push((here, NOT_DONE, stopping)));
        return;
    }
    follow_tool(ctx, commands, taker == here);
}

/// Draws the film tool while it is taken: its menu in the window that `has_menu`, and what the pointer is on in every one.
fn follow_tool(ctx: &Context, commands: &Commands, has_menu: bool) {
    let Some(calls) = calls(ctx) else { return };
    let mut wanted = None;
    if has_menu && draw_menu(ctx, commands, &calls) {
        wanted = Some(Wanted::Window);
    }
    match aim(ctx, &targets(ctx, commands)) {
        Some(Aimed::Target(of)) => wanted = Some(Wanted::Of(of)),
        Some(Aimed::Area(outline)) => wanted = Some(Wanted::Area(outline)),
        Some(Aimed::Back) => {
            tools::end_film(ctx);
            return;
        }
        None => {}
    }
    if let Some(wanted) = wanted {
        begin(ctx, (commands, &calls), wanted);
    }
}

/// Draws the tool's menu; whether the person films the window.
fn draw_menu(ctx: &Context, commands: &Commands, calls: &Runtime) -> bool {
    let (across, here) = (Across::of(ctx), WindowId::of(ctx));
    // taken out while it draws: its choices are shared too
    let held = across.with(|shared: &mut Shared| shared.menu.take());
    let mut menu = match held {
        Some((window, menu)) if window == here => menu,
        _ => ToolMenu::new(ctx),
    };
    let has_project = scene::own(ctx).is_some_and(|shown| shown.session.is_some());
    let off = (!has_project).then_some("This window shows no project of its own. Click one of its tiles");
    let id = button_id(ctx);
    let beside = ctx.data(|data| data.get_temp::<Rect>(id));
    let ears = Ears { commands, calls, voices: commands.voices() };
    let films_window = menu.show(ctx, &ears, (beside, off));
    across.with(|shared: &mut Shared| shared.menu = Some((here, menu)));
    films_window
}

/// Gives the tool back and films `wanted`; the tool stays where the microphone is on and not heard.
fn begin(ctx: &Context, (commands, calls): (&Commands, &Runtime), wanted: Wanted) {
    let (across, here) = (Across::of(ctx), WindowId::of(ctx));
    let menu = across.with(|shared: &mut Shared| shared.menu.take());
    let voice = match menu {
        None => None,
        Some((window, mut menu)) => match menu.voice() {
            Ok(voice) => voice,
            Err(why) => {
                across.with(|shared: &mut Shared| shared.menu = Some((window, menu)));
                notice::raise(ctx, NOT_STARTED, why);
                return;
            }
        },
    };
    tools::end_film(ctx);
    if across.with(|shared: &mut Shared| shared.starting.len()) >= STARTING_MAX {
        notice::raise(ctx, NOT_STARTED, "Other videos are about to start. Try again in a moment");
        return;
    }
    let starting = match wanted {
        Wanted::Of(of) => start(ctx, (commands, calls), of, (voice, None)),
        Wanted::Window => start_window(ctx, commands, calls),
        Wanted::Area(outline) => {
            across.with(|shared: &mut Shared| shared.dragged = Some(Dragged { window: here, outline, voice }));
            // the main window keeps the area
            across.wake_all();
            return;
        }
    };
    across.with(|shared: &mut Shared| shared.starting.push((here, NOT_STARTED, starting)));
    ctx.request_repaint();
}

/// The area the person dragged with the film tool, given once: the main window keeps it as an area.
pub fn take_dragged(ctx: &Context) -> Option<Dragged> {
    Across::of(ctx).with(|shared: &mut Shared| shared.dragged.take())
}

/// Films the place of `area`, which is held until the film began, with the `voice` of the card the person picked.
pub fn film_area(ctx: &Context, app: (&Commands, &Runtime), area: AreaHold, voice: Option<Chosen>) -> Starting {
    let of = SubjectOwned::Area(area.id());
    start(ctx, app, of, (voice, Some(area)))
}

/// Films `of` as the tool's menu says.
fn start(ctx: &Context, (commands, calls): (&Commands, &Runtime), of: SubjectOwned, with: (Option<Chosen>, Option<AreaHold>)) -> Starting {
    let (caller, how) = (commands.caller(), how(ctx));
    let (voice, area) = with;
    let (starting, has_voice) = (Arc::new(()), voice.is_some());
    if let Some(chosen) = voice {
        let voiced = Voiced {
            connection: caller.cx().connection,
            chosen,
            starting: Arc::downgrade(&starting),
        };
        let across = Across::of(ctx);
        across.with(|shared: &mut Shared| shared.voiced.push(voiced));
        // the main window gives the card to the film
        across.wake_all();
    }
    Promise::spawn(calls, "picture.video.start", async move {
        let cx = caller.cx();
        let picture = caller.picture();
        let video = picture.video();
        let started = if has_voice {
            video.start_with_voice(&cx, of, how).await
        } else {
            video.start(&cx, of, how).await
        };
        // the film has the area itself now, or there is no film
        drop((area, starting));
        started.map_err(|why| why.to_string())
    })
}

/// Films the whole window of the connection of `commands`.
fn start_window(ctx: &Context, commands: &Commands, calls: &Runtime) -> Starting {
    let (caller, how) = (commands.caller(), how(ctx));
    Promise::spawn(calls, "picture.video.start_window", async move {
        let cx = caller.cx();
        let picture = caller.picture();
        let started = picture.video().start_window(&cx, how).await;
        started.map_err(|why| why.to_string())
    })
}

/// Ends the film `clip` and keeps it.
fn stop(commands: &Commands, calls: &Runtime, clip: ClipId) -> Starting {
    let caller = commands.caller();
    Promise::spawn(calls, "picture.video.stop", async move {
        let cx = caller.cx();
        let picture = caller.picture();
        let stopped = picture.video().stop(&cx, clip).await;
        stopped.map(|info| info.clip).map_err(|why| why.to_string())
    })
}

/// Tells in the window `here`, which `ctx` draws, why a film the person wanted there did not begin.
fn follow_starting(ctx: &Context, here: WindowId) {
    if Across::of(ctx).with(|shared: &mut Shared| shared.starting.is_empty()) {
        return;
    }
    let open: Vec<WindowId> = scene::windows(ctx).iter().map(|shown| shown.id).collect();
    let (failed, is_waiting) = Across::of(ctx).with(|shared: &mut Shared| {
        let mut failed = Vec::new();
        shared.starting.retain_mut(|(window, title, starting)| {
            if *window != here {
                // a window that closed asks no more: its call is let go once it is answered
                return open.contains(window) || starting.take().is_none();
            }
            match starting.take() {
                Some(Ok(_)) => false,
                Some(Err(why)) => {
                    failed.push((*title, why.to_string()));
                    false
                }
                None => true,
            }
        });
        (failed, shared.starting.iter().any(|(window, ..)| *window == here))
    });
    for (title, why) in failed {
        notice::raise(ctx, title, why);
    }
    if is_waiting {
        ctx.request_repaint_after(LOOK_EVERY);
    }
}

/// What runs the calls.
fn calls(ctx: &Context) -> Option<Runtime> {
    Across::of(ctx).with(|shared: &mut Shared| shared.calls.clone())
}

fn is_filming(info: &ClipInfoOwned) -> bool {
    matches!(info.state, ClipStateOwned::Filming | ClipStateOwned::Paused)
}

/// The film of the screen the person began, while it runs.
fn running_of_person(commands: &Commands) -> Option<ClipId> {
    let me = person(commands)?;
    let clips = commands.clips().seen(Looks::Person);
    clips.iter().find(|info| info.by == me && is_filming(info)).map(|info| info.clip)
}

/// What a click in the window `ctx` draws films: the lanes of its project by their heads, and each of its tiles. What
/// floats comes first.
fn targets(ctx: &Context, commands: &Commands) -> Vec<Target> {
    let (key, screen) = (Id::unique("sw.videos.lanes").with(ctx.viewport_id()), ctx.content_rect());
    let own = commands.focused();
    // what was asked in the last frame; a lane of another project than the one the window calls for is not found there
    let timelines = looked(ctx, key).into_iter().filter(|timeline| timeline.project == own);
    let heads: Vec<Target> = timelines
        .filter_map(|timeline| timeline.told(|rect| on_picture(rect, screen)))
        .flat_map(heads)
        .collect();
    look_at(ctx, key, Look::new(WindowId::of(ctx), screen));
    let Some(shown) = scene::own(ctx) else { return heads };
    let mut placed: Vec<_> = shown.tiles.iter().filter_map(|tile| Some((tile, tile.place?))).collect();
    placed.sort_by_key(|(_, place)| place.layer.order == Order::Background);
    let mut targets = Vec::new();
    for (tile, place) in placed {
        if tile.is_timeline {
            targets.extend(heads.iter().filter(|head| place.rect.contains(head.hit.center())).cloned());
        }
        targets.push(Target {
            of: SubjectOwned::Tile(tile.seen.tile),
            hit: place.rect,
            lit: place.rect,
            name: tile.seen.title.clone(),
        });
    }
    targets
}

/// The part of `rect` on `screen` in whole points.
fn on_picture(rect: Rect, screen: Rect) -> Option<PictureRect> {
    let seen = rect.intersect(screen);
    seen.is_positive().then(|| PictureRect {
        x: seen.min.x as u16,
        y: seen.min.y as u16,
        width: seen.width() as u16,
        height: seen.height() as u16,
    })
}

/// The lanes of `timeline`, each taken at its head, which is left of where the lanes are.
fn heads(timeline: TimelineSeenOwned) -> Vec<Target> {
    let lanes = timeline.rect;
    let head = |track: &TrackSeenOwned| {
        let lit = on_screen(track.rect);
        // without a lane beside them the heads are all there is
        let end = if lanes.width == 0 { lit.max.x } else { f32::from(lanes.x) };
        let hit = lit.with_max_x(end.min(lit.max.x));
        hit.is_positive().then_some(())?;
        Some(Target {
            of: SubjectOwned::Track(track.track.first()?.track),
            hit,
            lit,
            name: track.name.to_string(),
        })
    };
    timeline.tracks.iter().filter_map(head).collect()
}

fn on_screen(rect: PictureRect) -> Rect {
    let min = egui::pos2(f32::from(rect.x), f32::from(rect.y));
    Rect::from_min_size(min, egui::vec2(f32::from(rect.width), f32::from(rect.height)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{RunId, SessionId, TrackId, TrackRef, cut_list, cut_text};
    use ww_si::Count;

    fn rect(x: u16, y: u16, width: u16, height: u16) -> PictureRect {
        PictureRect { x, y, width, height }
    }

    fn timeline(lanes: PictureRect) -> TimelineSeenOwned {
        let track = |number: u32, y: u16| TrackSeenOwned {
            track: cut_list([TrackRef {
                run: RunId { record: [1; 16], nonce: 1 },
                track: TrackId(number.into()),
            }]),
            name: cut_text("SDA"),
            rect: rect(10, y, 500, 40),
            scale: None,
            items: cut_list([]),
            items_left_out: Count::new(0),
            values: cut_list([]),
        };
        TimelineSeenOwned {
            project: SessionId(1),
            rect: lanes,
            range: None,
            cursor: None,
            tracks: cut_list([track(1, 100), track(2, 140)]),
            tracks_left_out: Count::new(0),
        }
    }

    #[test]
    fn a_lane_is_taken_at_its_head_and_lights_up_whole() {
        let targets = heads(timeline(rect(110, 100, 400, 80)));
        assert_eq!(
            targets.iter().map(|target| target.of.clone()).collect::<Vec<_>>(),
            [TrackId(1), TrackId(2)].map(SubjectOwned::Track)
        );
        let first = targets.first().expect("two lanes");
        assert_eq!(first.hit, Rect::from_min_max(egui::pos2(10.0, 100.0), egui::pos2(110.0, 140.0)));
        assert_eq!(first.lit, Rect::from_min_max(egui::pos2(10.0, 100.0), egui::pos2(510.0, 140.0)));
    }

    #[test]
    fn heads_without_lanes_are_taken_whole() {
        let targets = heads(timeline(rect(10, 100, 0, 0)));
        assert!(targets.iter().all(|target| target.hit == target.lit));
    }

    #[test]
    fn what_is_off_the_window_is_no_target() {
        let screen = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(800.0, 600.0));
        let below = Rect::from_min_max(egui::pos2(0.0, 700.0), egui::pos2(100.0, 740.0));
        assert_eq!(on_picture(below, screen), None);
        let half = Rect::from_min_max(egui::pos2(-20.0, 580.0), egui::pos2(100.0, 640.0));
        assert_eq!(on_picture(half, screen), Some(rect(0, 580, 100, 20)));
    }
}
