//! Scripts without their language (SCR-1): what a script can reach, what it may use, and how its runs go.
//!
//! A script is an untrusted text. A [Language] reads it (`sw_script_rhai` is the one there is) and reaches the app only
//! through a [Host]: [RunHost] calls the command API as the script's own actor, `FakeHost` answers a test. [Table] holds
//! every command by its path, from the API's own model, so the check, the completion and a run name the same ones.
//! [Runs] gives each run a thread, and [Control] stops or pauses it.

pub mod analysis;
pub mod api;
pub mod bytes;
pub mod check;
pub mod clean_up;
pub mod complete;
pub mod control;
pub mod decimal;
pub mod describe;
pub mod drafts;
pub mod edit;
pub mod effects;
pub mod end;
#[cfg(any(test, feature = "test-support"))]
mod fake;
pub mod far;
pub mod follow;
pub mod guard;
mod guarding;
pub mod head;
pub mod help;
pub mod host;
pub mod items;
pub mod known;
pub mod language;
#[cfg(not(target_arch = "wasm32"))]
pub mod library;
pub mod limits;
mod lock;
pub mod look;
pub mod names;
pub mod output;
pub mod pace;
pub mod run;
mod run_guard;
pub mod run_host;
pub mod safe;
pub mod shipped;
pub mod signals;
mod since;
pub mod stays;
#[cfg(any(test, feature = "test-support"))]
mod stepped;
pub mod stopping;
pub mod store;
pub mod table;
pub mod unasked;
pub mod value;

pub use analysis::{Edge, MadeData, MadeTrack, Samples, Spread, Stats};
pub use api::{Api, CallFailed, written_value};
pub use clean_up::CleansUp;
pub use control::Control;
pub use drafts::{Drafts, ScriptDraft};
#[cfg(any(test, feature = "test-support"))]
pub use fake::{FakeHost, FakeSamples, fake_table};
pub use follow::Follow;
pub use guard::{Guard, GuardEnd, GuardLost, Guards, NotArmed, OwnValue, OwnValues, Taken};
pub use host::{Args, Call, Go, Host, HostError, Next, Op, StreamId};
pub use language::{Checked, Fault, FaultKind, Language, Named, Noted};
pub use limits::{Limits, Steps};
pub use look::Look;
pub use names::{Callable, Names};
pub use pace::{Allowance, Pace, Share};
pub use run::{AtEnd, NewRun, RunOf, Runs, StartError, Started, Time};
pub use run_host::RunHost;
pub use safe::Safe;
#[cfg(any(test, feature = "test-support"))]
pub use stepped::{AtLast, Pacing, Stepped};
pub use stopping::Closing;
pub use store::Store;
pub use table::{Command, CommandKind, Found, Table};
pub use value::Value;

/// How a script is written, for a person and for an agent that writes one.
pub const GUIDE: &str = include_str!("guide.md");
