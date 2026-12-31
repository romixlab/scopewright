//! The commands of the app as the search reads them: the path of each, and the first sentence of its docs.

use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelOwned};

/// A command of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Its dotted path, `session.can.send`.
    pub path: String,
    /// The first sentence of what it says of itself.
    pub about: String,
}

/// The commands of the app, without those of its devices, which each device tells itself.
#[derive(Clone, Debug, Default)]
pub struct Commands(Vec<Command>);

impl Commands {
    /// The commands of the API `model`, but those that this version refuses, which `is_refused` knows by path.
    pub fn of(model: &ApiBundleOwned, is_refused: impl Fn(&str) -> bool) -> Self {
        let mut all = Vec::new();
        below(model, &model.root, "", &mut all);
        all.retain(|command| !is_refused(&command.path));
        Self(all)
    }

    /// The commands in the order of the API.
    pub fn all(&self) -> &[Command] {
        &self.0
    }
}

impl From<Vec<Command>> for Commands {
    fn from(all: Vec<Command>) -> Self {
        Self(all)
    }
}

/// Adds the commands of `level`, whose paths start with `prefix`. An area that the model does not define has none.
fn below(model: &ApiBundleOwned, level: &ApiLevelOwned, prefix: &str, out: &mut Vec<Command>) {
    for item in &level.items {
        let path = format!("{prefix}{}", item.ident);
        match &item.kind {
            ApiItemKindOwned::Keys { .. } | ApiItemKindOwned::Mount { .. } => {}
            ApiItemKindOwned::Trait { .. } => {
                if let Ok(inner) = item.get_as_level(model) {
                    let element = if item.is_array() { "[i]." } else { "." };
                    below(model, inner, &format!("{path}{element}"), out);
                }
            }
            _ => out.push(Command { path, about: first_sentence(&item.docs) }),
        }
    }
}

/// The first sentence of `docs`, which may go over several lines.
fn first_sentence(docs: &[String]) -> String {
    let mut out = String::new();
    for line in docs.iter().map(|line| line.trim()).take_while(|line| !line.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
        if let Some((first, _)) = out.split_once(". ") {
            return format!("{first}.");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::first_sentence;

    #[test]
    fn the_first_sentence_goes_over_lines() {
        let docs = ["Sends `frame` once", "on the bus. The answer says more.", "", "Later."].map(str::to_owned);
        assert_eq!(first_sentence(&docs), "Sends `frame` once on the bus.");
        assert_eq!(first_sentence(&["One line".to_owned()]), "One line");
        assert_eq!(first_sentence(&[]), "");
    }
}
