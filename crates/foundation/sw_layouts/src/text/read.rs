//! Reads the text of a layout.

use super::page_read::{PageReader, Room};
use super::value::{Fields, number, read_fields, read_held};
use super::write::RECT;
use super::{DEPTH_MAX, SHELL, TEXT_MAX, Tracks, VERSION};
use crate::{Arrangement, Layout, NamedRole, ROLES_MAX, WIDGETS_MAX, Widget};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use ww_kdl::{LineError, Node, Reason, Text, TextLimits};

/// The nodes of a layout.
const NODES: [&str; 7] = ["layout", "role", "widget", "project-window", "page", "more", "arrangement"];

/// The layout that `text` says, its tracks as `tracks` finds them by name. A track the project has not becomes one that
/// no project has ([TrackAt::missing](super::TrackAt::missing)).
///
/// # Errors
///
/// Where the text is no layout, and why: no KDL 2.0, a word that says nothing, or more than a limit allows.
pub fn read(text: &str, tracks: &dyn Tracks) -> Result<Layout, LineError> {
    let limits = TextLimits { size: TEXT_MAX, depth: DEPTH_MAX };
    let text = Text::parse(text, &limits)?;
    let mut read = Read::new(tracks);
    for node in text.nodes() {
        read.take(node)?;
    }
    let Some(last) = text.nodes().last() else {
        return Ok(Layout::default());
    };
    let layout = read.layout().map_err(|why| last.refuse(why))?;
    // the file's own rules, such as what a role may be called
    let checked = layout.to_bytes().and_then(|bytes| Layout::parse(&bytes));
    checked.map_err(|error| last.refuse(error))?;
    Ok(layout)
}

/// Gives `layout`, read from a text that does not say the versions of the shell, those of `now`, the arrangement shown.
pub fn fill_version(layout: &mut Layout, now: &Arrangement) {
    let Some(shell) = layout.shell.get_mut("shell").and_then(Value::as_object_mut) else {
        return;
    };
    if shell.get("version").is_none_or(Value::is_null)
        && let Some(version) = now.get("shell").and_then(|shell| shell.get("version"))
    {
        shell.insert("version".to_owned(), version.clone());
    }
}

/// What was read so far.
struct Read<'r> {
    tracks: &'r dyn Tracks,
    roles: Vec<NamedRole>,
    widgets: Vec<Widget>,
    /// The windows of projects.
    windows: Vec<Value>,
    /// The versions of the shell's form and of the app's tiles in it.
    version: Option<Value>,
    pages: Fields,
    more: Fields,
    /// An arrangement kept whole.
    whole: Option<Value>,
    /// How many tiles and windows still fit.
    room: Room,
}

impl<'r> Read<'r> {
    fn new(tracks: &'r dyn Tracks) -> Self {
        Self {
            tracks,
            roles: Vec::new(),
            widgets: Vec::new(),
            windows: Vec::new(),
            version: None,
            pages: Map::new(),
            more: Map::new(),
            whole: None,
            room: Room::default(),
        }
    }

    fn take(&mut self, node: Node<'_>) -> Result<(), LineError> {
        node.is_called(&NODES)?;
        match node.name() {
            "layout" => self.take_version(node),
            "role" | "widget" => self.take_named(node),
            "project-window" => self.take_window(node),
            "page" => self.take_page(node),
            _ => self.take_kept(node),
        }
    }

    /// Takes a role or a widget, which the session keeps.
    fn take_named(&mut self, node: Node<'_>) -> Result<(), LineError> {
        if node.name() == "role" {
            fits(node, self.roles.len(), ("roles", ROLES_MAX))?;
            self.roles.push(self.named(node, "role")?);
        } else {
            fits(node, self.widgets.len(), ("widgets", WIDGETS_MAX))?;
            self.widgets.push(self.named(node, "kind")?);
        }
        Ok(())
    }

    fn take_window(&mut self, node: Node<'_>) -> Result<(), LineError> {
        self.room.take_window(node)?;
        self.windows.push(window(node)?);
        Ok(())
    }

    /// Takes what the text has no form for and keeps: more fields of the shell, or an arrangement whole.
    fn take_kept(&mut self, node: Node<'_>) -> Result<(), LineError> {
        if node.name() == "more" {
            self.more.append(&mut read_held(node, self.tracks)?);
        } else {
            self.whole = Some(saved(node, self.tracks)?);
        }
        Ok(())
    }

