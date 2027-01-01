//! What the project in front sets for all who open it, in the Settings window (DATA-11): the page "This project", and the
//! project's value beside the person's own in the rows of the other pages.
//!
//! Each setting a project may set has a row on the page, whether it is set or not. A change is a command of the caller, so one
//! undo takes it back, and it is in use at once in every window that shows the project.

use crate::settings;
use egui::Ui;
use sw_api::sw_data_api::{Data as _, SETTING_KEY_MAX, SETTING_VALUE_MAX};
use sw_commands::Commands;
use sw_panels::{Api, Failed};
use sw_settings::project_keys::{self, Became, EXPORT_GROUPS, Later, ProjectValue};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::props::{Switch, TextField, hint, notice};
use ve_theme::settings::{Setting, SettingsUi};
use ve_theme::{ActionButton, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// The key of the page in the Settings window.
pub(crate) const PAGE: &str = "project";
const TITLE: &str = "This project";
const ABOUT: &str = "What this project sets for everyone who opens it. It stands over each person's own settings while the project is open";
/// Why no other setting has a row.
const OTHERS: &str = "Only you decide every other setting, since a project can come from someone else.";
/// The width of a value's text field, in points.
const FIELD_POINTS: f32 = 220.0;

/// A setting that a project may set, as the settings declare it.
struct Key {
    key: String,
    about: String,
    /// The default as TOML.
    default: Option<String>,
}

/// What a person did in a row.
enum Did {
    /// The project leaves the key to each person.
    TakesOut,
    /// The key takes this value, as TOML.
    Sets(String),
    /// What was typed is no value of the key, for this reason.
    Refused(String),
}

/// A key with what a person did for it.
type Change = (String, Did);

/// A change that was not made.
struct Refused {
    key: String,
    why: String,
}

impl Refused {
    /// Says it where the key, or the page of all keys, is shown.
    fn show(&self, ui: &mut Ui) {
        notice(ui, Tone::Crit, format!("{} was not set for the project: {}", sw_panels::shown(&self.key), self.why));
    }
}

/// The page, for one window and the project in front of it.
pub(crate) struct ProjectSettingsPage {
    api: Api,
    commands: Commands,
    keys: Vec<Key>,
    /// The change on its way, with its key.
    sent: Option<(String, Promise<(), Failed>)>,
    /// The last change, where it was not made.
    refused: Option<Refused>,
}

impl ProjectSettingsPage {
    pub(crate) fn new(commands: &Commands, api: Api) -> Self {
        let declared = sw_settings::tool(env!("CARGO_PKG_VERSION")).keys().into_iter();
        let keys = declared.filter(|key| project_keys::may_set(&key.key).is_ok()).map(|key| Key {
            key: key.key,
            about: key.doc,
            default: key.default,
        });
        Self {
            api,
            commands: commands.clone(),
            keys: keys.collect(),
            sent: None,
            refused: None,
        }
    }

    /// Takes the answer of the last change.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        let Some((key, sent)) = &mut self.sent else { return };
        if sent.is_waiting() {
            ctx.request_repaint();
            return;
        }
        let (key, answer) = (core::mem::take(key), sent.take());
        self.sent = None;
        if let Some(Err(error)) = answer {
            self.refused = Some(Refused { key, why: error.to_string() });
        }
    }

    /// Declares the pages of `settings` on the Settings window, with the project's value in each row whose key a project may
    /// set, and the page of the project.
    pub(crate) fn declare_all(&mut self, ctx: &egui::Context, s: &mut SettingsUi<'_>, settings: &settings::Copy) {
        // read before the settings are held, which the rows are drawn under
        let mut rows = Rows {
            page: self,
            values: self.commands.project_values(self.commands.focused()),
            own: settings.values(),
            change: None,
        };
        settings.shared().declare(ctx, s, &mut |ui, entry| rows.show(ui, &entry.key));
        let change = rows.change;
        self.make(change);
        self.declare(s, settings.values());
    }

    /// Declares the page on the Settings window; `own` are the person's settings.
    fn declare(&mut self, s: &mut SettingsUi<'_>, own: &sw_settings::Settings) {
        let values = self.commands.project_values(self.commands.focused());
        let mut change = None;
        s.category(PAGE, TITLE, ABOUT, |s| {
            if let Some(refused) = &self.refused {
                s.custom("project.refused", &["project"], |ui| refused.show(ui));
            }
            for key in &self.keys {
                let set = values.iter().find(|(value, _)| value.key == key.key);
                change = change.take().or(row(s, key, set, own));
            }
            let is_ignored = |(value, _): &&(ProjectValue, Became)| project_keys::may_set(&value.key).is_err();
            for (value, became) in values.iter().filter(is_ignored) {
                change = change.take().or(ignored(s, value, became));
            }
            s.custom("project.others", &["project", "only you", "own"], |ui| ui.muted_label(OTHERS));
        });
        self.make(change);
    }

    /// Makes `change`, if there is one.
    fn make(&mut self, change: Option<Change>) {
        match change {
            Some((key, Did::Refused(why))) => self.refused = Some(Refused { key, why }),
            Some((key, Did::Sets(value))) => self.send(key, Some(value)),
            Some((key, Did::TakesOut)) => self.send(key, None),
            None => {}
        }
    }

    /// Sets `key` to `value`, or takes it out with none.
    fn send(&mut self, name: String, value: Option<String>) {
        if self.sent.is_some() {
            let why = "the last change is still on its way; try again in a moment".to_owned();
            self.refused = Some(Refused { key: name, why });
            return;
        }
        let key = MaxLen::<_, SETTING_KEY_MAX>::new(name.clone());
        let value = value.map(MaxLen::<_, SETTING_VALUE_MAX>::new).transpose();
        let (Ok(key), Ok(value)) = (key, value) else {
            let why = format!("a value has at most {SETTING_VALUE_MAX} bytes");
            self.refused = Some(Refused { key: name, why });
            return;
        };
        self.refused = None;
        let sent = sw_panels::run(&self.api, Spec::command("data.set_setting"), move |caller| {
            let (key, value) = (key.clone(), value.clone());
            async move { Ok(caller.data().set_setting(&caller.cx(), key, value).await?) }
        });
        self.sent = Some((name, sent));
    }
}

