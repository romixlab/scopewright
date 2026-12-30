//! What the person is told of films over the main window: one that is saved or failed, and the question when the disk runs
//! short. A film of an agent gets a quiet line in the bottom bar instead.

use crate::panel::toned;
use crate::words::{clock, ended, size, too_big};
use egui::{Align, Align2, Area, Context, Id, Label, Layout, Order, RichText, Ui, vec2};
use std::time::Duration;
use sw_api::sw_picture_api::video::{ClipId, ClipInfoOwned, ClipStateOwned};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::Bytes;

/// Most notes kept: past it the oldest go; their films stay on the disk.
const NOTES_MAX: usize = 32;

/// How long the quiet line about an agent's film stays, in seconds of egui's time.
const QUIET_STAYS: f64 = 12.0;

/// What the person asked of a film at a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteAsk {
    /// Open it in the player of the PC.
    Play(ClipId),
    /// Show the folder it is in.
    Folder(ClipId),
    /// Write a second file with the mixed sound alone.
    CopyForSending(ClipId),
    /// Move its file to the trash.
    Delete(ClipId),
    /// Film on, though the disk runs short.
    GoOn(ClipId),
    /// End it and keep what it has.
    Stop(ClipId),
}

/// A clip as the session tells it, with the name of the one who made it where that was not the person at this app.
#[derive(Debug, Clone, PartialEq)]
pub struct Told {
    /// The clip.
    pub info: ClipInfoOwned,
    /// Who made it; `None`: the person.
    pub by: Option<String>,
}

/// A note over the window.
#[derive(Debug, Clone, PartialEq)]
enum Note {
    /// The clip is ready, or it failed.
    Settled(ClipInfoOwned),
    /// The disk runs short while the clip called `title` grows; one that is drawn waits for the answer.
    Room { clip: ClipId, title: String, is_drawn: bool },
}

impl Note {
    fn clip(&self) -> ClipId {
        match self {
            Self::Settled(info) => info.clip,
            Self::Room { clip, .. } => *clip,
        }
    }
}

/// The notes about films, oldest first.
#[derive(Debug, Default)]
pub struct Notes {
    list: Vec<Note>,
    /// The settled clips the person was told of.
    told: Vec<ClipId>,
    /// The clips the person was asked about.
    asked: Vec<ClipId>,
    /// The line about an agent's film, the clip where that is ready, and the egui time it goes at.
    quiet: Option<(String, Option<ClipId>, f64)>,
}

impl Notes {
    /// Takes in how the `clips` stand and which of them are `asking` for room on the disk, at the egui time `now`: each is
    /// told of once and asked about once.
    pub fn follow(&mut self, now: f64, clips: &[Told], asking: &[ClipId]) {
        let is_listed = |clip: &ClipId| clips.iter().any(|told| told.info.clip == *clip);
        self.told.retain(is_listed);
        self.asked.retain(is_listed);
        // removed, or answered at another place
        self.list.retain(|note| match note {
            Note::Settled(info) => is_listed(&info.clip),
            Note::Room { clip, .. } => asking.contains(clip),
        });
        self.quiet.take_if(|(.., until)| *until <= now);
        for told in clips {
            let clip = told.info.clip;
            if asking.contains(&clip) && !self.asked.contains(&clip) {
                self.asked.push(clip);
                let is_drawn = matches!(told.info.state, ClipStateOwned::Rendering(_));
                self.list.push(Note::Room { clip, title: told.info.title.to_string(), is_drawn });
            }
            let is_settled = matches!(told.info.state, ClipStateOwned::Ready(_) | ClipStateOwned::Failed { .. });
            if !is_settled || self.told.contains(&clip) {
                continue;
            }
            self.told.push(clip);
            match &told.by {
                Some(who) => {
                    let ready = matches!(told.info.state, ClipStateOwned::Ready(_)).then_some(clip);
                    self.quiet = Some((quiet(who, &told.info), ready, now + QUIET_STAYS));
                }
                None => self.list.push(Note::Settled(told.info.clone())),
            }
        }
        let over = self.list.len().saturating_sub(NOTES_MAX);
        self.list.drain(..over);
    }

