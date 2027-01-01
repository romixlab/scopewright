//! How the gate judges a call of a module: by the effect of the entry, on the files of the module as they are in use.

use super::CALLING;
use crate::host::DataHost;
use crate::ruling::OnData;
use crate::ruling::Shown;
use eventfull_module_api::Effect;
use sw_api_types::Effects;
use sw_calls::Args;
use sw_data_api::{MODULE_ENTRY_LABEL_MAX, STEP_ID_MAX};
use sw_modules::{CallModule, InUse, called_effect};
use sw_step_tries::said;

/// What is counted of a call of which nothing is known.
const WORST: Effect = Effect::Destructive;

/// An entry that calls its module, as one caller chose it.
pub(crate) struct Judged<'m> {
    pub(crate) module: &'m CallModule,
    /// The entry's id.
    pub(crate) entry: &'m str,
    label: &'m str,
    /// What the module says it does.
    stated: Effect,
    /// What it counts as for this caller.
    effect: Effect,
}

impl<'m> Judged<'m> {
    /// The entry `id` of the module `module` among `modules`, for a caller who `is_person`; `None` where none that is in use is
    /// called so, or it calls nothing.
    pub(crate) fn of(modules: &'m InUse, (module, id): (&str, &str), is_person: bool) -> Option<Self> {
        let module = modules.calls.iter().find(|one| one.id() == module)?;
        let entry = module.entry(id)?;
        let eventfull_module_api::RunsOwned::Call { effect: stated, .. } = &entry.runs else {
            return None;
        };
        // a person sees that the module has the network as they allow it, and in the menu
        let effect = called_effect(*stated, module.has_network && !is_person);
        Some(Self {
            module,
            entry: &entry.id,
            label: &entry.label,
            stated: *stated,
            effect,
        })
    }

    /// Whether the person is asked before it, each time.
    pub(crate) const fn asks(&self) -> bool {
        asks(self.effect)
    }

    /// What tells the leave of this call from that of another: the files of the module, the entry and what it counts as.
    pub(crate) fn mark(&self) -> Vec<u8> {
        let network = if self.module.has_network { "network" } else { "" };
        format!("{}/{}/{:?}/{network}", self.module.file.hash, self.entry, self.effect).into_bytes()
    }

    /// The question about it, in the words of the app but for the label.
    fn says(&self) -> String {
        let label = said::<MODULE_ENTRY_LABEL_MAX>(self.label);
        let does = match self.stated {
            Effect::Outbound => "its module says that something leaves this PC",
            Effect::Destructive => "its module says that something is lost",
            Effect::Newer(_) => "its module says that it does what this version of the app does not know: something may be lost",
            Effect::Read | Effect::Edit if self.module.has_network => "its module has the network and may send on what it is told",
            Effect::Read => "its module says that it changes nothing",
            Effect::Edit => "its module says that what it changes can be changed back",
        };
        format!("wants to call the module {} by its menu entry \"{}\": {does}", self.module.id(), *label)
    }
}

/// Whether the person is asked each time before what does `effect`.
const fn asks(effect: Effect) -> bool {
    !matches!(effect, Effect::Read | Effect::Edit)
}

/// The module and the entry that the arguments `args` of a call name.
fn chosen(args: &str) -> Option<(String, String)> {
    let args: serde_json::Value = serde_json::from_str(args).ok()?;
    let entry = args.get("new")?.get("entry")?;
    let id = |name: &str| {
        // the command takes no longer one
        let id = entry.get(name)?.as_str().filter(|id| id.len() <= STEP_ID_MAX)?;
        Some(id.to_owned())
    };
    Some((id("module")?, id("id")?))
}

/// The module that the arguments `args` of a call name.
pub fn named(args: &str) -> Option<String> {
    chosen(args).map(|(module, _entry)| module)
}

/// The effects the call at `path` is judged by: those it has so far, `effects`, and what the entry it names does for a caller who
/// `is_person`. `args` are its arguments as text; where they are not known whole it counts as the worst.
pub fn judged<'a>(
    process: &impl DataHost,
    (effects, path): (Effects, &str),
    args: impl FnOnce() -> Option<&'a str>,
    is_person: bool,
) -> Effects {
    if path != CALLING {
        return effects;
    }
    let modules = process.modules_in_use();
    let effect = match args().and_then(chosen) {
        // one that is not there does nothing: the command says so
        Some((module, entry)) => Judged::of(&modules, (&module, &entry), is_person).map(|call| call.effect),
        None => Some(WORST),
    };
    effects.union(match effect {
        None | Some(Effect::Read) => Effects::NONE,
        Some(Effect::Edit) => Effects::EDIT,
        Some(Effect::Outbound) => Effects::OUTBOUND,
        Some(Effect::Destructive | Effect::Newer(_)) => Effects::DESTRUCTIVE,
    })
}

/// How the call with `args` of a caller who `is_person` is ruled.
pub(crate) fn ruled(process: &impl DataHost, args: &Args<'_>, is_person: bool) -> OnData {
    let modules = process.modules_in_use();
    let asks = match args.whole().and_then(chosen) {
        Some((module, entry)) => Judged::of(&modules, (&module, &entry), is_person).is_some_and(|call| call.asks()),
        None => asks(WORST),
    };
    if asks { OnData::AsksAnyone } else { OnData::AsAny }
}

/// What a question about the call with `args` of a caller who `is_person` shows, and the mark that its command looks for.
pub(crate) fn shown(process: &impl DataHost, args: &Args<'_>, is_person: bool) -> Shown {
    let modules = process.modules_in_use();
    let Some((module, entry)) = args.whole().and_then(chosen) else {
        return Shown::default();
    };
    let call = Judged::of(&modules, (&module, &entry), is_person);
    call.map(|call| Shown { mark: call.mark(), says: call.says() }).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{asks, chosen, named};
    use eventfull_module_api::Effect;

    #[test]
    fn a_call_names_its_module_and_its_entry() {
        let args = r#"{"new":{"entry":{"module":"org.example.bench","id":"erase"},"on":"Nothing"}}"#;
        assert_eq!(named(args).as_deref(), Some("org.example.bench"));
        assert_eq!(chosen(args).map(|(_, entry)| entry).as_deref(), Some("erase"));
        assert_eq!(chosen(r#"{"new":{"on":"Nothing"}}"#), None);
        let long = format!(r#"{{"new":{{"entry":{{"module":"{}","id":"erase"}}}}}}"#, "a".repeat(200));
        assert_eq!(named(&long), None, "no longer one than the command takes");
    }

    #[test]
    fn what_leaves_loses_or_is_not_known_asks() {
        assert!(!asks(Effect::Read) && !asks(Effect::Edit));
        assert!(asks(Effect::Outbound) && asks(Effect::Destructive) && asks(Effect::Newer(1_000_000)));
    }
}
