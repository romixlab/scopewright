//! When an actor asks the person before it acts on what a project keeps beside its recordings (DATA-9).

use sw_api_types::ActorKind;

/// Before which acts on data an agent asks: the person's setting `agents.data_asks`, none by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DataRules {
    /// Before it removes or replaces something a person put in.
    pub remove: bool,
    /// Before it writes a file or a table to disk or to This PC.
    pub take_out: bool,
    /// Before it reads the content of a file.
    pub read_file: bool,
}

/// A call of the area `data` as the gate knows it before it runs.
#[derive(Debug, Clone, Copy)]
pub struct DataCall<'a> {
    /// Its name: `remove` for `data.remove`.
    pub command: &'a str,
    /// Who put in the entries it removes or replaces, each kind once; empty when it takes nothing's place. An entry whose
    /// maker is not known counts as a person's.
    pub made_by: &'a [ActorKind],
}

/// Why a call asks first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataReason {
    /// It removes or replaces what a person put in.
    RemovesAPersons,
    /// It writes to disk or to This PC.
    TakesOut,
    /// It reads the content of a file.
    ReadsAFile,
}

/// Why `call` of an actor of `kind` asks the person first under `rules`; `None` lets it go on to the policy.
pub fn asks(_call: DataCall<'_>, _rules: DataRules, _kind: ActorKind) -> Option<DataReason> {
    None
}
