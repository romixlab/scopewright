//! The questions there are: each in one line, and one in full.

use crate::{Refusal, tones};
use eventfull_query::{Arg, ArgKind, questions};
use serde_json::{Map, Value, json};

/// Arguments that several questions take, told once: of which question their words are.
const SHARED: [(&str, &str); 8] = [
    ("track", "buckets"),
    ("run", "buckets"),
    ("field", "buckets"),
    ("from", "buckets"),
    ("to", "buckets"),
    ("clock", "buckets"),
    ("limit", "items"),
    ("cursor", "items"),
];

/// Arguments of every question that has rows.
const OWN: [Arg; 2] = [
    Arg {
        name: "fields",
        kind: ArgKind::Text,
        required: false,
        about: "A list of the columns to give, such as [\"rms\"]; for buckets, spectrum, tones, items and search",
    },
    Arg {
        name: "bytes",
        kind: ArgKind::Number,
        required: false,
        about: "The most bytes of the answer, for every question; \"next\" goes on where rows were left out",
    },
];

/// A question as this app takes it.
struct Known {
    name: &'static str,
    about: &'static str,
    project_only: bool,
    args: Vec<Arg>,
}

/// Every question.
fn all() -> Vec<Known> {
    let mut all: Vec<Known> = questions()
        .iter()
        .map(|question| Known {
            name: question.name,
            about: question.about,
            project_only: question.project_only,
            args: question.args.to_vec(),
        })
        .collect();
    let cursor = arg("items", "cursor");
    for question in &mut all {
        if ["buckets", "spectrum"].contains(&question.name) {
            question.args.extend(cursor);
        }
    }
    let place = all.iter().position(|question| question.name == "spectrum").map_or(all.len(), |at| at + 1);
    all.insert(place, own());
    all
}

/// The question of this crate's own.
fn own() -> Known {
    let of_a_range = ["track", "run", "field", "from", "to", "clock"].into_iter().filter_map(|name| arg("buckets", name));
    let its_own = tones::ARGS.map(|(name, kind, about)| Arg { name, kind, required: false, about });
    Known {
        name: tones::NAME,
        about: tones::ABOUT,
        project_only: false,
        args: of_a_range.chain(its_own).chain(arg("items", "cursor")).collect(),
    }
}

/// The argument `name` of eventfull's `question`.
fn arg(question: &str, name: &str) -> Option<Arg> {
    let question = questions().iter().find(|known| known.name == question)?;
    question.args.iter().find(|arg| arg.name == name).copied()
}

/// Every question in one line, the arguments that several take told once. A `?` marks one that may be left out.
pub fn listed() -> Value {
    let shared = SHARED.into_iter().filter_map(|(name, of)| arg(of, name)).chain(OWN);
    let shared: Map<String, Value> = shared.map(|arg| (arg.name.to_owned(), json!(arg.about))).collect();
    let line = |question: &Known| {
        let args = question.args.iter().map(|arg| format!("{}{}", arg.name, if arg.required { "" } else { "?" }));
        let mut line = Map::from_iter([
            ("name".to_owned(), json!(question.name)),
            ("about".to_owned(), json!(question.about)),
        ]);
        let args = args.collect::<Vec<_>>().join(", ");
        if !args.is_empty() {
            line.insert("args".to_owned(), json!(args));
        }
        Value::Object(line)
    };
    json!({
        "one_in_full": { "question": "questions", "of": "buckets" },
        "args": shared,
        "questions": all().iter().map(line).collect::<Vec<_>>(),
    })
}

/// The question that `args` name in `of`, in full.
pub(crate) fn one(args: &Map<String, Value>) -> Result<Value, Refusal> {
    let all = all();
    let named = args.get("of").and_then(Value::as_str).unwrap_or_default();
    let question = all.iter().find(|question| question.name == named).ok_or_else(|| {
        let names: Vec<&str> = all.iter().map(|question| question.name).collect();
        Refusal::argument("of", format!("the name of a question: {}", names.join(", ")))
    })?;
    if let Some(other) = args.keys().find(|key| !["question", "of"].contains(&key.as_str())) {
        return Err(Refusal::argument("of", format!("`questions` takes no other argument than it, not \"{other}\"")));
    }
    let args = question.args.iter().chain(&OWN).map(serde_json::to_value).collect::<Result<Vec<_>, _>>()?;
    Ok(json!({
        "answer": "questions",
        "name": question.name,
        "about": question.about,
        "project_only": question.project_only,
        "args": args,
    }))
}

#[cfg(test)]
mod tests {
    use super::{SHARED, all, arg, listed, one};
    use serde_json::{Map, json};

    /// Most bytes of the list: a third of what it had with every argument in full.
    const LIST_BYTES_MAX: usize = 6_000;

    #[test]
    fn the_list_is_short_and_has_every_question() {
        let listed = listed();
        assert_eq!(
            listed["questions"].as_array().map(Vec::len),
            Some(eventfull_query::questions().len() + 1),
            "with tones"
        );
        let bytes = listed.to_string().len();
        assert!(bytes <= LIST_BYTES_MAX, "{bytes} bytes");
    }

    #[test]
    fn an_argument_told_once_is_one_of_eventfulls() {
        for (name, of) in SHARED {
            assert!(arg(of, name).is_some(), "{name} of {of}");
        }
    }

    #[test]
    fn each_question_is_told_in_full() {
        for question in all() {
            let args = Map::from_iter([("question".to_owned(), json!("questions")), ("of".to_owned(), json!(question.name))]);
            let told = one(&args).expect("in full");
            assert_eq!(told["args"].as_array().map(Vec::len), Some(question.args.len() + 2), "{told}");
        }
        assert!(one(&Map::new()).expect_err("no name").to_string().contains("tones"));
    }
}
