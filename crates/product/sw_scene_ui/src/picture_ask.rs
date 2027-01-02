//! The person's way to a picture of a tile or of the whole window (FILE-41): a dialog with what to take and the format, then the
//! system's dialog for the file, then the command that an agent calls too, `picture.save` or `picture.save_window`.
//!
//! The picture is of a later frame than the dialog's last one, so the dialog is not on it.

use egui::{Context, RadioButton, ScrollArea, StrokeKind, Ui};
use std::path::PathBuf;
use sw_api::Caller;
use sw_api::sw_api_types::TileNumber;
use sw_api::sw_picture_api::{Pictures as _, SubjectOwned};
use sw_panels::{Api, Failed, Started};
use ve_theme::props::{PropertyRow, Segmented, hint};
use ve_theme::{ActionButton, Dialog, DialogOutcome, Tip, Tokens};
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::Percent;

use crate::scene::{self, Tile};

/// The title of the dialog.
pub const TITLE: &str = "Export a tile as a picture";
/// The button that goes on to the file.
pub const EXPORT: &str = "Export…";
/// The choice of everything in the window.
pub const WINDOW: &str = "Whole window";
/// The button that writes nothing.
const CANCEL: &str = "Cancel";

/// The name of the task that asks for the file and has it written.
const TASK: &str = "picture.ask";
/// The width of the dialog, in points.
const WIDTH: f32 = 420.0;
/// The height of the list of tiles, in points; a longer one scrolls.
const LIST_HEIGHT: f32 = 260.0;

const NOT_SHOWN: &str = "It is behind another tab or on another page: bring it to the front first";
const NO_CHOICE: &str = "Choose a tile or the whole window first";
const NO_FILES: &str = "The browser gives no files: use the app on a PC";

/// What the picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Tile(TileNumber),
    Window,
}

/// What kind of file it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Svg,
    Png,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Png => "png",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Svg => "SVG picture",
            Self::Png => "PNG picture",
        }
    }
}

/// The choice while the dialog is open.
#[derive(Debug, Clone, Copy)]
struct Choice {
    what: Option<What>,
    format: Format,
}

/// The dialog and the pictures on their way to their files.
pub struct PictureAsk {
    api: Api,
    choice: Option<Choice>,
    /// Each gives the path it wrote, or nothing when the person gave none.
    sent: Started<Option<String>>,
}

impl PictureAsk {
    /// None asked for yet; the commands go out on `api`, as the person.
    pub fn new(api: Api) -> Self {
        Self { api, choice: None, sent: Started::new() }
    }

    /// Opens the dialog; the format is an SVG until the person chooses another.
    pub fn open(&mut self) {
        self.choice = Some(Choice { what: None, format: Format::Svg });
    }

    /// Draws the dialog while it is open. Gives what there is to say: each file written, or why one was not.
    pub fn poll(&mut self, ctx: &Context) -> Vec<Result<String, String>> {
        let mut said: Vec<_> = self.sent.poll().into_iter().filter_map(told).collect();
        if let Some(mut choice) = self.choice {
            let shown = scene::own(ctx);
            let tiles = shown.as_ref().map_or(&[][..], |shown| &shown.tiles);
            match choice.ui(ctx, tiles) {
                None => self.choice = Some(choice),
                Some(is_export) => {
                    self.choice = None;
                    let sent = is_export.then(|| self.send(ctx, choice, tiles));
                    said.extend(sent.and_then(Result::err).map(Err));
                    // the next frame is without the dialog
                    ctx.request_repaint();
                }
            }
        }
        said
    }

    /// Asks for the file of `choice` and has it written.
    fn send(&mut self, ctx: &Context, Choice { what, format }: Choice, tiles: &[Tile]) -> Result<(), String> {
        let what = what.ok_or(NO_CHOICE)?;
        let asked = ask(ctx, title_of(what, tiles), format).ok_or(NO_FILES)?;
        let started = self.sent.start(|| sw_panels::spawn(&self.api, TASK, move |api| save(api, what, format, asked)));
        started.map_err(|full| format!("The picture was not exported: {full}"))
    }
}