    /// Whether there is a line for [Self::show_quiet].
    pub fn is_quiet(&self) -> bool {
        self.quiet.is_some()
    }

    /// Draws the quiet line about an agent's film, while there is one, in the bottom bar. What the person asked: a film that
    /// is clicked is kept.
    pub fn show_quiet(&self, ui: &mut Ui) -> Option<NoteAsk> {
        let (text, ready, until) = self.quiet.as_ref()?;
        let left = until - ui.input(|input| input.time);
        ui.ctx().request_repaint_after(Duration::try_from_secs_f64(left).unwrap_or_default());
        let Some(clip) = *ready else {
            let line = ui.muted_label(text.as_str());
            Tip::new(text.as_str()).text("The video of an agent is over").show(line);
            return None;
        };
        let line = ui.link(text.as_str());
        let about =
            "Shows the video of the agent in its folder and keeps it. Else it goes as the app closes, unless the agent wants the file";
        let line = Tip::new(text.as_str()).text(about).show(line);
        line.clicked().then_some(NoteAsk::Folder(clip))
    }

    /// Draws the notes over the lower right of the window `ctx` draws, the newest lowest; `keep_free` is the setting
    /// `data.keep_free`. What the person asked.
    pub fn show(&mut self, ctx: &Context, keep_free: Bytes<u64>) -> Option<NoteAsk> {
        if self.list.is_empty() {
            return None;
        }
        let t = Tokens::of(ctx, ctx.theme());
        let offset = -vec2(t.space.l, t.chrome.bottom_bar + t.space.l);
        let area = Area::new(Id::unique("sw_video_ui.notes"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, offset);
        let done = area.show(ctx, |ui| stack(ui, &t, &self.list, keep_free)).inner;
        let (clip, ask) = done?;
        let is_over = matches!(ask, None | Some(NoteAsk::GoOn(_) | NoteAsk::Stop(_)));
        if is_over {
            self.list.retain(|note| note.clip() != clip);
        }
        ask
    }
}

/// The quiet line about the film `info` of `who`.
fn quiet(who: &str, info: &ClipInfoOwned) -> String {
    match &info.state {
        ClipStateOwned::Failed { why } => format!("{who}'s video of {} failed: {}", info.title.as_str(), why.as_str()),
        _ => format!("{who} filmed {}, {}", info.title.as_str(), clock(info.length)),
    }
}

/// The clip whose note the person used, and what they asked; `None` for its cross.
type Done = (ClipId, Option<NoteAsk>);

/// Draws `list`, all but its newest under a fold.
fn stack(ui: &mut Ui, t: &Tokens, list: &[Note], keep_free: Bytes<u64>) -> Option<Done> {
    ui.set_width(t.chrome.toast_width);
    ui.spacing_mut().item_spacing.y = t.chrome.toast_gap;
    let mut done = None;
    let mut each = |ui: &mut Ui, notes: &[Note]| {
        for note in notes {
            let used = match note {
                Note::Settled(info) => settled(ui, t, info),
                Note::Room { clip, title, is_drawn } => room(ui, t, (*clip, title, *is_drawn), keep_free),
            };
            done = used.or(done);
        }
    };
    let older = list.len().saturating_sub(usize::from(t.chrome.toast_max));
    let (older, newest) = list.split_at_checked(older).unwrap_or((&[], list));
    if !older.is_empty() {
        let count = format!("{} older", older.len());
        let (header, _) = ve_basics::fold_rest(ui, "sw_video_ui.older", count, |ui| each(ui, older));
        Tip::new("Older notes").text("Shows or hides the notes about videos before these").show(header);
    }
    each(ui, newest);
    done
}

/// Draws the title of a note with its cross; whether that was clicked.
fn head(ui: &mut Ui, title: &str) -> bool {
    let row = ui.horizontal(|ui| {
        let row = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cross = ActionButton::icon("×", format!("Close the note: {title}"), "Takes this note away. The video stays");
            let is_closed = ui.add(cross).clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(title).strong()).truncate())
            });
            is_closed
        });
        row.inner
    });
    row.inner
}