/// The project's values in the rows of the person's settings, while those are drawn.
struct Rows<'a> {
    page: &'a ProjectSettingsPage,
    values: Vec<(ProjectValue, Became)>,
    own: &'a sw_settings::Settings,
    /// What a person did in one of the rows.
    change: Option<Change>,
}

impl Rows<'_> {
    /// Shows under the person's own value of `key` the project's, which of the two holds, and what sets, changes or takes back
    /// the project's; nothing for a key that no project may set.
    fn show(&mut self, ui: &mut Ui, key: &str) {
        let Some(key) = self.page.keys.iter().find(|known| known.key == key) else {
            return;
        };
        let did = match self.values.iter().find(|(value, _)| value.key == key.key) {
            Some((value, became)) => both(ui, key, (value, became)),
            None => unset(ui, key, self.own),
        };
        if let Some(did) = did {
            self.change = Some((key.key.clone(), did));
        }
        if let Some(refused) = self.page.refused.as_ref().filter(|refused| refused.key == key.key) {
            refused.show(ui);
        }
    }
}

/// The value the project sets for `key`, with the button that takes it back, and below which value holds.
fn both(ui: &mut Ui, key: &Key, (value, became): (&ProjectValue, &Became)) -> Option<Did> {
    let did = ui.horizontal_wrapped(|ui| {
        ui.muted_label("This project")
            .on_hover_text("The value that this project sets for everyone who opens it");
        let changed = control(ui, key, &value.value, Some(&format!("{} in this project", key.key)));
        let take_back = ActionButton::icon(
            "Take back",
            format!("Take {} out of this project", key.key),
            "The project sets it no more: each person's own value holds, as yours does here",
        );
        if ui.add(take_back).clicked() {
            Some(Did::TakesOut)
        } else {
            changed
        }
    });
    hint(ui, holds(became));
    did.inner
}

/// Which value holds here, the person's or the project's, which `became` this.
fn holds(became: &Became) -> String {
    match said_of(became) {
        None => "In use now: the value of this project, not your own above".to_owned(),
        Some(why) => format!("In use now: the value above, not that of this project. {why}"),
    }
}

/// The row of `key`, which the project sets to `set`; what is to change.
fn row(s: &mut SettingsUi<'_>, key: &Key, set: Option<&(ProjectValue, Became)>, own: &sw_settings::Settings) -> Option<Change> {
    let problem = set.and_then(|(_, became)| said_of(became));
    let setting = Setting::new(format!("project.{}", key.key), &key.key)
        .description(&key.about)
        .tooltip(format!("{}: the project's own value stands over each person's", key.key))
        .problem(problem)
        .default_text("each person's own value")
        .modified(set.is_some());
    let row = s.row(setting, |ui| match set {
        Some((value, _)) => control(ui, key, &value.value, None),
        None => unset(ui, key, own),
    })?;
    let did = if row.reset_clicked { Some(Did::TakesOut) } else { row.inner };
    did.map(|did| (key.key.clone(), did))
}

