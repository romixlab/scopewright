//! A recipe that a script runs and waits for (DATA-20).

use super::{Fields, Kept, Open, entry, field, list, map, option, options, path_of, table_path, text};
use crate::engine::{Failed, fail};
use crate::value::{from_script, to_script};
use rhai::{Array, Dynamic, Position};
use sw_api_types::SessionSpan;
use sw_script::Value;

/// How long the first wait for a result is.
const FIRST_WAIT: SessionSpan = SessionSpan::new(20_000_000);
/// The longest wait before it is asked for again.
const WAIT_MAX: SessionSpan = SessionSpan::new(1_000_000_000);

/// The recipe `given`: the path it is kept at, or the recipe itself.
fn recipe(given: &Dynamic) -> Result<Value, String> {
    match from_script(given)? {
        Value::Text(name) => Ok(map([("Kept", entry(&path_of(&name)))])),
        given @ Value::Map(_) => Ok(map([("Given", given)])),
        _ => Err("a recipe is the path where it is kept, or a map with its `steps`".to_owned()),
    }
}

/// The error of an answer of a later version.
fn unknown(at: Position) -> Failed {
    fail("the recipe ended in a way this script does not know", at)
}

impl Kept {
    /// `data.run_recipe(recipe, table, path, options)`: the paths of what it made, the result first.
    pub fn run_recipe(&self, (given, table, path): (&Dynamic, &Dynamic, &Dynamic), more: &Dynamic, at: Position) -> Result<Array, Failed> {
        let wrong = |why: String| fail(why, at);
        let more = options(more, &["note", "replace"]).map_err(wrong)?;
        let new = map([
            ("recipe", recipe(given).map_err(wrong)?),
            ("table", entry(&table_path(table).map_err(wrong)?)),
            ("path", Value::Text(table_path(path).map_err(wrong)?)),
            ("replace", option(&more, "replace", Value::Flag(false))),
            ("note", option(&more, "note", text(""))),
        ]);
        let job = self.reach.call("data.recipes.run", vec![("new", new)], at)?;
        let open = Open::Job(job.clone());
        // a stop comes back as an error: the job is still open then, and the end of the script stops it
        if let Err(error) = self.opens(open.clone(), at) {
            self.reach.call("session.jobs.cancel", vec![("job", job)], at)?;
            return Err(error);
        }
        let answer = self.ended(&job, at)?;
        self.ends(&open);
        let Some(Value::Map(kept)) = field(&answer, "Kept") else {
            return Err(unknown(at));
        };
        Ok(list(field(kept, "paths")).iter().cloned().map(to_script).collect())
    }

    /// What the recipe that is the job `job` came to, once it ended.
    fn ended(&self, job: &Value, at: Position) -> Result<Fields, Failed> {
        let mut wait = FIRST_WAIT;
        loop {
            let Value::Map(answer) = self.reach.call("data.recipes.tried", vec![("job", job.clone())], at)? else {
                return Err(unknown(at));
            };
            if field(&answer, "Working").is_none() {
                return Ok(answer);
            }
            self.reach.act(at, |host| host.sleep(wait))?;
            wait = SessionSpan::new(wait.get().saturating_mul(2).min(WAIT_MAX.get()));
        }
    }
}
