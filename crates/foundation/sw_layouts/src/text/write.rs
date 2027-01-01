//! Writes a layout as text.

use super::page::{MAIN, Page, Slot, Stands, frame_told, tiles_of};
use super::value::{Fields, decimal, write_fields};
use super::{SHELL, Tracks, VERSION};
use crate::Layout;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use ww_kdl::{Shown, Writer};

/// What the first line says.
const HEAD: &str = "// The windows of the app and the tiles in them. A change here moves, opens and closes tiles.";

/// `layout` as text, its tracks by the names `tracks` has for them. [read](super::read) gives it back.
#[must_use]
pub fn write(layout: &Layout, tracks: &dyn Tracks) -> String {
    let mut out = Writer::new();
    let shell = Shell::of(&layout.shell);
    out.node("layout").property("version", Shown::Whole(VERSION));
    if let Some((shell, tiles)) = shell.as_ref().and_then(|shell| shell.version) {
        out.property("shell", Shown::Whole(shell)).property("tiles", Shown::Whole(tiles));
    }
    out.end();
    for role in &layout.roles {
        write_named(&mut out, ("role", "role"), role, tracks);
    }
    for widget in &layout.widgets {
        write_named(&mut out, ("widget", "kind"), widget, tracks);
    }
    match shell {
        Some(shell) => shell.write(&mut out, tracks),
        None => write_block(&mut out, "arrangement", &layout.shell, tracks),
    }
    format!("{HEAD}\n{}", out.finish())
}

/// Writes `value` as the node `node`, with its field `name` as the argument.
fn write_named(out: &mut Writer, (node, name): (&str, &str), value: &impl Serialize, tracks: &dyn Tracks) {
    let Ok(Value::Object(mut fields)) = serde_json::to_value(value) else {
        return;
    };
    let Some(Value::String(named)) = fields.remove(name) else {
        return;
    };
    fields.retain(|_, value| !value.is_null());
    out.node(node).argument(Shown::Text(&named));
    if fields.is_empty() {
        return out.end();
    }
    out.open();
    write_fields(out, &fields, tracks);
    out.close();
}

/// Writes `value` whole in a node called `node`.
fn write_block(out: &mut Writer, node: &str, value: &Value, tracks: &dyn Tracks) {
    out.node(node).open();
    let whole: Fields = Map::from_iter([("saved".to_owned(), value.clone())]);
    write_fields(out, &whole, tracks);
    out.close();
}

/// Writes those of `fields` not `known` as the node `more`.
fn write_more(out: &mut Writer, fields: &Fields, known: &[&str], tracks: &dyn Tracks) {
    let mut more = fields.iter().filter(|(name, _)| !known.contains(&name.as_str())).peekable();
    if more.peek().is_some() {
        out.node("more").open();
        write_fields(out, more, tracks);
        out.close();
    }
}

/// An arrangement of a form that the text has a tree for.
struct Shell<'v> {
    windows: &'v [Value],
    /// The version of the shell's form, and of the app's tiles in it.
    version: Option<(u32, u32)>,
    pages: Option<&'v Fields>,
    /// All that the shell saved.
    all: Option<&'v Fields>,
}

impl<'v> Shell<'v> {
    fn of(arrangement: &'v Value) -> Option<Self> {
        let empty = Self { windows: &[], version: None, pages: None, all: None };
        if arrangement.is_null() {
            return Some(empty);
        }
        let fields = arrangement.as_object()?;
        if fields.keys().any(|name| !matches!(name.as_str(), "windows" | "shell")) {
            return None;
        }
        let with_windows = Self { windows: windows_of(fields)?, ..empty };
        match fields.get("shell").filter(|shell| !shell.is_null()) {
            Some(shell) => with_windows.with_tiles(shell),
            None => Some(with_windows),
        }
    }

    /// This, with the tiles of `shell`, the form the shell itself saved.
    fn with_tiles(self, shell: &'v Value) -> Option<Self> {
        let all = shell.as_object()?;
        let version = version_of(all)?;
        let desks = all.get("desks")?.as_object()?;
        let is_known = u64::from(version.0) == SHELL && desks.keys().all(String::is_empty);
        let pages = match desks.get("") {
            Some(pages) => Some(pages.as_object()?),
            None => None,
        };
        is_known.then_some(Self { version: Some(version), pages, all: Some(all), ..self })
    }