/// What is said of one that ended; nothing when the person gave no file.
fn told<E: core::fmt::Display>(ended: Result<Option<String>, E>) -> Option<Result<String, String>> {
    match ended {
        Ok(path) => Some(Ok(format!("The picture is in {}", path?))),
        Err(why) => Some(Err(format!("The picture was not exported: {why}"))),
    }
}

/// What the file of `what` is first called.
fn title_of(what: What, tiles: &[Tile]) -> &str {
    match what {
        What::Window => "Window",
        What::Tile(number) => {
            let tile = tiles.iter().find(|tile| tile.seen.tile == number);
            tile.map_or("Tile", |tile| tile.seen.title.as_str())
        }
    }
}

/// The path the person gives a file made of `title`; `None` where there are no files.
#[cfg(not(target_arch = "wasm32"))]
fn ask(ctx: &Context, title: &str, format: Format) -> Option<BoxFuture<'static, Result<Option<PathBuf>, String>>> {
    let name = format!("{}.{}", sw_export_ui::file_name(title), format.extension());
    Some(sw_export_ui::picker(ctx)?.save(PathBuf::from(name), format.label().to_owned(), format.extension().to_owned()))
}

#[cfg(target_arch = "wasm32")]
fn ask(_ctx: &Context, _title: &str, format: Format) -> Option<BoxFuture<'static, Result<Option<PathBuf>, String>>> {
    // named for the PC alone, which has the dialog
    let _ = (format.label(), format.extension());
    None
}

/// Writes `what` to the file the person gives; its path, or `None` when they gave none.
async fn save(
    api: Caller,
    what: What,
    format: Format,
    asked: BoxFuture<'static, Result<Option<PathBuf>, String>>,
) -> Result<Option<String>, Failed> {
    let Some(path) = asked.await.map_err(Failed::new)? else {
        return Ok(None);
    };
    let text = ending(path, format.extension()).into_os_string().into_string();
    let text = text.map_err(|path| Failed::new(format!("{} is no text", path.display())))?;
    let Ok(path) = MaxLen::new(text.clone()) else {
        return Err(Failed::new("its path is too long"));
    };
    let (cx, full) = (api.cx(), Percent::new(100));
    match what {
        What::Tile(tile) => api.picture().save(&cx, SubjectOwned::Tile(tile), full, path).await?,
        What::Window => api.picture().save_window(&cx, full, path).await?,
    };
    Ok(Some(text))
}

/// `path` with `extension` behind it, unless it ends so already: the command takes the format from it.
fn ending(path: PathBuf, extension: &str) -> PathBuf {
    if path.extension().is_some_and(|has| has.eq_ignore_ascii_case(extension)) {
        return path;
    }
    let mut named = path.into_os_string();
    named.push(".");
    named.push(extension);
    named.into()
}

impl Choice {
    /// Draws the dialog over `tiles`; once it closes, whether the picture is exported.
    fn ui(&mut self, ctx: &Context, tiles: &[Tile]) -> Option<bool> {
        self.outline(ctx, tiles);
        let outcome = Dialog::new("sw_scene_ui.picture_ask", TITLE).width(WIDTH).show(ctx, |ui, answers| {
            ScrollArea::vertical().max_height(LIST_HEIGHT).show(ui, |ui| self.what_ui(ui, tiles));
            ui.add_space(Tokens::of_ui(ui).space.m);
            self.format_ui(ui);
            answers.button(ActionButton::new(CANCEL, "Write no file (Esc)"), false);
            let export = ActionButton::new(EXPORT, "Say where the file goes; a file that is there already is not replaced");
            answers.button(export.primary().disabled_because(self.blocked(tiles)), true);
        })?;
        Some(matches!(outcome, DialogOutcome::Answer(true)))
    }

