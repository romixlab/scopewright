//! How a browser page draws (PLAT-6): the bottom bar's word for it, and the Settings window's page that picks WebGPU or
//! WebGL2, kept by the page for its next start. The desktop app has neither: there wgpu takes the system's own.

use std::sync::{Arc, Mutex, PoisonError};
use ve_dash::Item;
use ve_gpu::web::Choice;
use ve_theme::segments::{Segment, SegmentSize, Segments};
use ve_theme::settings::{Setting, SettingsUi};

/// The Settings window's page: its key, title and what it is about.
const PAGE: (&str, &str, &str) = ("drawing", "Drawing", "Which graphics interface of the browser the app draws with");

/// The key of the Settings window's page, and the id of the bottom bar's entry that opens it.
pub(crate) const KEY: &str = PAGE.0;

/// A backend this page cannot draw with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// The backend, never `Auto`.
    pub backend: Choice,
    /// Why, in full sentences.
    pub why: String,
    /// The browser offered it, and its start failed.
    pub failed: bool,
}

impl Refused {
    /// The backend's name, as the person reads it.
    #[must_use]
    pub fn name(&self) -> &'static str {
        name(self.backend)
    }
}

/// What the page draws with, and what keeps another choice for its next start.
pub struct Drawing {
    /// What this start draws with, such as `WebGL2`.
    pub in_use: &'static str,
    /// The setting as kept.
    pub setting: Choice,
    /// The backend the page's address asks for: the setting waits for an address without it.
    pub forced: Option<Choice>,
    /// The backends this page cannot draw with.
    pub refused: Vec<Refused>,
    /// Keeps the setting; the error says why it could not.
    pub keep: Box<dyn Fn(Choice) -> Result<(), String> + Send + Sync>,
}

impl Drawing {
    fn wanted(&self) -> Choice {
        self.forced.unwrap_or(self.setting)
    }

    fn why_not(&self, backend: Choice) -> Option<&str> {
        self.refused.iter().find(|refused| refused.backend == backend).map(|refused| refused.why.as_str())
    }

    /// What to tell the person at the start: the backend asked for, or one the browser offered, that did not start.
    pub(crate) fn fell_back(&self) -> Option<String> {
        let refused = self.refused.iter().find(|refused| refused.failed || refused.backend == self.wanted())?;
        Some(format!("Draws with {}, not {}. {}", self.in_use, name(refused.backend), refused.why))
    }

    /// Why the page draws with what it does.
    fn reason(&self) -> String {
        if let Some(told) = self.fell_back() {
            return told;
        }
        let in_use = self.in_use;
        match (self.forced, self.setting, self.why_not(Choice::WebGpu)) {
            (Some(Choice::WebGpu | Choice::WebGl), ..) => format!("Draws with {in_use}, as ?renderer= in the page's address says."),
            (None, Choice::WebGpu | Choice::WebGl, _) => format!("Draws with {in_use}, as the Renderer setting says."),
            (_, _, Some(why)) => format!("Draws with {in_use}. {why}"),
            (_, _, None) => format!("Draws with {in_use}, which the app takes where the browser offers it."),
        }
    }
}

/// The app's [Drawing], kept in the egui context, and why the last choice was not kept.
type Shared = Arc<Mutex<(Drawing, Option<String>)>>;

fn key() -> egui::Id {
    egui::Id::unique("scopewright::drawing")
}

fn shared(ctx: &egui::Context) -> Option<Shared> {
    ctx.data(|data| data.get_temp::<Shared>(key()))
}

/// Shows `drawing` in the bottom bar and in the Settings window from now on.
pub(crate) fn show(ctx: &egui::Context, drawing: Drawing) {
    let shared: Shared = Arc::new(Mutex::new((drawing, None)));
    ctx.data_mut(|data| data.insert_temp(key(), shared));
}

/// The bottom bar's entry, where the app runs in a browser: what the page draws with, why, and the way to change it.
pub(crate) fn item(ctx: &egui::Context) -> Option<Item> {
    let shared = shared(ctx)?;
    let shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
    let drawing = &shared.0;
    Some(Item::button(KEY, drawing.in_use).hover(format!("{} Click to open the Drawing settings.", drawing.reason())))
}

/// Declares the page on the Settings window, where the app runs in a browser.
pub(crate) fn declare(ctx: &egui::Context, s: &mut SettingsUi<'_>) {
    let Some(shared) = shared(ctx) else {
        return;
    };
    let mut shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
    let (drawing, problem) = &mut *shared;
    let (page, title, about) = PAGE;
    s.category(page, title, about, |s| {
        let mut picked = drawing.setting;
        let row = Setting::new("drawing.renderer", "Renderer")
            .description(described(drawing))
            .keywords(&["WebGPU", "WebGL", "graphics", "GPU", "backend"])
            .default_text("Auto")
            .problem(problem.clone());
        s.value(row, &mut picked, &Choice::Auto, |ui, picked| {
            let items = Choice::ALL.map(|choice| (choice, Segment::text(name(choice), tip(choice)).off_because(drawing.why_not(choice))));
            let control = Segments::new("drawing-renderer").choice(picked, items).size(SegmentSize::Large);
            if let Some(choice) = control.show(ui).picked {
                *picked = choice;
            }
        });
        if picked != drawing.setting {
            *problem = (drawing.keep)(picked).err();
            if problem.is_none() {
                drawing.setting = picked;
            }
        }
    });
}

fn described(drawing: &Drawing) -> String {
    let in_use = drawing.in_use;
    let next = if drawing.forced.is_some() {
        "?renderer= in the page's address goes before this setting: remove it there to follow the setting."
    } else {
        "Another choice takes effect when the page is loaded again."
    };
    let refused = drawing.refused.iter().map(|refused| format!(" {} is off: {}", name(refused.backend), refused.why));
    format!("Draws with {in_use} now. {next}{}", refused.collect::<String>())
}

fn name(choice: Choice) -> &'static str {
    match choice {
        Choice::Auto => "Auto",
        Choice::WebGpu => "WebGPU",
        Choice::WebGl => "WebGL2",
    }
}

fn tip(choice: Choice) -> &'static str {
    match choice {
        Choice::Auto => "WebGPU where the browser offers it, WebGL2 elsewhere",
        Choice::WebGpu => "WebGPU first, WebGL2 where it does not start",
        Choice::WebGl => "WebGL2 first, WebGPU where it does not start",
    }
}
