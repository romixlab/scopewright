//! The outline, the chip and the note of each film in the windows of the app (PLAT-82), drawn by `sw_video_ui`.
//!
//! Each window draws its part with [over]: the lines around what is filmed there, and the film tool while it is taken. A
//! click calls the command on that window's connection. The main window has [Shown]: it follows the films, draws the chips
//! and the notes, and asks for the person's voice where an agent wants it.
//!
//! A card the person switched on stays open until the film asks for it. It is closed with the answer, not later, as some
//! cards are open once at a time, and the film waits a moment for such a one.

mod tool;

use super::Films;
use egui::{Context, Ui, vec2};
use im_promise::{Promise, Runtime};
use std::sync::Weak;
use std::time::Duration;
use sw_across::{Across, WindowId};
use sw_actors::Connection;
use sw_api::sw_api_types::ActorId;
use sw_api::sw_picture_api::SubjectOwned;
use sw_api::sw_picture_api::video::{ClipId, ClipStateOwned, SavedSounds};
use sw_areas_ui::tools;
use sw_commands::{Commands, VoiceAnswer, VoiceWanted, VoiceWantedId};
use sw_panels::notice;
use sw_video::Looks;
use sw_video_ui::{
    CHIP_LEAST, ChipAsk, Choices, Chosen, Ears, Filmed, NoteAsk, Notes, Running, Told, ToolMenu, VoiceHeard, VoiceQuestion, VoiceReply,
    Wish, chip, chips_least, choices, set_choices,
};
pub use tool::{Dragged, film_area, over, take_dragged, tool};
use ww_si::Bytes;

use crate::scene;

/// The title of the notice about a film that did not begin.
pub const NOT_STARTED: &str = "The video did not start";

/// The title of the notice about something not done with a film.
const NOT_DONE: &str = "Nothing was done with the video";

/// Most things being done with films at once, such as a copy being written.
const DOING_MAX: usize = 8;

/// How often the time on a chip is drawn anew.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// The width of a chip in the bottom bar, and of the quiet line there, in points.
const CHIP_WIDTH: f32 = 280.0;

/// The name of the work that opens a program.
#[cfg(not(target_arch = "wasm32"))]
const OPEN_TASK: &str = "video-open";

/// A film on its way: its clip, or why it did not begin.
pub type Starting = Promise<ClipId, String>;

/// A film of the person that is about to ask for the card they switched on in the tool's menu.
struct Voiced {
    connection: wire_weaver::ConnectionId,
    /// The card, open until the film asks for it.
    chosen: Chosen,
    /// Gone once the call that starts the film was answered.
    starting: Weak<()>,
}

/// What the windows share about films.
#[derive(Default)]
struct Shared {
    /// Runs the calls; from the main window's first frame on.
    calls: Option<Runtime>,
    /// The tool's menu, in the window that took the tool.
    menu: Option<(WindowId, ToolMenu)>,
    /// The calls for a click in a window, each with the title of the notice when it fails.
    starting: Vec<(WindowId, &'static str, Starting)>,
    voiced: Vec<Voiced>,
    dragged: Option<Dragged>,
    /// What the main window was told last of the films on the screen.
    filmed: Vec<(WindowId, Filmed)>,
}

/// What the person's click on a chip or a note started, and what it told once it is done.
type Doing = Promise<Option<String>, String>;

/// The films as the main window shows them.
#[derive(Default)]
pub struct Shown {
    notes: Notes,
    running: Vec<Running>,
    /// The agent that wants the person's voice.
    question: Option<(VoiceWantedId, VoiceQuestion)>,
    doing: Vec<Doing>,
}

impl Shown {
    /// Follows the films in each frame of the main window, which `ctx` draws, before its bottom bar.
    pub fn follow(&mut self, ctx: &Context, (commands, calls): (&Commands, &Runtime), films: &Films) {
        let across = Across::of(ctx);
        across.with(|shared: &mut Shared| {
            if shared.calls.is_none() {
                shared.calls = Some(calls.clone());
            }
        });
        give_back_closed(ctx);
        let on_screen = films.shown();
        self.follow_clips(ctx, commands, &on_screen);
        let filmed = on_screen.iter().filter_map(|film| {
            let filmed = Filmed { clip: film.clip, place: film.place?, is_window: film.is_window };
            Some((film.window, filmed))
        });
        let filmed: Vec<_> = filmed.collect();
        if across.with(|shared: &mut Shared| shared.filmed != filmed) {
            across.change(|shared: &mut Shared| shared.filmed = filmed);
        }
        self.follow_voices(ctx, commands, calls);
        self.follow_doing(ctx);
    }