/// The row of a value the project holds and no project may set; taking it out is all that can be done.
fn ignored(s: &mut SettingsUi<'_>, value: &ProjectValue, became: &Became) -> Option<Change> {
    let key = sw_panels::shown(&value.key);
    let setting = Setting::new(format!("project.{key}"), &key)
        .description("Ignored: it changes nothing here")
        .problem(said_of(became))
        .default_text("nothing in the project")
        .modified(true);
    let row = s.row(setting, |ui| ui.muted_label(sw_panels::shown(&value.value)))?;
    row.reset_clicked.then(|| (value.key.clone(), Did::TakesOut))
}

/// Why a value is not in use; none for one that is.
fn said_of(became: &Became) -> Option<String> {
    match became {
        Became::Used => None,
        Became::Overruled(Later::Environment) => Some("An environment variable sets it too, and wins".to_owned()),
        Became::Overruled(Later::CommandLine) => Some("The command line sets it too, and wins".to_owned()),
        Became::NotForProjects(why) => Some(format!("Not used: {why}")),
        Became::Wrong(why) => Some(format!("Not used: {why}")),
    }
}

/// The control of `key`, set to `value`. It is called `name` for screen readers and tests, or after its row without one.
fn control(ui: &mut Ui, key: &Key, value: &str, name: Option<&str>) -> Option<Did> {
    if let Ok(mut on) = value.parse::<bool>() {
        let switch = Switch::new(&mut on, "").tooltip("For everyone who opens this project");
        let switch = ui.add(switch);
        let is_changed = switch.changed();
        if let Some(name) = name {
            switch.accessible_name(name);
        }
        return is_changed.then(|| Did::Sets(on.to_string()));
    }
    let shown = project_keys::shown(value);
    let field = TextField::new(&shown)
        .id_salt(("project_settings", &key.key))
        .width(FIELD_POINTS)
        .tooltip("For everyone who opens this project");
    let field = match name {
        Some(name) => field.label(name),
        None => field,
    };
    let field = field.show(ui);
    let typed = project_keys::typed(&key.key, field.committed.as_deref()?);
    Some(match typed {
        Ok(value) => Did::Sets(value),
        Err(why) => {
            field.refuse(ui.ctx());
            Did::Refused(why)
        }
    })
}

/// What stands for `key` while the project leaves it to each person: the button that sets it, to what holds now.
fn unset(ui: &mut Ui, key: &Key, own: &sw_settings::Settings) -> Option<Did> {
    let button = ActionButton::icon(
        "Set for this project",
        format!("Set {} for this project", key.key),
        "Sets it for everyone who opens this project, first to the value that holds here now",
    );
    ui.add(button).clicked().then(|| Did::Sets(starting(key, own)))
}

/// The value that `key` starts with in a project: the one of `own`, where one line shows it, else the default.
fn starting(key: &Key, own: &sw_settings::Settings) -> String {
    let own = serde_json::to_value(own).ok();
    let own = own.as_ref().and_then(|own| own.pointer(&format!("/{}", key.key.replace('.', "/"))));
    match own {
        // JSON writes these as TOML does
        Some(value @ (serde_json::Value::Bool(_) | serde_json::Value::Number(_) | serde_json::Value::String(_))) => value.to_string(),
        _ if key.key == EXPORT_GROUPS => "{}".to_owned(),
        _ => key.default.clone().unwrap_or_else(|| "[]".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, holds, starting};
    use sw_settings::project_keys::{self, Became, Later};

    #[test]
    fn a_row_says_which_value_holds_and_why() {
        assert!(holds(&Became::Used).starts_with("In use now: the value of this project"));
        for (became, why) in [
            (Became::Overruled(Later::Environment), "An environment variable"),
            (Became::Overruled(Later::CommandLine), "The command line"),
            (Became::Wrong("no number".to_owned()), "no number"),
        ] {
            let said = holds(&became);
            assert!(said.starts_with("In use now: the value above") && said.contains(why), "{said}");
        }
    }

    /// The button of each row sets a value that the key takes.
    #[test]
    fn each_key_starts_with_a_value_it_takes() {
        let own = sw_settings::Settings::default();
        for declared in sw_settings::tool("0.0.0").keys() {
            if project_keys::may_set(&declared.key).is_ok() {
                let key = Key {
                    key: declared.key,
                    about: declared.doc,
                    default: declared.default,
                };
                let value = starting(&key, &own);
                assert_eq!(project_keys::check_value(&key.key, &value), Ok(()), "{} = {value}", key.key);
            }
        }
    }
}