    /// Why nothing can be exported as chosen.
    fn blocked(&self, tiles: &[Tile]) -> Option<&'static str> {
        if cfg!(target_arch = "wasm32") {
            return Some(NO_FILES);
        }
        match self.what {
            None => Some(NO_CHOICE),
            Some(What::Window) => None,
            Some(What::Tile(number)) => {
                let is_shown = tiles.iter().any(|tile| tile.seen.tile == number && tile.place.is_some());
                (!is_shown).then_some(NOT_SHOWN)
            }
        }
    }

    /// Outlines the tile chosen where it is: two may have the same title.
    fn outline(&self, ctx: &Context, tiles: &[Tile]) {
        let Some(What::Tile(number)) = self.what else { return };
        let chosen = tiles.iter().find(|tile| tile.seen.tile == number);
        if let Some(place) = chosen.and_then(|tile| tile.place) {
            let tokens = Tokens::of(ctx, ctx.theme());
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("sw_scene_ui.picture_ask.outline")));
            painter.rect_stroke(place.rect, tokens.radius.s, egui::Stroke::new(2.0, tokens.colors.accent), StrokeKind::Inside);
        }
    }

    /// The window and its tiles, one to choose.
    fn what_ui(&mut self, ui: &mut Ui, tiles: &[Tile]) {
        self.radio(ui, (What::Window, WINDOW), ("Everything in this window, also what belongs to no project", None));
        for tile in tiles {
            let why = tile.place.is_none().then_some(NOT_SHOWN);
            let what = What::Tile(tile.seen.tile);
            self.radio(ui, (what, &tile.seen.title), ("This tile as it is on screen now; it is outlined once chosen", why));
        }
    }

    fn radio(&mut self, ui: &mut Ui, (what, name): (What, &str), (about, off): (&str, Option<&'static str>)) {
        let button = RadioButton::new(self.what == Some(what), name);
        let shown = ui.add_enabled(off.is_none(), button);
        if Tip::new(name).text(about).off_because(off).show(shown).clicked() {
            self.what = Some(what);
        }
    }

    fn format_ui(&mut self, ui: &mut Ui) {
        PropertyRow::new("Format").tooltip("What kind of file it is").inline().show(ui, |ui| {
            Segmented::new(&mut self.format)
                .id_salt("sw_scene_ui.picture_ask.format")
                .item(
                    Format::Svg,
                    "SVG",
                    "Shapes and text, sharp at any size, with the names of tiles, lanes and controls",
                )
                .item(Format::Png, "PNG", "Pixels, as many as the screen has")
                .show(ui);
        });
        hint(ui, "It has the theme on screen. For the other one, change the theme and export again.");
    }
}

/// The dialog for the file, which a test answers in the place of the system's.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub use sw_export_ui::{SavePicker, set_picker};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_ends_in_the_format_chosen() {
        for (given, ends) in [
            ("a", "a.svg"),
            ("a.svg", "a.svg"),
            ("a.SVG", "a.SVG"),
            ("run 1.5 V", "run 1.5 V.svg"),
            ("a.png", "a.png.svg"),
        ] {
            assert_eq!(ending(PathBuf::from(given), "svg"), PathBuf::from(ends), "{given}");
        }
    }

    #[test]
    fn nothing_is_exported_before_a_choice_or_of_a_tile_that_went() {
        let choice = |what| Choice { what, format: Format::Svg };
        assert_eq!(choice(None).blocked(&[]), Some(NO_CHOICE));
        assert_eq!(choice(Some(What::Tile(TileNumber(3)))).blocked(&[]), Some(NOT_SHOWN));
        assert_eq!(choice(Some(What::Window)).blocked(&[]), None);
    }

    #[test]
    fn a_dialog_closed_without_a_file_says_nothing() {
        assert_eq!(told::<String>(Ok(None)), None);
        let failed = told(Err("the disk is full")).expect("it is said");
        assert!(failed.is_err_and(|why| why.contains("the disk is full")));
    }
}