    /// Takes in how the clips stand.
    fn follow_clips(&mut self, ctx: &Context, commands: &Commands, on_screen: &[super::FilmShown]) {
        let (me, clips) = (person(commands), commands.clips());
        let asking = clips.asking();
        let told = clips
            .seen(Looks::Person)
            .into_iter()
            .map(|info| Told { by: (Some(info.by) != me).then(|| name(commands, info.by)), info });
        let told: Vec<Told> = told.collect();
        self.notes.follow(ctx.input(|input| input.time), &told, &asking);
        let running = told.iter().filter_map(|told| {
            let film = Running::of(&told.info, told.by.clone())?;
            let voice = on_screen.iter().find(|shown| shown.clip == film.clip).and_then(|shown| shown.voice.as_ref());
            Some(Running {
                is_asking: asking.contains(&film.clip),
                voice: voice.map(|voice| VoiceHeard {
                    level: voice.level,
                    is_muted: voice.is_muted,
                    is_gone: voice.is_gone,
                }),
                ..film
            })
        });
        self.running = running.collect();
        let is_made = told.iter().any(|told| matches!(told.info.state, ClipStateOwned::Rendering(_)));
        if !self.running.is_empty() || is_made {
            ctx.request_repaint_after(LOOK_EVERY);
        }
    }

    /// Answers the films that wait for a microphone: those of the person at once, with the card picked in the tool's menu. An
    /// agent's becomes the question.
    fn follow_voices(&mut self, ctx: &Context, commands: &Commands, calls: &Runtime) {
        Across::of(ctx).with(close_unasked);
        let wanted = commands.voices_wanted();
        let mut asked = None;
        for wanted in wanted {
            match card_of(ctx, &wanted) {
                Some(chosen) => hand_over(commands, wanted.id, chosen),
                None => asked = asked.or(Some(wanted)),
            }
        }
        // one that is gone closes its card
        self.question.take_if(|(id, _)| asked.as_ref().is_none_or(|wanted| wanted.id != *id));
        if self.question.is_none()
            && let Some(wanted) = asked
        {
            let wish = Wish {
                who: name(commands, wanted.by),
                what: what(ctx, wanted.what),
                longest: wanted.longest,
            };
            let ears = Ears { commands, calls, voices: commands.voices() };
            self.question = Some((wanted.id, VoiceQuestion::new(wish, choices(ctx).card, &ears)));
        }
        if Across::of(ctx).with(|shared: &mut Shared| !shared.voiced.is_empty()) {
            // a film that asks for its card wakes the window; one that never does lets go of it
            ctx.request_repaint_after(LOOK_EVERY);
        }
    }

    /// The width [Self::chips] takes in the bottom bar.
    pub fn chips_width(&self) -> f32 {
        // the quiet line of an agent's film has the place of a chip
        (self.running.len() + usize::from(self.notes.is_quiet())) as f32 * CHIP_WIDTH
    }

    /// The width they narrow down to where the bar has no room; `None` without a film that runs: the line of one that is over may fold.
    pub fn chips_least(&self) -> Option<f32> {
        if self.running.is_empty() {
            return None;
        }
        Some(chips_least(&self.running) + if self.notes.is_quiet() { CHIP_LEAST } else { 0.0 })
    }

    /// Draws a chip for each film in the main window's bottom bar.
    pub fn chips(&mut self, ui: &mut Ui, (commands, calls): (&Commands, &Runtime), films: &Films) {
        let mut asked = None;
        let count = self.running.len() + usize::from(self.notes.is_quiet());
        let gaps = ui.spacing().item_spacing.x * count.saturating_sub(1) as f32;
        let each = vec2((ui.available_width() - gaps) / count.max(1) as f32, ui.available_height());
        for film in &self.running {
            asked = ui.allocate_ui(each, |ui| chip(ui, film)).inner.or(asked);
        }
        if let Some(ask) = self.notes.show_quiet(ui) {
            self.follow_note(ui.ctx(), (commands, calls), ask);
        }
        match asked {
            Some(ChipAsk::Stop(clip)) => {
                let caller = commands.caller();
                self.does(ui.ctx(), calls, async move {
                    let cx = caller.cx();
                    let picture = caller.picture();
                    let stopped = picture.video().stop(&cx, clip).await;
                    stopped.map(|_| None).map_err(|why| why.to_string())
                });
            }
            Some(ChipAsk::Mute(clip, is_muted)) => films.mute(clip, is_muted),
            None => {}
        }
    }

