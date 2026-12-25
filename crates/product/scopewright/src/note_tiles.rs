//! Which open tile shows what a comment on an area names, for the comment's card (TL-364). The windows draw on threads of
//! their own, so each says at the end of its frame which of the notes asked about it shows.

use eframe::egui;
use egui::Context;
use sw_across::{Across, WindowId};
use sw_api::sw_api_types::SessionId;
use sw_api::sw_items::area_note::AreaNoteOwned;
use sw_areas_ui::comment::Tiles;
use sw_commands::Commands;

use crate::context;

/// Most notes asked about at once, one per comment open: past it the oldest go.
const NOTES_MAX: usize = 8;

/// A note a card asks about.
struct Asked {
    note: AreaNoteOwned,
    /// The windows with a tile that shows it.
    windows: Vec<WindowId>,
}

/// What the cards and the windows tell each other.
#[derive(Default)]
struct Notes {
    asked: Vec<Asked>,
    /// The tiles to bring to the front, each with the project of its comment.
    fronts: Vec<(SessionId, AreaNoteOwned)>,
}

/// The tiles of the app's windows.
struct Open {
    across: Across,
    commands: Commands,
}

impl Tiles for Open {
    fn is_open(&self, note: &AreaNoteOwned) -> bool {
        let known = self.across.with(|notes: &mut Notes| {
            if let Some(asked) = notes.asked.iter().find(|asked| asked.note == *note) {
                return Some(!asked.windows.is_empty());
            }
            let over = notes.asked.len().saturating_sub(NOTES_MAX - 1);
            notes.asked.drain(..over);
            notes.asked.push(Asked { note: note.clone(), windows: Vec::new() });
            None
        });
        if known.is_none() {
            // each window answers at the end of its next frame
            self.across.wake_all();
        }
        known.unwrap_or(false)
    }

    fn kind(&self, note: &AreaNoteOwned) -> Option<&'static str> {
        context::kind_of(note.kind.as_str())
    }

    fn front(&self, note: &AreaNoteOwned) {
        let front = (self.commands.focused(), note.clone());
        self.across.with(|notes: &mut Notes| {
            // one click, one tile: the last asked for stays in front
            notes.fronts = vec![front];
        });
        self.across.wake_all();
    }
}

/// The cards of comments in the window of `ctx`, whose commands are `commands`, ask the app's windows from now on.
pub(crate) fn use_tiles(ctx: &Context, commands: &Commands) {
    let used = egui::Id::new("sw.areas.tiles");
    if ctx.data_mut(|data| core::mem::replace(data.get_temp_mut_or_default::<bool>(used), true)) {
        return;
    }
    let commands = commands.clone();
    sw_areas_ui::comment::use_tiles(ctx, std::sync::Arc::new(Open { across: Across::of(ctx), commands }));
}

/// The notes the window of `ctx` is asked about.
pub(crate) fn asked(ctx: &Context) -> Vec<AreaNoteOwned> {
    Across::of(ctx).with(|notes: &mut Notes| notes.asked.iter().map(|asked| asked.note.clone()).collect())
}

/// Says that of `asked` the window of `ctx` shows those in `shown`.
pub(crate) fn tell(ctx: &Context, asked: &[AreaNoteOwned], shown: &[bool]) {
    let (across, window) = (Across::of(ctx), WindowId::of(ctx));
    let is_changed = across.with(|notes: &mut Notes| {
        let mut is_changed = false;
        for known in &mut notes.asked {
            let is_shown = asked.iter().zip(shown).any(|(note, is_shown)| *is_shown && *note == known.note);
            if known.windows.contains(&window) != is_shown {
                known.windows.retain(|other| *other != window);
                known.windows.extend(is_shown.then_some(window));
                is_changed = true;
            }
        }
        is_changed
    });
    if is_changed {
        across.wake_all();
    }
}

/// Forgets what the windows that are not among `open` showed.
pub(crate) fn keep_windows(ctx: &Context, open: &[WindowId]) {
    Across::of(ctx).with(|notes: &mut Notes| {
        for asked in &mut notes.asked {
            asked.windows.retain(|window| open.contains(window));
        }
    });
}

/// The tiles asked to the front since the last call.
pub(crate) fn take_fronts(ctx: &Context) -> Vec<(SessionId, AreaNoteOwned)> {
    Across::of(ctx).with(|notes: &mut Notes| core::mem::take(&mut notes.fronts))
}
