//! How a browser page draws (PLAT-6): the Settings window's page that picks WebGPU or WebGL2, kept by the page for its
//! next start. The desktop app has no such page: there wgpu takes the system's own.

use std::sync::{Arc, Mutex, PoisonError};
use ve_gpu::web::Choice;
use ve_theme::segments::{Segment, SegmentSize, Segments};
use ve_theme::settings::{Setting, SettingsUi};

/// The Settings window's page: its key, title and what it is about.
const PAGE: (&str, &str, &str) = ("drawing", "Drawing", "Which graphics interface of the browser the app draws with");

/// What the page draws with, and what keeps another choice for its next start.
pub struct Drawing {
    /// What this start draws with, such as `WebGL2`.
    pub in_use: &'static str,
    /// The setting as kept.
    pub setting: Choice,
    /// The page's address forces a backend: the setting waits for an address without it.
    pub forced: bool,
    /// Keeps the setting; the error says why it could not.
    pub keep: Box<dyn Fn(Choice) -> Result<(), String> + Send + Sync>,
}

/// The app's [Drawing], kept in the egui context, and why the last choice was not kept.
type Shared = Arc<Mutex<(Drawing, Option<String>)>>;

fn key() -> egui::Id {
    egui::Id::new("scopewright::drawing")
}

/// Shows `drawing` in the Settings window from now on.
pub(crate) fn show(ctx: &egui::Context, drawing: Drawing) {
    let shared: Shared = Arc::new(Mutex::new((drawing, None)));
    ctx.data_mut(|data| data.insert_temp(key(), shared));
}

/// Declares the page on the Settings window, where the app runs in a browser.
pub(crate) fn declare(ctx: &egui::Context, s: &mut SettingsUi<'_>) {
    let Some(shared) = ctx.data(|data| data.get_temp::<Shared>(key())) else {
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
            let items = Choice::ALL.map(|choice| (choice, Segment::text(name(choice), tip(choice))));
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
    if drawing.forced {
        format!("Draws with {in_use} now, as ?renderer= in the page's address says. Remove it there to follow this setting.")
    } else {
        format!("Draws with {in_use} now. Another choice takes effect when the page is loaded again.")
    }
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
        Choice::WebGpu => "WebGPU alone: the app does not start in a page without it, such as one over plain http",
        Choice::WebGl => "WebGL2 alone: runs in every current browser",
    }
}
