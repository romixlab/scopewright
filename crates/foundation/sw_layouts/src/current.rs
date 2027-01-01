//! The layout loaded now: its widgets, its name and whether it changed since.

use crate::{Arrangement, Layout, LayoutName, LayoutsError, Source, WIDGETS_MAX, Widget};
use std::collections::BTreeSet;

/// The layout loaded now and the kinds of widget the app has.
#[derive(Debug, Clone, Default)]
pub struct Current {
    layout: Layout,
    name: Option<LayoutName>,
    unsaved: bool,
    kinds: BTreeSet<String>,
}

impl Current {
    /// An unnamed, empty layout in an app with widgets of `kinds`.
    pub fn new(kinds: impl IntoIterator<Item = String>) -> Self {
        Self { kinds: kinds.into_iter().collect(), ..Self::default() }
    }

    /// Sets the kinds of widget the app has.
    pub fn set_kinds(&mut self, kinds: impl IntoIterator<Item = String>) {
        self.kinds = kinds.into_iter().collect();
    }

    /// The layout.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Its name; `None` before it was loaded or saved, and after its file was deleted.
    pub fn name(&self) -> Option<&LayoutName> {
        self.name.as_ref()
    }

    /// It changed since it was loaded or saved.
    pub fn unsaved(&self) -> bool {
        self.unsaved
    }

    /// Takes `layout`, loaded from `name`.
    pub fn loaded(&mut self, name: LayoutName, layout: Layout) {
        self.layout = layout;
        self.name = Some(name);
        self.unsaved = false;
    }

    /// Takes `layout`, a change of this one: it keeps the name and its widgets, and is not saved.
    pub fn changed_to(&mut self, layout: Layout) {
        let widgets = std::mem::take(&mut self.layout.widgets);
        let layout = Layout { widgets, ..layout };
        self.unsaved |= (&self.layout.roles, &self.layout.shell) != (&layout.roles, &layout.shell);
        self.layout = layout;
    }

    /// Is as it was at `before` again, except for its widgets: opening and closing one is no part of that change.
    pub fn put_back(&mut self, before: &Self) {
        let widgets = std::mem::take(&mut self.layout.widgets);
        self.layout = Layout { widgets, ..before.layout.clone() };
        self.name = before.name.clone();
        self.unsaved = before.unsaved;
    }

    /// Notes the layout saved as `name`.
    pub fn saved(&mut self, name: LayoutName) {
        self.name = Some(name);
        self.unsaved = false;
    }

    /// Notes the saved layout `from` renamed `to`.
    pub fn renamed(&mut self, from: &LayoutName, to: LayoutName) {
        if self.name.as_ref() == Some(from) {
            self.name = Some(to);
        }
    }

    /// Notes the saved layout `name` deleted: the current one, if it was that, has no name and is not saved.
    pub fn deleted(&mut self, name: &LayoutName) {
        if self.name.as_ref() == Some(name) {
            self.name = None;
            self.unsaved = true;
        }
    }

    /// Takes the shell's arrangement.
    pub fn set_shell(&mut self, shell: Arrangement) {
        if self.layout.shell != shell {
            self.layout.shell = shell;
            self.unsaved = true;
        }
    }

    /// Whether this process draws widgets of `kind`.
    pub fn has_kind(&self, kind: &str) -> bool {
        self.kinds.contains(kind)
    }

    /// Opens a widget of `kind` bound to `source`, as the next instance of that kind and source.
    ///
    /// # Errors
    ///
    /// [LayoutsError::UnknownKind] for a kind the app has not, [LayoutsError::TooMany] past [WIDGETS_MAX].
    pub fn open_widget(&mut self, kind: &str, source: Option<Source>) -> Result<Widget, LayoutsError> {
        if !self.kinds.contains(kind) {
            return Err(LayoutsError::UnknownKind);
        }
        if self.layout.widgets.len() >= WIDGETS_MAX {
            return Err(LayoutsError::TooMany { max: WIDGETS_MAX });
        }
        let taken: BTreeSet<u16> = self
            .layout
            .widgets
            .iter()
            .filter(|widget| widget.kind == kind && widget.source == source)
            .map(|widget| widget.instance)
            .collect();
        let instance = (0..=u16::MAX).find(|n| !taken.contains(n)).ok_or(LayoutsError::TooMany { max: WIDGETS_MAX })?;
        let widget = Widget { kind: kind.to_owned(), source, instance };
        self.layout.widgets.push(widget.clone());
        self.unsaved = true;
        Ok(widget)
    }

    /// Closes `widget`.
    ///
    /// # Errors
    ///
    /// [LayoutsError::UnknownWidget] for a widget the layout has not.
    pub fn close_widget(&mut self, widget: &Widget) -> Result<(), LayoutsError> {
        let at = self.layout.widgets.iter().position(|open| open == widget).ok_or(LayoutsError::UnknownWidget)?;
        self.layout.widgets.remove(at);
        self.unsaved = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Current;
    use crate::{LayoutsError, Source};

    fn uart() -> Option<Source> {
        Some(Source::Device { role: "pw0".to_owned(), path: "uart[0]".to_owned() })
    }

    #[test]
    fn a_second_widget_of_a_source_is_its_next_instance() {
        let mut current = Current::new(["terminal".to_owned()]);
        let first = current.open_widget("terminal", uart()).expect("a known kind");
        let second = current.open_widget("terminal", uart()).expect("a known kind");
        assert_eq!((first.instance, second.instance), (0, 1));
        assert!(current.unsaved(), "opening changed the layout");
        current.close_widget(&first).expect("open");
        let again = current.open_widget("terminal", uart()).expect("a known kind");
        assert_eq!(again.instance, 0, "the instance closed is free again");
    }

    #[test]
    fn an_unknown_kind_or_widget_is_refused() {
        let mut current = Current::new(["terminal".to_owned()]);
        assert!(matches!(current.open_widget("radar", None), Err(LayoutsError::UnknownKind)));
        let widget = current.open_widget("terminal", None).expect("a known kind");
        current.close_widget(&widget).expect("open");
        assert!(matches!(current.close_widget(&widget), Err(LayoutsError::UnknownWidget)));
    }
}
