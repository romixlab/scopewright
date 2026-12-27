//! The films of the app in its main window (PLAT-82): their chips on the bottom bar, their notes, and the choices of the film
//! tool, which the settings keep.

use eframe::egui;
use im_promise::Runtime;
use sw_commands::Commands;
use sw_settings::VideoSettings;
use sw_video_ui::{Choices, choices, set_choices, tool_width};
use ve_app::Slots;
use ve_dash::Item;
use ve_native::WindowCx;

use crate::settings;
use sw_scene_ui::videos::shown::{Shown, tool};
use sw_scene_ui::videos::{Films, follow};

/// The bottom bar's slot of the films that are made.
const CHIPS: &str = "window.films";

/// The bottom bar's slot of the film tool.
const TOOL: &str = "window.film_tool";

/// The films of the app and what the main window shows of them.
pub(crate) struct WindowFilms {
    films: Films,
    shown: Shown,
    commands: Commands,
    calls: Runtime,
    /// The settings last given to the film tool.
    given: VideoSettings,
    /// The tool's choices last taken for the settings.
    taken: VideoSettings,
}

impl WindowFilms {
    /// The films the session of `commands` asks for, made in the app of the main window of `cc`. Their calls run on `calls`; the film tool starts with the choices of `video`.
    pub(crate) fn new(cc: &WindowCx<'_>, (commands, calls): (&Commands, &Runtime), video: &VideoSettings) -> Self {
        let (films, videographer) = Films::new(&cc.egui_ctx, cc.render_state.clone(), commands);
        commands.use_videographer(videographer);
        set_choices(&cc.egui_ctx, chosen(video));
        Self {
            films,
            shown: Shown::default(),
            commands: commands.clone(),
            calls: calls.clone(),
            given: video.clone(),
            taken: video.clone(),
        }
    }

    /// Begins the films asked for. Once a frame of the main window `ctx`, after its pictures were taken.
    pub(crate) fn frame(&mut self, ctx: &egui::Context) {
        self.films.frame(ctx, &self.commands);
        follow(ctx);
    }

    /// Puts a chip for each film on the bottom bar of `slots`.
    pub(super) fn chips<'a>(&'a mut self, slots: Slots<'a>, ctx: &egui::Context) -> Slots<'a> {
        let app = (&self.commands, &self.calls);
        self.shown.follow(ctx, app, &self.films);
        let width = self.shown.chips_width();
        if width <= 0.0 {
            return slots;
        }
        let item = Item::slot(CHIPS, "Videos", width).flush();
        let item = match self.shown.chips_least() {
            Some(least) => item.pinned(least),
            None => item,
        };
        let (shown, films) = (&mut self.shown, &self.films);
        slots.bottom_left(item).bottom_content(CHIPS, move |ui| shown.chips(ui, app, films))
    }

    /// Draws the notes over the main window, after everything else, and keeps the choices of the film tool in `values`.
    pub(crate) fn over(&mut self, ctx: &egui::Context, values: &mut settings::Copy) {
        let keep_free = values.values().data.keep_free;
        self.shown.over(ctx, (&self.commands, &self.calls), keep_free);
        self.follow_choices(ctx, values);
    }

    /// Gives the film tool settings that changed, else keeps a choice made there. One that could not be kept holds until the
    /// app closes.
    fn follow_choices(&mut self, ctx: &egui::Context, values: &mut settings::Copy) {
        let video = &values.now().video;
        if *video != self.given {
            self.given.clone_from(video);
            self.taken.clone_from(video);
            set_choices(ctx, chosen(video));
            return;
        }
        let now = kept(choices(ctx));
        if now == self.taken {
            return;
        }
        values.shared().keep_video(ctx, &now);
        self.given.clone_from(&values.now().video);
        self.taken = now;
    }

    /// Ends the films with the app, each with its file whole, and removes those of agents that nobody asked for.
    pub(crate) fn end(self) {
        let Self { films, commands, .. } = self;
        drop(films);
        #[cfg(not(target_arch = "wasm32"))]
        for file in commands.clips().unwanted() {
            if let Err(error) = std::fs::remove_file(&file) {
                logweaver_marks::warn!("the video of an agent was not removed: {error}", error: str = &error.to_string());
            }
        }
        #[cfg(target_arch = "wasm32")]
        drop(commands);
    }
}

/// Puts the film tool on the bottom bar of `slots`, at the right end of the drawing tools.
pub(super) fn with_tool<'a>(slots: Slots<'a>, ctx: &egui::Context) -> Slots<'a> {
    slots.bottom_right(Item::slot(TOOL, "Video", tool_width(ctx)).flush()).bottom_content(TOOL, tool)
}

/// The choices of the film tool that the settings `video` keep.
fn chosen(video: &VideoSettings) -> Choices {
    Choices {
        rate: video.frame_rate,
        pointer: video.pointer,
        sound: video.sound,
        card: (!video.card.is_empty()).then(|| video.card.clone()),
    }
}

/// The settings that keep `choices`.
fn kept(choices: Choices) -> VideoSettings {
    let Choices { rate, pointer, sound, card } = choices;
    VideoSettings { frame_rate: rate, pointer, sound, card: card.unwrap_or_default() }
}
