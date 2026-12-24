//! How the start of an agent on another PC ends what still runs there of the same tile (AI-32): a connection that was
//! lost may leave the agent at work until the other PC notices.
//!
//! Each start keeps a random mark of its tile and its process in its folder there. The next one looks for the mark in the
//! folders of the user, never through a link, which another user may have made, and only in plain files. A process counts
//! only while its arguments hold the mark as well: a number may be another program's by then.

use crate::Token;

/// The part of the script that keeps `run`, the mark of the tile, in the folder `$run`.
pub(crate) fn keeps(run: &Token) -> String {
    format!(
        r#"printf '%s\n' {} >"$run/tile"
printf '%s\n' "$$" >"$run/pid""#,
        run.to_text()
    )
}

/// The part of the script that ends every other start with the mark `run`: with a hang-up as a lost terminal, then harder.
/// Where it cannot, it says so and waits for the person.
pub(crate) fn ends(run: &Token) -> String {
    let run = run.to_text();
    format!(
        r#"lives() {{ ps -ww -o args= -p "$pid" 2>/dev/null | grep -q {run}; }}
for old in "${{XDG_RUNTIME_DIR:-/tmp}}"/scopewright-* /tmp/scopewright-*; do
  [ "$old" != "$run" ] && [ ! -L "$old" ] && [ -O "$old" ] || continue
  [ -f "$old/tile" ] && [ -f "$old/pid" ] && [ "$(cat "$old/tile")" = {run} ] || continue
  pid=$(cat "$old/pid")
  case $pid in ''|*[!0-9]*) continue;; esac
  left=
  if ps -ww -o args= -p "$$" 2>/dev/null | grep -q {run}; then
    on=$(ps -o tty= -p "$pid" | tr -d ' ')
    case $on in *[0-9]*) ;; *) on=;; esac
    for signal in HUP TERM KILL; do
      lives || break
      echo "Scopewright: ends the run of this tile that still goes on here ($signal)"
      kill -s "$signal" "$pid" $([ -n "$on" ] && ps -o pid= -t "$on") 2>/dev/null
      tries=0
      while lives && [ "$tries" -lt 10 ]; do
        sleep 0.2 2>/dev/null || sleep 1
        tries=$((tries + 1))
      done
    done
    lives && left=1
  else
    kill -0 "$pid" 2>/dev/null && left=1
  fi
  if [ -n "$left" ]; then
    echo "Scopewright: a run of this tile still goes on here as process $pid and could not be ended"
    echo 'Enter starts the agent beside it, Ctrl+C does not'
    trap 'exit 130' INT
    IFS= read -r line || exit 1
    trap - INT
  else
    rm -rf "$old"
  fi
done"#
    )
}
