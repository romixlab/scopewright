//! The JSON a call is given: in the command line, on the standard input or in a file.

use serde_json::{Map, Value};
use std::fs::File;
use std::io::Read;
use vc_ui::{Exit, ExitError};

/// The most bytes of a call as JSON. The app takes 1 MiB a message; the rest is for what the protocol puts around the call.
const CALL_BYTES_MAX: usize = 1_000_000;

/// What a text file of Windows may begin with.
const BYTE_ORDER_MARK: char = '\u{feff}';

/// The arguments that `given` holds or names: an object.
pub(super) fn object(given: &str) -> Result<Map<String, Value>, ExitError> {
    match value(given)? {
        Value::Object(fields) => Ok(fields),
        _ => Err(Exit::BAD_ARGS.error("the arguments are no JSON object: give them by name, as '{\"path\":\"tone.wav\"}'")),
    }
}

/// The JSON that `given` holds or names.
pub(super) fn value(given: &str) -> Result<Value, ExitError> {
    let text = match given.strip_prefix('@') {
        Some(file) => {
            let unreadable = |error| Exit::BAD_ARGS.error(format!("{file} cannot be read")).with_source(error);
            bounded(File::open(file).map_err(unreadable)?, file)?
        }
        None if given == "-" => bounded(std::io::stdin().lock(), "the standard input")?,
        None => given.to_owned(),
    };
    serde_json::from_str(text.trim_start_matches(BYTE_ORDER_MARK)).map_err(|error| {
        Exit::BAD_ARGS
            .error("the arguments are no JSON: a shell may have taken its quotes")
            .with_source(error)
    })
}

/// Refuses a `call` that the app would not read.
pub(super) fn fits(call: &Map<String, Value>) -> Result<(), ExitError> {
    let size = serde_json::to_vec(call).map_or(usize::MAX, |text| text.len());
    if size > CALL_BYTES_MAX {
        return Err(too_long("the call"));
    }
    Ok(())
}

/// The text of `from`, called `name` in an error.
fn bounded(from: impl Read, name: &str) -> Result<String, ExitError> {
    let most = u64::try_from(CALL_BYTES_MAX).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    from.take(most)
        .read_to_end(&mut bytes)
        .map_err(|error| Exit::BAD_ARGS.error(format!("{name} cannot be read")).with_source(error))?;
    if bytes.len() > CALL_BYTES_MAX {
        return Err(too_long(name));
    }
    String::from_utf8(bytes).map_err(|error| Exit::BAD_ARGS.error(format!("{name} is no UTF-8 text")).with_source(error))
}

fn too_long(name: &str) -> ExitError {
    Exit::BAD_ARGS.error(format!("{name} is longer than {CALL_BYTES_MAX} bytes, the most the app takes"))
}

#[cfg(test)]
mod tests {
    use super::{CALL_BYTES_MAX, fits, object, value};
    use serde_json::{Map, Value, json};

    #[test]
    fn a_file_may_begin_with_a_byte_order_mark() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("open.json");
        std::fs::write(&file, "\u{feff}{\"path\": \"tone.wav\"}\r\n").expect("written");
        let given = format!("@{}", file.display());
        assert_eq!(Value::Object(object(&given).expect("an object")), json!({ "path": "tone.wav" }));
    }

    #[test]
    fn what_is_no_object_is_refused_as_arguments() {
        for (given, why) in [
            ("[1]", "no JSON object"),
            ("{path:tone.wav}", "no JSON"),
            ("", "no JSON"),
            ("@gone.json", "cannot be read"),
        ] {
            let error = object(given).expect_err("refused");
            assert_eq!(error.exit(), vc_ui::Exit::BAD_ARGS, "{given}");
            assert!(error.to_string().contains(why), "{given}: {error}");
        }
        assert_eq!(value("-3").expect("a value"), json!(-3));
    }

    #[test]
    fn a_call_longer_than_a_message_is_refused_here() {
        let of = |len: usize| Map::from_iter([("args".to_owned(), Value::from("x".repeat(len)))]);
        assert!(fits(&of(CALL_BYTES_MAX / 2)).is_ok());
        assert!(fits(&of(CALL_BYTES_MAX)).is_err());
    }
}
