//! What stands above the text of a program that ended: how it ended, Resume, Start again and Another program (AI-25).

use crate::area::Outcome;
use egui::Ui;
use sw_agent::{Conversation, KeptHere, Preset};
use ve_theme::{ActionButton, Tone, UiExt as _};

/// What the person chose after the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum After {
    /// The same program with a new conversation.
    Again,
    /// The same program with the conversation it had.
    Resume,
    /// Back to the presets.
    Presets,
}

/// What this PC knows of the conversation a tile had.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Past<'a> {
    /// This PC's file is still being read.
    #[default]
    Unread,
    /// How the tile was last started here; `None` when it never was.
    Read(Option<&'a KeptHere>),
    /// As [Self::Read], and another tile ran the same program in its folder: the last conversation there may be the other's.
    Shared(&'a KeptHere),
}

impl<'a> Past<'a> {
    /// `kept` as this PC's file has it; another tile ran the same program in its folder when `is_shared`.
    pub(crate) const fn of(kept: Option<&'a KeptHere>, is_shared: bool) -> Self {
        match kept {
            Some(kept) if is_shared => Self::Shared(kept),
            kept => Self::Read(kept),
        }
    }
}

/// The conversation that Resume goes on with.
///
/// # Errors
///
/// Why there is none, for the button that is off.
pub(crate) fn conversation(preset: Preset, past: Past<'_>) -> Result<Conversation, &'static str> {
    let (kept, is_shared) = match (preset, past) {
        (Preset::Shell, _) => return Err("A shell has no conversation: start it again"),
        (Preset::Other, _) => return Err("The app knows no conversation of a command: start it again"),
        (_, Past::Unread) => return Err("What this PC keeps of the tile is still being read"),
        (_, Past::Read(None)) => return Err("This PC knows no conversation of this tile"),
        (_, Past::Read(Some(kept))) => (kept, false),
        (_, Past::Shared(kept)) => (kept, true),
    };
    if kept.preset != Some(preset) {
        // the tile ran another program last
        return Err("This PC knows no conversation of this tile");
    }
    match (&kept.conversation, preset) {
        (Some(id), _) => Ok(Conversation::Resume(Some(id.clone()))),
        (None, Preset::Claude) => Err("This PC knows no conversation of this tile"),
        (None, _) if is_shared => Ok(Conversation::Pick),
        (None, _) => Ok(Conversation::Resume(None)),
    }
}

/// What a click on Resume does for `preset` with `conversation`.
const fn resumes(preset: Preset, conversation: &Conversation) -> &'static str {
    match (conversation, preset) {
        (Conversation::Pick, Preset::Gemini) => "Starts Gemini: two tiles ran it in this folder, and /resume in it lists the conversations",
        (Conversation::Pick, _) => "Shows the agent's own list of conversations: two tiles ran it in this folder",
        (Conversation::Resume(None), _) => "Goes on with the last conversation of this folder",
        (Conversation::Resume(Some(_)) | Conversation::New(_), _) => "Goes on with the conversation it had",
    }
}

/// A program that does not run in its tile.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stopped<'a> {
    /// The tile's name.
    pub(crate) name: &'a str,
    /// What it ran.
    pub(crate) preset: Preset,
    /// How it ended; `None` for one that did not run since the project was opened.
    pub(crate) outcome: Option<&'a Outcome>,
    /// What this PC knows of its conversation.
    pub(crate) past: Past<'a>,
    /// Why it cannot start now.
    pub(crate) off: Option<&'static str>,
}

/// Draws the line for `stopped`; what the person chose.
pub(crate) fn ui(ui: &mut Ui, stopped: Stopped<'_>) -> Option<After> {
    let Stopped { name, preset, outcome, past, off } = stopped;
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        let (tone, text) = match outcome {
            Some(outcome) if outcome.is_good => (Tone::Neutral, format!("{name} {}", outcome.text)),
            Some(outcome) => (Tone::Warn, format!("{name} {}", outcome.text)),
            None => (Tone::Neutral, format!("{name} is not running")),
        };
        ui.badge(text, tone, "The program of this tile; its text stays until another one starts");
        let conversation = conversation(preset, past);
        let does = conversation.as_ref().map_or("", |conversation| resumes(preset, conversation));
        let resume = ActionButton::new("Resume", does).primary().disabled_because(off.or(conversation.err()));
        if ui.add(resume).clicked() {
            chosen = Some(After::Resume);
        }
        let again = ActionButton::new("Start again", "Starts the same program with a new conversation").disabled_because(off);
        if ui.add(again).clicked() {
            chosen = Some(After::Again);
        }
        if ui.add(ActionButton::new("Another program", "Shows the programs to choose from")).clicked() {
            chosen = Some(After::Presets);
        }
    });
    chosen
}

#[cfg(test)]
mod tests {
    use super::{Past, conversation, resumes};
    use sw_agent::{Conversation, KeptHere, Preset};

    fn kept(preset: Preset, id: Option<&str>) -> KeptHere {
        KeptHere {
            preset: Some(preset),
            conversation: id.map(str::to_owned),
            ..KeptHere::default()
        }
    }

    #[test]
    fn a_shell_and_a_command_have_nothing_to_resume() {
        for preset in [Preset::Shell, Preset::Other] {
            let kept = kept(preset, None);
            let why = conversation(preset, Past::Read(Some(&kept))).expect_err("no conversation");
            assert!(why.contains("start it again"), "{why}");
        }
    }

    #[test]
    fn an_agent_of_another_pc_says_that_this_one_knows_no_conversation() {
        for preset in [Preset::Claude, Preset::Codex, Preset::Gemini] {
            let why = conversation(preset, Past::Read(None)).expect_err("never started here");
            assert_eq!(why, "This PC knows no conversation of this tile");
        }
        assert!(
            conversation(Preset::Claude, Past::Read(Some(&kept(Preset::Claude, None)))).is_err(),
            "Claude is resumed by its id"
        );
    }

    #[test]
    fn the_kept_id_goes_first_then_the_folders_last_one() {
        let (known, unknown) = (kept(Preset::Claude, Some("6f1c")), kept(Preset::Codex, None));
        let by_id = Conversation::Resume(Some("6f1c".to_owned()));
        assert_eq!(conversation(Preset::Claude, Past::Shared(&known)), Ok(by_id));
        assert_eq!(conversation(Preset::Codex, Past::Read(Some(&unknown))), Ok(Conversation::Resume(None)));
    }

    #[test]
    fn a_conversation_is_resumed_by_the_program_that_had_it_alone() {
        let claude = kept(Preset::Claude, Some("6f1c"));
        for preset in [Preset::Codex, Preset::Gemini] {
            assert!(conversation(preset, Past::Read(Some(&claude))).is_err(), "{preset:?} knows nothing of Claude's id");
        }
    }

    #[test]
    fn two_tiles_of_one_folder_let_the_person_pick() {
        let unknown = kept(Preset::Codex, None);
        assert_eq!(conversation(Preset::Codex, Past::Shared(&unknown)), Ok(Conversation::Pick));
        assert!(resumes(Preset::Gemini, &Conversation::Pick).contains("/resume"), "Gemini shows no list by itself");
    }
}
