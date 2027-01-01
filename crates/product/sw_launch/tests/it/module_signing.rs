//! The scripts that sign a module program and the list of withdrawn ones (DATA-23), `deploy/module-sign.sh` and
//! `deploy/module-withdraw.sh`, with stand-ins for `minisign`, `keepassxc-cli` and `cargo`: no key is read.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// The stand-in for `minisign`: a signature is the name of its key and the signed text. Each signs with `release`, or spoils
/// the signature where the file `spoilt` lies.
const MINISIGN: &str = r#"#!/bin/bash
set -euo pipefail
mode=$1; shift
while [[ $# -gt 0 ]]; do
  case $1 in
    -m) text=$2; shift ;;
    -x) signature=$2; shift ;;
    -p) key=$(basename "$2" .pub); shift ;;
  esac
  shift
done
if [[ $mode == -S ]]; then
  { echo release; cat "$text"; } > "$signature"
  [[ ! -e spoilt ]] || echo more >> "$signature"
else
  { echo "$key"; cat "$text"; } | cmp -s - "$signature"
fi
"#;

/// The stand-in for `cargo run ... --example NAME -- ARGS`: its output is the name and the arguments, a line each.
const CARGO: &str = r#"#!/bin/bash
while [[ $1 != --example ]]; do shift; done
echo "$2"; shift 3
printf '%s\n' "$@"
"#;

fn deploy() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy")
}

/// A scratch checkout with the scripts, the stand-ins in `bin` and an empty home.
fn checkout() -> TempDir {
    let root = tempfile::tempdir().expect("a scratch folder");
    for folder in ["deploy/withdrawn-modules", "bin", "home"] {
        fs::create_dir_all(root.path().join(folder)).expect("a folder");
    }
    for name in ["check-signing-pc.sh", "module-sign.sh", "module-withdraw.sh"] {
        fs::copy(deploy().join(name), root.path().join("deploy").join(name)).expect("a script");
    }
    for (name, text) in [("minisign", MINISIGN), ("keepassxc-cli", "#!/bin/bash\n"), ("cargo", CARGO)] {
        let path = root.path().join("bin").join(name);
        fs::write(&path, text).expect("a stand-in");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("its rights");
    }
    root
}

/// Runs `script` in the checkout `root`, as its recipe does.
fn run(root: &TempDir, script: &str, args: &[&str]) -> Output {
    let path = format!("{}:/usr/bin:/bin", root.path().join("bin").display());
    Command::new(root.path().join("deploy").join(script))
        .args(args)
        .current_dir(root.path())
        .env_clear()
        .env("PATH", path)
        .env("HOME", root.path().join("home"))
        .env("SCOPEWRIGHT_ETC", root.path().join("etc"))
        .env("SCOPEWRIGHT_RELEASE_KDBX", "keys.kdbx")
        .output()
        .expect("the script starts")
}

fn read(root: &TempDir, name: &str) -> Option<String> {
    fs::read_to_string(root.path().join(name)).ok()
}

#[test]
fn a_module_gets_the_signature_of_its_text_beside_it() {
    let root = checkout();
    let output = run(&root, "module-sign.sh", &["a program", "linux-x86_64"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let signed = read(&root, "a program.minisig").expect("a signature");
    assert_eq!(signed, "release\nmodule_text\na program\nlinux-x86_64\n");
}

#[test]
fn a_signature_that_does_not_fit_is_not_kept() {
    let root = checkout();
    fs::write(root.path().join("spoilt"), "").expect("the mark");
    assert!(!run(&root, "module-sign.sh", &["program", "linux-x86_64"]).status.success());
    assert_eq!(read(&root, "program.minisig"), None);
    assert!(!run(&root, "module-withdraw.sh", &["Faulty.", "program"]).status.success());
    assert_eq!(read(&root, LIST), None);
}

const LIST: &str = "deploy/withdrawn-modules/list.txt";
const LIST_SIGNATURE: &str = "deploy/withdrawn-modules/list.txt.minisig";

#[test]
fn the_next_list_is_made_from_a_signed_one_alone() {
    let root = checkout();
    let withdraw = || run(&root, "module-withdraw.sh", &["It writes past a table.", "one", "two words"]);
    assert!(withdraw().status.success());
    let list = read(&root, LIST).expect("a list");
    assert!(list.starts_with(&format!("withdrawn_modules\n{LIST}\n")), "{list}");
    assert!(list.ends_with("\nIt writes past a table.\none\ntwo words\n"), "{list}");
    assert_eq!(read(&root, LIST_SIGNATURE), Some(format!("release\n{list}")));

    // the backup key counts as well
    fs::write(root.path().join(LIST_SIGNATURE), format!("backup\n{list}")).expect("the signature");
    assert!(withdraw().status.success());

    fs::write(root.path().join(LIST), "changed").expect("the list");
    let refused = withdraw();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("does not fit: take both files from the last commit"));
    assert_eq!(read(&root, LIST).as_deref(), Some("changed"));
}

#[test]
fn a_pc_that_runs_nightlies_signs_no_module() {
    let root = checkout();
    let config = root.path().join("home/.config/scopewright");
    fs::create_dir_all(&config).expect("a folder");
    fs::write(config.join("scopewright.toml"), "updates.channel = \"nightly\"\n").expect("the settings");
    for script in ["module-sign.sh", "module-withdraw.sh"] {
        let refused = run(&root, script, &["program", "linux-x86_64"]);
        assert!(String::from_utf8_lossy(&refused.stderr).contains("its update channel is nightly"), "{script}");
    }
}