    /// Draws the notes and the question over the main window, which `ctx` draws; `keep_free` is the setting `data.keep_free`.
    pub fn over(&mut self, ctx: &Context, (commands, calls): (&Commands, &Runtime), keep_free: Bytes<u64>) {
        if let Some(ask) = self.notes.show(ctx, keep_free) {
            self.follow_note(ctx, (commands, calls), ask);
        }
        let ears = Ears { commands, calls, voices: commands.voices() };
        let Some((id, question)) = &mut self.question else { return };
        let Some(reply) = question.show(ctx, &ears) else { return };
        match reply {
            VoiceReply::Voice(chosen) => {
                set_choices(ctx, Choices { card: Some(chosen.card.clone()), ..choices(ctx) });
                hand_over(commands, *id, chosen);
            }
            VoiceReply::WithoutVoice => commands.answer_voice(*id, VoiceAnswer::WithoutVoice),
            VoiceReply::NoFilm => commands.answer_voice(*id, VoiceAnswer::NoFilm),
        }
        self.question = None;
    }

    /// Does what the person asked of a clip at its note.
    fn follow_note(&mut self, ctx: &Context, (commands, calls): (&Commands, &Runtime), ask: NoteAsk) {
        match ask {
            NoteAsk::GoOn(clip) => commands.clips().answer_room(clip, true),
            NoteAsk::Stop(clip) => commands.clips().answer_room(clip, false),
            NoteAsk::Play(clip) => self.does(ctx, calls, open(commands.clone(), clip, Opens::File)),
            NoteAsk::Folder(clip) => self.does(ctx, calls, open(commands.clone(), clip, Opens::Folder)),
            NoteAsk::CopyForSending(clip) => self.does(ctx, calls, copy_for_sending(commands.clone(), clip)),
            NoteAsk::Delete(clip) => {
                let caller = commands.caller();
                self.does(ctx, calls, async move {
                    let cx = caller.cx();
                    let picture = caller.picture();
                    let removed = picture.video().remove(&cx, clip).await;
                    removed.map(|()| None).map_err(|why| why.to_string())
                });
            }
        }
    }

    /// Runs `work` for a click; what it tells is a notice.
    fn does(&mut self, ctx: &Context, calls: &Runtime, work: impl Future<Output = Result<Option<String>, String>> + Send + 'static) {
        if self.doing.len() >= DOING_MAX {
            notice::raise(ctx, NOT_DONE, "Other videos are still being worked on. Try again in a moment");
            return;
        }
        self.doing.push(Promise::spawn(calls, "picture.video.note", work));
    }