    fn write(&self, out: &mut Writer, tracks: &dyn Tracks) {
        for window in self.windows {
            write_window(out, window);
        }
        for (name, desk) in self.pages.into_iter().flatten() {
            out.node("page").argument(Shown::Word(name));
            match Page::of(desk) {
                Some(page) => PageText { page: &page, tracks }.write(out),
                None => {
                    out.open();
                    write_block(out, "form", desk, tracks);
                    out.close();
                }
            }
        }
        if let Some(all) = self.all {
            write_more(out, all, &["version", "desks"], tracks);
        }
    }
}

/// The windows of projects in an arrangement's `fields`, where the text has a form for each.
fn windows_of(fields: &Fields) -> Option<&[Value]> {
    let windows = match fields.get("windows") {
        Some(windows) => windows.as_array()?.as_slice(),
        None => &[],
    };
    windows.iter().all(is_window).then_some(windows)
}

/// The version of the form of `shell`, and of the app's tiles in it.
fn version_of(shell: &Fields) -> Option<(u32, u32)> {
    let version = shell.get("version")?;
    let number = |at: usize| version.get(at)?.as_u64().and_then(|number| u32::try_from(number).ok());
    Some((number(0)?, number(1)?))
}

/// The sides of a window's rect, in the order the arrangement has them.
pub(super) const RECT: [&str; 4] = ["x", "y", "width", "height"];

/// Whether `window`, the window of a project, has a form in the text.
fn is_window(window: &Value) -> bool {
    let Some(fields) = window.as_object() else {
        return false;
    };
    let is_known = fields.keys().all(|name| matches!(name.as_str(), "project" | "rect"));
    let is_rect = |rect: &Value| {
        let is_side = |side: &Value| side.as_number().is_some_and(|side| decimal(side).is_some());
        rect.as_array().is_some_and(|sides| sides.len() == RECT.len() && sides.iter().all(is_side))
    };
    is_known && fields.get("project").is_some_and(Value::is_string) && fields.get("rect").is_none_or(is_rect)
}

fn write_window(out: &mut Writer, window: &Value) {
    let project = window.get("project").and_then(Value::as_str).unwrap_or_default();
    out.node("project-window").argument(Shown::Text(project));
    let sides = window.get("rect").and_then(Value::as_array).into_iter().flatten();
    for (name, side) in RECT.into_iter().zip(sides) {
        if let Some(side) = side.as_number().and_then(decimal) {
            out.property(name, Shown::Number(side, None));
        }
    }
    out.end();
}

/// What a container says of a tile in it.
#[derive(Clone, Copy, Default)]
struct InIt<'v> {
    /// The share of a split.
    share: Option<&'v Value>,
    /// It is the tab in front.
    is_front: bool,
}

/// Writes a page.
struct PageText<'p, 'v> {
    page: &'p Page<'v>,
    tracks: &'p dyn Tracks,
}

