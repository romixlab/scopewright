//! The settings of each open session: the app's, with those its project holds on top (DATA-1).

use std::collections::HashMap;
use std::sync::Arc;
use sw_api_types::SessionId;
use sw_settings::Settings;
use sw_settings::project_keys::{Base, Became, ProjectValue};

/// What a project holds, and what it makes of the settings.
struct Held {
    values: Vec<ProjectValue>,
    became: Vec<Became>,
    settings: Arc<Settings>,
}

impl Held {
    fn new(base: &Base, values: Vec<ProjectValue>) -> Self {
        let (settings, became) = base.with(&values);
        Self { values, became, settings: Arc::new(settings) }
    }
}

/// The settings of the open sessions. A project's hold in its own session alone.
pub struct ProjectSettings {
    base: Base,
    plain: Arc<Settings>,
    held: HashMap<SessionId, Held>,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self::new(Base::default())
    }
}

impl ProjectSettings {
    /// The settings `base`, before any project is open.
    pub fn new(base: Base) -> Self {
        let plain = Arc::new(base.settings().clone());
        Self { base, plain, held: HashMap::new() }
    }

    /// Takes `base` as the app's settings from now on: the person changed one.
    pub fn use_base(&mut self, base: Base) {
        self.plain = Arc::new(base.settings().clone());
        for held in self.held.values_mut() {
            *held = Held::new(&base, core::mem::take(&mut held.values));
        }
        self.base = base;
    }

    /// Takes `values` as all that the project of `session` holds; none when it holds none or closed. Whether that is new.
    pub fn use_project(&mut self, session: SessionId, values: Vec<ProjectValue>) -> bool {
        let before = self.held.get(&session).map_or(&[][..], |held| &held.values);
        if before == values {
            return false;
        }
        if values.is_empty() {
            self.held.remove(&session);
        } else {
            self.held.insert(session, Held::new(&self.base, values));
        }
        true
    }

    /// The settings that hold in `session`; the app's own for one whose project holds none. Cheap: nothing is computed.
    pub fn settings_of(&self, session: SessionId) -> Arc<Settings> {
        Arc::clone(self.held.get(&session).map_or(&self.plain, |held| &held.settings))
    }

    /// The value of `key` that the project of `session` sets, where it is in use.
    pub fn used(&self, session: SessionId, key: &str) -> Option<&str> {
        let is_used = |(value, became): &(&ProjectValue, &Became)| value.key == key && **became == Became::Used;
        self.values_of(session).find(is_used).map(|(value, _)| value.value.as_str())
    }

    /// The settings that hold in `session`, where its project sets one of the section `section` that is in use: `timeline`.
    pub fn own(&self, session: SessionId, section: &str) -> Option<Arc<Settings>> {
        let is_in = |key: &str| key.strip_prefix(section).is_some_and(|rest| rest.starts_with('.'));
        let is_own = self.values_of(session).any(|(value, became)| is_in(&value.key) && *became == Became::Used);
        is_own.then(|| self.settings_of(session))
    }

    /// What the project of `session` holds, and what became of each.
    pub fn values_of(&self, session: SessionId) -> impl Iterator<Item = (&ProjectValue, &Became)> {
        self.held.get(&session).into_iter().flat_map(|held| held.values.iter().zip(&held.became))
    }
}

#[cfg(test)]
mod tests {
    use super::ProjectSettings;
    use std::sync::Arc;
    use sw_api_types::SessionId;
    use sw_settings::Settings;
    use sw_settings::project_keys::{Base, Became, ProjectValue};

    fn folded(value: &str) -> Vec<ProjectValue> {
        vec![ProjectValue { key: "timeline.fold_lanes".to_owned(), value: value.to_owned() }]
    }

    #[test]
    fn a_projects_settings_hold_in_its_session_until_it_closes() {
        let (one, other) = (SessionId(1), SessionId(2));
        let mut settings = ProjectSettings::default();
        let folds = |settings: &ProjectSettings, id| settings.settings_of(id).timeline.fold_lanes;
        let plain = Settings::default().timeline.fold_lanes;
        assert!(settings.use_project(one, folded(&(!plain).to_string())));
        assert!(!settings.use_project(one, folded(&(!plain).to_string())), "nothing new");
        assert!(settings.own(one, "timeline").is_some());
        assert!(settings.own(one, "time").is_none() && settings.own(other, "timeline").is_none());
        assert_eq!(settings.used(one, "timeline.fold_lanes"), Some((!plain).to_string().as_str()));
        assert_eq!((folds(&settings, one), folds(&settings, other)), (!plain, plain));
        assert!(Arc::ptr_eq(&settings.settings_of(one), &settings.settings_of(one)), "computed once");
        let became: Vec<_> = settings.values_of(one).map(|(_, became)| became.clone()).collect();
        assert_eq!(became, [Became::Used]);

        settings.use_project(one, Vec::new());
        assert_eq!(folds(&settings, one), plain);
    }

    #[test]
    fn a_change_of_the_persons_settings_reaches_every_session() {
        let id = SessionId(1);
        let mut settings = ProjectSettings::default();
        let plain = Settings::default().timeline.fold_lanes;
        settings.use_project(id, folded(&(!plain).to_string()));
        let mut changed = Settings::default();
        changed.timeline.spotlight = !changed.timeline.spotlight;
        settings.use_base(Base::new(changed.clone(), &[]));
        assert_eq!(settings.settings_of(id).timeline.spotlight, changed.timeline.spotlight);
        assert_eq!(settings.settings_of(id).timeline.fold_lanes, !plain, "the project's stays on top");
        assert_eq!(*settings.settings_of(SessionId(9)), changed);
    }
}