    /// Tells how what the person clicked went.
    fn follow_doing(&mut self, ctx: &Context) {
        self.doing.retain_mut(|doing| {
            match doing.take() {
                Some(Ok(Some(told))) => notice::raise(ctx, "A copy for sending is written", told),
                Some(Ok(None)) => {}
                Some(Err(why)) => notice::raise(ctx, NOT_DONE, why.to_string()),
                None => return true,
            }
            false
        });
    }
}

/// Gives the film tool back where the window that took it closed.
fn give_back_closed(ctx: &Context) {
    let is_gone = tools::filming(ctx).is_some_and(|taker| scene::windows(ctx).iter().all(|shown| shown.id != taker));
    if is_gone {
        tools::end_film(ctx);
    }
}

/// Closes the card of `chosen` and gives it to the film `wanted`, which opens it itself.
fn hand_over(commands: &Commands, wanted: VoiceWantedId, chosen: Chosen) {
    let Chosen { card, voice } = chosen;
    drop(voice);
    commands.answer_voice(wanted, VoiceAnswer::Card(card));
}

/// The card the person switched on in the tool's menu for the film `wanted`, given once; `None` for a film of anybody
/// else. The cards of films that did not begin are closed.
fn card_of(ctx: &Context, wanted: &VoiceWanted) -> Option<Chosen> {
    Across::of(ctx).with(|shared: &mut Shared| {
        close_unasked(shared);
        let at = shared.voiced.iter().position(|voiced| voiced.connection == wanted.connection)?;
        Some(shared.voiced.remove(at).chosen)
    })
}

/// Closes the cards whose film did not begin.
fn close_unasked(shared: &mut Shared) {
    shared.voiced.retain(|voiced| voiced.starting.strong_count() > 0);
}

/// What the person reads as the name of `actor`.
fn name(commands: &Commands, actor: ActorId) -> String {
    commands.actors().kept_name(actor).unwrap_or_else(|| "An agent".to_owned())
}

/// What an agent's film is of, as the question names it.
fn what(ctx: &Context, of: SubjectOwned) -> String {
    match of {
        SubjectOwned::Tile(number) => {
            let windows = scene::windows(ctx);
            let tile = windows.iter().flat_map(|shown| &shown.tiles).find(|tile| tile.seen.tile == number);
            tile.map_or_else(|| "a tile".to_owned(), |tile| tile.seen.title.clone())
        }
        SubjectOwned::Track(_) | SubjectOwned::Lane(_) => "a lane".to_owned(),
        SubjectOwned::Area(_) => "an area you drew".to_owned(),
        SubjectOwned::Timeline(_) => "the timeline".to_owned(),
        SubjectOwned::Xy(_) => "an XY view".to_owned(),
        SubjectOwned::Robot(_) => "a robot".to_owned(),
        SubjectOwned::Unknown(_) => "a part of the app".to_owned(),
    }
}

/// What a click on a note opens.
#[derive(Clone, Copy)]
enum Opens {
    File,
    Folder,
}

/// The path of the file of `clip`, which is kept from then on.
async fn file_of(commands: &Commands, clip: ClipId) -> Result<std::path::PathBuf, String> {
    let caller = commands.caller();
    let cx = caller.cx();
    let picture = caller.picture();
    let file = picture.video().file(&cx, clip).await.map_err(|why| why.to_string())?;
    Ok(std::path::PathBuf::from(file.path.as_str()))
}

/// Opens the file of `clip`, or its folder, in the program this PC has for it.
#[cfg(not(target_arch = "wasm32"))]
async fn open(commands: Commands, clip: ClipId, what: Opens) -> Result<Option<String>, String> {
    let path = file_of(&commands, clip).await?;
    let opened = commands.blocking(OPEN_TASK, move || match (what, path.parent()) {
        (Opens::Folder, Some(folder)) => sw_commands::show_folder(folder),
        (Opens::File | Opens::Folder, _) => sw_commands::open_file(&path),
    });
    opened.await.map_err(|why| why.to_string())?.map_err(|why| why.to_string())?;
    Ok(None)
}

/// A browser page starts no program.
#[cfg(target_arch = "wasm32")]
async fn open(_commands: Commands, _clip: ClipId, _what: Opens) -> Result<Option<String>, String> {
    Err("Only the desktop app opens a video".to_owned())
}

/// Writes a second file beside that of `clip` with the mixed sound alone; what it is called.
async fn copy_for_sending(commands: Commands, clip: ClipId) -> Result<Option<String>, String> {
    let path = file_of(&commands, clip).await?;
    let name = path
        .file_stem()
        .map(|stem| format!("{} for sending.mp4", stem.to_string_lossy()))
        .ok_or("The file has no name")?;
    let copy = path.with_file_name(&name);
    let caller = commands.caller();
    let cx = caller.cx();
    let picture = caller.picture();
    let to = copy.to_str().map(ToOwned::to_owned).and_then(|to| ww_api::prelude::MaxLen::new(to).ok());
    let to = to.ok_or("The path of the copy is too long, or no text")?;
    picture.video().save(&cx, clip, to, SavedSounds::Mix).await.map_err(|why| why.to_string())?;
    Ok(Some(format!("{name}, beside the video. It has one sound")))
}

/// The person at the connection of `commands`.
fn person(commands: &Commands) -> Option<ActorId> {
    let connection = commands.caller().cx().connection;
    commands.actors().me(Connection(connection.0)).ok().map(|me| me.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_api::sw_api_types::TrackId;

    /// The person's film waits on connection 0; a card is given to that one alone, and once.
    #[test]
    fn only_the_persons_own_film_gets_the_card_of_the_menu() {
        let ctx = Context::default();
        let own = wire_weaver::ConnectionId::LOCAL;
        let voiced = |starting: &Arc<()>| Voiced {
            connection: own,
            chosen: Chosen { card: "sound:a".to_owned(), voice: None },
            starting: Arc::downgrade(starting),
        };
        let given = |connection| {
            let wanted = VoiceWanted {
                id: VoiceWantedId(1),
                by: ActorId(1),
                connection,
                what: SubjectOwned::Track(TrackId(1)),
                longest: None,
            };
            card_of(&ctx, &wanted).map(|chosen| chosen.card)
        };
        let starting = Arc::new(());
        Across::of(&ctx).with(|shared: &mut Shared| shared.voiced.push(voiced(&starting)));
        assert_eq!(given(wire_weaver::ConnectionId(own.0 + 1)), None, "an agent's waits for an answer");
        assert_eq!(given(own).as_deref(), Some("sound:a"));
        assert_eq!(given(own), None);

        Across::of(&ctx).with(|shared: &mut Shared| shared.voiced.push(voiced(&starting)));
        drop(starting);
        assert_eq!(given(own), None, "the call was answered: its card is given to nobody");
        assert!(Across::of(&ctx).with(|shared: &mut Shared| shared.voiced.is_empty()), "and closed");
    }
}