/// Draws the note of a clip that is ready or failed.
fn settled(ui: &mut Ui, t: &Tokens, info: &ClipInfoOwned) -> Option<Done> {
    let clip = info.clip;
    let end = match &info.state {
        ClipStateOwned::Ready(end) => *end,
        ClipStateOwned::Failed { why } => {
            let is_closed = toned(ui, t, Tone::Crit, |ui| {
                let is_closed = head(ui, "There is no video");
                ui.muted_label(format!("{}: {}", info.title.as_str(), why.as_str()));
                is_closed
            });
            return is_closed.then_some((clip, None));
        }
        _ => return None,
    };
    toned(ui, t, Tone::Good, |ui| {
        let title = format!("Video saved, {}, {}", clock(info.length), size(info.bytes));
        let closed = head(ui, &title).then_some((clip, None));
        ui.muted_label(info.title.as_str());
        let missed = info.frames_missed.get();
        let all = u64::from(info.frames.get()) + u64::from(missed);
        let missed = (missed > 0).then(|| format!("{missed} of {all} frames left out: the PC was too slow for them"));
        for line in [ended(end), missed.as_deref(), too_big(info.bytes)].into_iter().flatten() {
            ui.muted_label(line);
        }
        buttons(ui, info).map(|ask| (clip, Some(ask))).or(closed)
    })
}

/// Draws the four buttons of the saved clip `info`.
fn buttons(ui: &mut Ui, info: &ClipInfoOwned) -> Option<NoteAsk> {
    let clip = info.clip;
    let one_sound = (info.sounds.len() < 2).then_some("The video has no second sound: send the file as it is");
    let buttons = [
        (ActionButton::new("Play", "Opens the video in the player of this PC"), NoteAsk::Play(clip)),
        (ActionButton::new("Show in folder", "Opens the folder the video is in"), NoteAsk::Folder(clip)),
        (
            ActionButton::new(
                "Copy for sending",
                "Writes a second file beside it with the mixed sound alone: some chat programs take one sound",
            )
            .disabled_because(one_sound),
            NoteAsk::CopyForSending(clip),
        ),
        (
            ActionButton::new("Delete", "Moves the video to the trash of this PC").tone(Tone::Crit),
            NoteAsk::Delete(clip),
        ),
    ];
    let row = ui.horizontal_wrapped(|ui| {
        let mut asked = None;
        for (button, ask) in buttons {
            if ui.add(button).clicked() {
                asked = Some(ask);
            }
        }
        asked
    });
    row.inner
}

/// Draws the question about the disk while the `clip` called `title` grows, or while its drawing waits.
fn room(ui: &mut Ui, t: &Tokens, (clip, title, is_drawn): (ClipId, &str, bool), keep_free: Bytes<u64>) -> Option<Done> {
    let (now, goes_on, stops) = if is_drawn {
        (
            "The video waits until you answer, and is given up at the last 1 GB",
            "Draws on. You are not asked again for this video",
            "Gives the video up: no file is left",
        )
    } else {
        (
            "The video goes on until you answer, and ends by itself at the last 1 GB",
            "Films on. You are not asked again for this video",
            "Ends the video and keeps what it has",
        )
    };
    toned(ui, t, Tone::Warn, |ui| {
        ui.strong(format!("Less than {} is left on the disk. Go on with the video?", size(keep_free)));
        ui.muted_label(format!("{title}. {now}"));
        let row = ui.horizontal(|ui| {
            let goes_on = ActionButton::new("Go on", goes_on);
            let goes_on = ui.add(goes_on).clicked().then_some(NoteAsk::GoOn(clip));
            let stops = ActionButton::new("Stop", stops);
            ui.add(stops).clicked().then_some(NoteAsk::Stop(clip)).or(goes_on)
        });
        row.inner.map(|ask| (clip, Some(ask)))
    })
}
