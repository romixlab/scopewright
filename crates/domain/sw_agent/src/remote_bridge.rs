//! The MCP server of an agent on another PC (AI-32), a script in `sh`: Scopewright's own bridge where it is installed there
//! and proves the token as this one does, else `socat` or `nc`.

use crate::proof::PROOF_WORD;
use crate::remote::ADDRESS_VARIABLE;
use crate::{TILE_VARIABLE, WINDOW_VARIABLE};
use std::net::SocketAddr;

/// The script that connects stdio to the app at `address`.
///
/// It reads the token from the folder it is in: an agent may hand its servers no variable. Before anything of the agent goes
/// out, both ends prove that they know the token, which itself is never sent ([crate::proof]).
pub(crate) fn bridge(address: SocketAddr) -> String {
    let (ip, port) = (address.ip(), address.port());
    format!(
        r#"unset {WINDOW_VARIABLE}
{ADDRESS_VARIABLE}={address}
{TILE_VARIABLE}=$(cat "${{0%/*}}/token") || exit 1
export {ADDRESS_VARIABLE} {TILE_VARIABLE}
if command -v scopewright >/dev/null 2>&1 && scopewright mcp --help 2>/dev/null | grep -q {PROOF_WORD}; then
  exec scopewright mcp
fi
sum() {{
  printf '%s' "$1" | {{ sha256sum 2>/dev/null || shasum -a 256 2>/dev/null || openssl dgst -sha256 -r 2>/dev/null; }} | cut -c1-64
}}
up=${{0%/*}}/up.$$
mine=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
if [ ${{#mine}} -ne 32 ] || ! mkfifo "$up"; then
  echo 'Scopewright: this PC gives the bridge no random number or no pipe' >&2
  exit 1
fi
exec 4<&0
talk() {{
  exec 3>"$up"
  rm -f "$up"
  name=$(sum "scopewright-name ${TILE_VARIABLE}" | cut -c1-32)
  printf 'SCOPEWRIGHT-AGENT %s %s\n' "$name" "$mine" >&3
  IFS=' ' read -r word its proof
  want=$(sum "scopewright-app $mine $its ${TILE_VARIABLE}")
  if [ "$word" != SCOPEWRIGHT-APP ] || [ ${{#want}} -ne 64 ] || [ "$proof" != "$want" ]; then
    echo 'Scopewright: what answers at {address} is not the app that started this agent' >&2
    exit 1
  fi
  printf '{PROOF_WORD} %s\n' "$(sum "scopewright-agent $mine $its ${TILE_VARIABLE}")" >&3
  cat <&4 >&3 &
  exec 3>&-
  cat
  kill $! 2>/dev/null || :
}}
if command -v socat >/dev/null 2>&1; then
  socat - TCP:{address} <"$up" | talk
elif command -v nc >/dev/null 2>&1; then
  if nc -h 2>&1 | grep -q -e -N; then nc -N {ip} {port} <"$up" | talk; else nc {ip} {port} <"$up" | talk; fi
else
  rm -f "$up"
  echo 'Scopewright: this PC has none of scopewright, socat and nc' >&2
  exit 1
fi
"#
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::bridge;
    use crate::Token;
    use std::net::SocketAddr;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::{Command, Stdio};

    fn tool(dir: &Path, name: &str, text: &str) {
        let file = dir.join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{text}")).expect("a scratch file");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).expect("it may be run");
    }

    #[test]
    fn whoever_else_listens_hears_neither_the_token_nor_the_agent() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let (dir, token) = (folder.path(), Token::new([7; 16]).to_text());
        std::fs::write(dir.join("bridge"), bridge(SocketAddr::from(([127, 0, 0, 1], 9)))).expect("written");
        std::fs::write(dir.join("token"), &token).expect("written");
        // One whose help says nothing of the proof is not run.
        tool(dir, "scopewright", "[ \"$2\" = --help ] && echo SCOPEWRIGHT_ADDRESS && exit\nexit 9\n");
        // In place of the app: it writes down all it hears.
        tool(
            dir,
            "socat",
            "IFS= read -r line; echo \"$line\" >\"$0.log\"\necho 'SCOPEWRIGHT-APP 00 11'\ncat >>\"$0.log\"\n",
        );
        let path = std::env::join_paths(
            [dir.to_owned()]
                .into_iter()
                .chain(std::env::split_paths(&std::env::var_os("PATH").expect("a path"))),
        );
        let mut run = Command::new("/bin/sh");
        run.arg(dir.join("bridge")).env("PATH", path.expect("a path")).stdin(Stdio::null());
        let ended = run.output().expect("it runs");
        assert_eq!(ended.status.code(), Some(1));
        assert!(ended.stdout.is_empty() && String::from_utf8_lossy(&ended.stderr).contains("is not the app"));
        let heard = std::fs::read_to_string(dir.join("socat.log")).expect("it was called");
        assert!(heard.starts_with("SCOPEWRIGHT-AGENT ") && heard.lines().count() == 1, "{heard}");
        assert!(!heard.contains(&token));
    }
}
