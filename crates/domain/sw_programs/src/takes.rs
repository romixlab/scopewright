//! What a pipeline takes and gives, as a person reads it before they allow its program.

use eventfull_pipeline_api::{InputPortOwned, PipelineInfoOwned, TakesOwned};

/// What stands for the tracks of a pipeline that takes none.
const NOTHING: &str = "no track";

/// One sentence on `pipeline`: its name, the tracks it takes and those it gives. The words are those of its program, checked
/// as safe to show.
pub(crate) fn takes(pipeline: &PipelineInfoOwned) -> String {
    let inputs: Vec<String> = pipeline.inputs.iter().map(input).collect();
    let inputs = if inputs.is_empty() { NOTHING.to_owned() } else { inputs.join(", ") };
    let outputs: Vec<&str> = pipeline.outputs.iter().map(|output| output.label.as_str()).collect();
    format!("“{}” reads {inputs} and gives {}", pipeline.label, outputs.join(", "))
}

/// The tracks of one input and what they hold.
fn input(input: &InputPortOwned) -> String {
    let mut kinds: Vec<&str> = input.takes.iter().map(kind).collect();
    kinds.dedup();
    format!("{} ({})", input.label, kinds.join(" or "))
}

/// What a track that `takes` names holds.
fn kind(takes: &TakesOwned) -> &str {
    match takes {
        TakesOwned::Events(ty) => ty.path.rsplit("::").next().unwrap_or(&ty.path),
        TakesOwned::AnyEvents => "items of any type",
        TakesOwned::Samples(_) => "samples",
        TakesOwned::Signals => "digital signals",
        TakesOwned::Unknown(_) => "something this version does not know",
    }
}
