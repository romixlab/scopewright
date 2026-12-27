//! The person's side of a film, headless through `egui_kittest`: widgets found by their label, the pointer and the keys as a
//! person's, sound cards that count who opens them.

mod ask;
mod notes;
mod running;
mod tool;

use egui::accesskit::Role;
use egui::{Ui, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_actors::{Actors, Settings as ActorSettings};
use sw_api::sw_api_types::{ActorId, cut_list, cut_text};
use sw_api::sw_picture_api::video::{ClipEnd, ClipId, ClipInfoOwned, ClipSound, ClipSpan, ClipStateOwned};
use sw_commands::{Commands, SettledTasks};
use sw_devices::{VoiceCard, VoiceSource};
use sw_session_host::{Clock as _, SystemClock};
use sw_video::FakeVoices;
use sw_video_ui::Ears;
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_si::{Bytes, Count};

/// An app with two sound cards, without a window.
struct App {
    commands: Commands,
    calls: Runtime,
    voices: Arc<FakeVoices>,
}

impl App {
    fn ears(&self) -> Ears<'_> {
        let voices: Arc<dyn VoiceSource> = self.voices.clone();
        Ears {
            commands: &self.commands,
            calls: &self.calls,
            voices: Some(voices),
        }
    }
}

/// A window of `size` that `ui` draws with the state `make` gives; what a frame starts has ended by the next one.
fn window<S: 'static>(size: Vec2, make: impl FnOnce(App) -> S, ui: impl FnMut(&mut S, &mut Ui) + 'static) -> Harness<'static, S> {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", ActorSettings::default(), clock.now()).expect("the person joins");
    let tasks = Arc::new(SettledTasks::new());
    let commands = Commands::new(Arc::new(actors), clock, tasks.clone(), [7; 16]);
    let (calls, manual) = Runtime::manual(Wake::None, Settings::default());
    let card = |key: &str, name: &str| VoiceCard { key: key.to_owned(), name: name.to_owned(), is_recorded: false };
    let voices = Arc::new(FakeVoices::new(vec![card("sound:a", "Desk microphone"), card("sound:b", "Headset")]));
    let state = make(App { commands, calls, voices });
    let mut h = sw_ui_testkit::settled_with(size, (manual, tasks), ui, state);
    ve_theme::setup(&h.ctx);
    h.run_steps(3);
    h
}

/// Clicks the button `label` and draws until its work is done.
fn press<S>(h: &mut Harness<'_, S>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(4);
}

fn is_off<S>(h: &Harness<'_, S>, label: &str) -> bool {
    h.get_by_role_and_label(Role::Button, label).accesskit_node().is_disabled()
}

/// The clip `number` of the timeline, 42 seconds long, with the data's sound and a voice.
fn clip(number: u32, state: ClipStateOwned) -> ClipInfoOwned {
    ClipInfoOwned {
        clip: ClipId(number),
        title: cut_text("Timeline"),
        by: ActorId(1),
        state,
        size: [640, 480],
        length: ClipSpan::new(42_000_000_000),
        bytes: Bytes::new(9_100_000),
        frames: Count::new(882),
        frames_missed: Count::new(0),
        sounds: cut_list([ClipSound::Mix, ClipSound::Data, ClipSound::Voice]),
        blanked: cut_list([]),
        shows: cut_list([]),
    }
}

/// [clip], saved.
fn saved(number: u32) -> ClipInfoOwned {
    clip(number, ClipStateOwned::Ready(ClipEnd::Done))
}