impl<'v> PageText<'_, 'v> {
    /// Ends the node of the page with all in it.
    fn write(&self, out: &mut Writer) {
        let desk = self.page.desk;
        out.text("title", desk.get("title").and_then(Value::as_str).unwrap_or_default()).open();
        self.write_window(out, MAIN);
        for window in self.page.windows() {
            out.node("window").argument(Shown::Whole(window)).open();
            self.write_window(out, window);
            out.close();
        }
        let order = desk.get("shown").and_then(Value::as_array).into_iter().flatten();
        let order: Vec<u32> = order.filter_map(|number| u32::try_from(number.as_u64()?).ok()).collect();
        if !order.is_empty() {
            out.node("last-shown");
            for number in order {
                out.argument(Shown::Whole(number));
            }
            out.end();
        }
        write_more(out, desk, &["title", "widgets", "tree", "extra", "shown"], self.tracks);
        out.close();
    }

    /// Writes the tiles of `window`: its tree, then those outside of it.
    fn write_window(&self, out: &mut Writer, window: u32) {
        let mut met = BTreeSet::new();
        if let Some(tree) = self.page.tree(window)
            && let Some((tiles, root)) = tiles_of(tree).zip(tree.get("root"))
        {
            self.write_tile(out, (tiles, root, window), InIt::default(), &mut met);
        }
        let of_window = || self.page.slots.iter().filter(|slot| slot.window == window);
        let loose = of_window().filter(|slot| slot.stands == Stands::Docked && !met.contains(&slot.number));
        self.write_group(out, "loose", loose);
        self.write_group(out, "floating", of_window().filter(|slot| slot.stands == Stands::Floating));
        self.write_group(out, "alone", of_window().filter(|slot| slot.stands == Stands::Alone));
    }

    fn write_group<'s>(&self, out: &mut Writer, name: &str, slots: impl Iterator<Item = &'s Slot<'v>>)
    where
        'v: 's,
    {
        let mut slots = slots.peekable();
        if slots.peek().is_none() {
            return;
        }
        out.node(name).open();
        for slot in slots {
            self.write_slot(out, slot, InIt::default());
        }
        out.close();
    }

    /// Writes the container or the pane `id` of `tiles`; a pane whose tile is elsewhere by now is left out.
    fn write_tile(&self, out: &mut Writer, (tiles, id, window): (&Fields, &Value, u32), in_it: InIt<'_>, met: &mut BTreeSet<u32>) {
        let Some(tile) = id.as_u64().and_then(|id| tiles.get(&id.to_string())) else {
            return;
        };
        if let Some(pane) = tile.get("Pane") {
            if let Some(slot) = self.page.docked(pane, window) {
                met.insert(slot.number);
                self.write_slot(out, slot, in_it);
            }
            return;
        }
        let Some(container) = tile.get("Container") else { return };
        let (linear, tabs) = (container.get("Linear"), container.get("Tabs"));
        let name = match linear.and_then(|linear| linear.get("dir")).and_then(Value::as_str) {
            Some("Vertical") => "column",
            Some(_) => "row",
            None => "tabs",
        };
        out.node(name);
        write_in_it(out, in_it);
        let children = linear.or(tabs).and_then(|held| held.get("children")).and_then(Value::as_array);
        out.open();
        for child in children.into_iter().flatten() {
            let share = || linear?.get("shares")?.get("shares")?.get(child.as_u64()?.to_string());
            let active = tabs.and_then(|tabs| tabs.get("active"));
            let in_it = InIt { share: share(), is_front: active == Some(child) };
            self.write_tile(out, (tiles, child, window), in_it, met);
        }
        out.close();
    }

    fn write_slot(&self, out: &mut Writer, slot: &Slot<'_>, in_it: InIt<'_>) {
        out.node("tile").argument(Shown::Whole(slot.number)).argument(Shown::Text(slot.kind));
        write_in_it(out, in_it);
        let shows = || slot.widget.iter().filter(|(name, _)| *name != "type");
        let frame = slot.saved.get("frame").map(frame_told).unwrap_or_default();
        let known = ["id", "widget", "frame"];
        let has_more = slot.saved.keys().any(|name| !known.contains(&name.as_str()));
        if shows().next().is_none() && frame.is_empty() && !has_more {
            return out.end();
        }
        out.open();
        if shows().next().is_some() {
            out.node("shows").open();
            write_fields(out, shows(), self.tracks);
            out.close();
        }
        if !frame.is_empty() {
            out.node("frame").open();
            write_fields(out, &frame, self.tracks);
            out.close();
        }
        write_more(out, slot.saved, &known, self.tracks);
        out.close();
    }
}

fn write_in_it(out: &mut Writer, in_it: InIt<'_>) {
    if let Some(share) = in_it.share.and_then(Value::as_number) {
        match decimal(share) {
            Some(share) => out.property("share", Shown::Number(share, None)),
            // of more digits than a number has here
            None => out.property("share", Shown::Text(&share.to_string())),
        };
    }
    if in_it.is_front {
        out.property("front", Shown::Flag(true));
    }
}