    fn take_version(&mut self, node: Node<'_>) -> Result<(), LineError> {
        let mut words = node.words()?;
        if let Some(version) = words.property("version")
            && version.whole::<u32>()? > VERSION
        {
            return Err(version.refuse(format!("a newer Scopewright wrote this layout: the newest form read is {VERSION}")));
        }
        let (shell, tiles) = (words.property("shell"), words.property("tiles"));
        words.finish()?;
        node.has_no_children()?;
        let Some((shell, tiles)) = shell.zip(tiles) else {
            return Ok(());
        };
        if shell.whole::<u64>()? != SHELL {
            return Err(shell.refuse(format!("the tree of tiles has the form {SHELL}")));
        }
        self.version = Some(json!([SHELL, tiles.whole::<u32>()?]));
        Ok(())
    }

    /// What `node` is, its argument as the field `name` among those of its block.
    fn named<T: DeserializeOwned>(&self, node: Node<'_>, name: &str) -> Result<T, LineError> {
        let mut words = node.words()?;
        let named = words.required_argument("the name")?.text()?;
        words.finish()?;
        let mut fields = read_fields(node.children(), self.tracks)?;
        fields.insert(name.to_owned(), named.into());
        serde_json::from_value(Value::Object(fields)).map_err(|error| node.refuse(error))
    }

    fn take_page(&mut self, node: Node<'_>) -> Result<(), LineError> {
        let mut words = node.words()?;
        let name = words.required_argument("the name of the page")?.text()?;
        let title = words.property("title").map(|title| title.text()).transpose()?;
        words.finish()?;
        if self.pages.contains_key(name) {
            return Err(node.error(Reason::Twice(name.to_owned())));
        }
        let desk = self.desk(node, title.unwrap_or(name))?;
        self.pages.insert(name.to_owned(), desk);
        Ok(())
    }

    /// The desk of the page `node`, headed `title`: the one it keeps whole, else the one its tiles make.
    fn desk(&mut self, node: Node<'_>, title: &str) -> Result<Value, LineError> {
        match node.children().find(|child| child.name() == "form") {
            Some(_) if node.children().count() > 1 => Err(node.refuse("a page with a `form` has nothing beside it")),
            Some(form) => saved(form, self.tracks),
            None => PageReader::new(&mut self.room, self.tracks).read(node, title),
        }
    }

    /// The layout, once every node is read.
    fn layout(self) -> Result<Layout, &'static str> {
        let has_tree = !self.pages.is_empty() || self.version.is_some() || !self.more.is_empty();
        let shell = match self.whole {
            Some(_) if has_tree || !self.windows.is_empty() => {
                return Err("`arrangement` keeps all windows and tiles: no other node names one beside it");
            }
            Some(whole) => whole,
            None if !has_tree && self.windows.is_empty() => Value::Null,
            None if !has_tree => json!({ "windows": self.windows, "shell": null }),
            None => {
                let mut shell = self.more;
                shell.insert("version".to_owned(), self.version.unwrap_or_default());
                shell.insert("desks".to_owned(), json!({ "": self.pages }));
                json!({ "windows": self.windows, "shell": shell })
            }
        };
        Ok(Layout { widgets: self.widgets, roles: self.roles, shell })
    }
}

/// Refuses one more of `what` than `max`.
fn fits(node: Node<'_>, have: usize, (what, max): (&'static str, usize)) -> Result<(), LineError> {
    if have < max {
        return Ok(());
    }
    let max = u32::try_from(max).expect("a limit of this crate fits");
    Err(node.error(Reason::OverLimit { what, max }))
}

/// The value that `node` keeps whole.
fn saved(node: Node<'_>, tracks: &dyn Tracks) -> Result<Value, LineError> {
    let mut fields = read_held(node, tracks)?;
    fields
        .remove("saved")
        .filter(|_| fields.is_empty())
        .ok_or_else(|| node.refuse("it holds the one node `saved`"))
}

/// The window of a project, with its rect where the text says one.
fn window(node: Node<'_>) -> Result<Value, LineError> {
    let mut words = node.words()?;
    let project = words.required_argument("the path of the project")?.text()?;
    let sides = RECT.map(|name| words.property(name));
    words.finish()?;
    node.has_no_children()?;
    let given = sides.iter().flatten().count();
    if given == 0 {
        return Ok(json!({ "project": project }));
    }
    if given < RECT.len() {
        return Err(node.refuse("a place is all of x, y, width and height"));
    }
    let sides: Vec<Value> = sides.iter().flatten().map(|side| number(side).map(Value::Number)).collect::<Result<_, _>>()?;
    Ok(json!({ "project": project, "rect": sides }))
}
