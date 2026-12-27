//! The two scripts around the nightly key (PLAT-84): `deploy/nightly-signing.sh` stores it only once GitHub holds the
//! branch and the environment, which a stand-in for `gh` answers for, and `deploy/check-signing-pc.sh` refuses to sign
//! releases on a PC that runs nightlies.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

/// The stand-in for `gh`: each address answers with its file in `$FAKE`, a POST or PUT puts what the script asks for
/// there from `$FAKE/after`, and a secret stored is a file.
const GH: &str = r#"#!/bin/bash
set -euo pipefail
echo "$*" >> "$FAKE/calls"
if [[ $1 == secret ]]; then cat > "$FAKE/secret"; exit; fi
shift
method=GET query=. address=
while [[ $# -gt 0 ]]; do
  case $1 in
    -X) method=$2; shift ;;
    -q) query=$2; shift ;;
    -f) shift ;;
    --input) cat >> "$FAKE/asked"; shift ;;
    --paginate) ;;
    *) address=$1 ;;
  esac
  shift
done
address=${address#repos/example/app/} address=${address%%\?*}
file=$FAKE/${address//\//_}.json
if [[ $method != GET ]]; then cp -r "$FAKE/after/." "$FAKE/"; exit; fi
jq -r "$query" "$file"
"#;

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy").join(name)
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
    fs::write(path, text).expect("a file");
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

/// GitHub as the script leaves it: each address and its answer.
fn ready() -> [(&'static str, Value); 6] {
    let file = |path: &str| json!({ "type": "blob", "path": path });
    [
        (
            "git_trees_nightly-signing",
            json!({ "tree": [
                { "type": "tree", "path": ".github" },
                file(".github/workflows/nightly.yml"),
                file(".github/workflows/release.yml"),
            ] }),
        ),
        ("rulesets", json!([{ "id": 5, "name": "nightly-signing" }, { "id": 6, "name": "other" }])),
        (
            "rulesets_5",
            json!({
                "enforcement": "active", "target": "branch", "bypass_actors": [],
                "conditions": { "ref_name": { "include": ["refs/heads/nightly-signing"], "exclude": [] } },
                "rules": [{ "type": "deletion" }, { "type": "non_fast_forward" }, { "type": "update" }],
            }),
        ),
        ("environments", json!({ "environments": [{ "name": "nightly-signing" }] })),
        (
            "environments_nightly-signing",
            json!({
                "can_admins_bypass": false,
                "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true },
            }),
        ),
        (
            "environments_nightly-signing_deployment-branch-policies",
            json!({ "total_count": 1, "branch_policies": [{ "id": 1, "name": "nightly-signing", "type": "branch" }] }),
        ),
    ]
}

/// A made-up line in the form of an unencrypted secret key.
fn key() -> String {
    format!("RWQAAEIy{}=", "A".repeat(203))
}

struct Stored {
    output: Output,
    dir: TempDir,
}

impl Stored {
    fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.dir.path().join(name)).ok()
    }

    fn refused(&self, why: &str) {
        assert!(!self.output.status.success(), "it passed");
        let said = said(&self.output);
        assert!(said.contains(why) && said.ends_with("the key is not stored"), "{said}");
        assert_eq!(self.read("secret"), None);
        assert!(!self.read("calls").unwrap_or_default().contains("secret set"));
    }
}

/// Runs the script against `now`, which a change turns into `after`, with `stdin`.
fn store(now: &[(&str, Value)], after: &[(&str, Value)], stdin: &str) -> Stored {
    let dir = tempfile::tempdir().expect("a scratch folder");
    for (name, answer) in now {
        write(&dir.path().join(format!("{name}.json")), &answer.to_string());
    }
    fs::create_dir_all(dir.path().join("after")).expect("a folder");
    for (name, answer) in after {
        write(&dir.path().join(format!("after/{name}.json")), &answer.to_string());
    }
    let gh = dir.path().join("bin/gh");
    write(&gh, GH);
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("a program");
    let path = format!("{}:{}", dir.path().join("bin").display(), std::env::var("PATH").unwrap_or_default());
    let mut child = Command::new("bash")
        .arg(script("nightly-signing.sh"))
        .env("PATH", path)
        .env("FAKE", dir.path())
        .env("GH_REPO", "example/app")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("bash runs");
    // a script that stops before it reads the key closes the pipe
    let _closed = child.stdin.take().expect("its stdin").write_all(stdin.as_bytes());
    Stored { output: child.wait_with_output().expect("it ends"), dir }
}

#[test]
fn the_key_is_stored_once_the_rules_are_there_and_read_back() {
    // nothing but the branch is there: the script makes the rest first
    let [tree, _, ruleset, _, environment, policies] = ready();
    let bare = [tree, ("rulesets", json!([])), ("environments", json!({ "environments": [] }))];
    let [_, rulesets, .., _, _] = ready();
    let after = [rulesets, ruleset, environment, policies];
    let text = format!("untrusted comment: minisign secret key\n{}\n", key());
    for (now, after, makes) in [(&bare[..], &after[..], true), (&ready()[..], &[], false)] {
        let stored = store(now, after, &text);
        assert!(stored.output.status.success(), "{}", said(&stored.output));
        assert_eq!(stored.read("secret"), Some(key() + "\n"));
        let calls = stored.read("calls").expect("the calls");
        assert_eq!(calls.lines().last(), Some("secret set NIGHTLY_SIGNING_KEY --env nightly-signing"));
        assert!(!calls.contains(&key()), "the key is in no argument");
        assert_eq!(calls.contains("-X"), makes, "{calls}");
        if makes {
            let asked = stored.read("asked").expect("what it asked for");
            let asked: Vec<Value> = serde_json::Deserializer::from_str(&asked).into_iter().collect::<Result<_, _>>().expect("JSON");
            assert_eq!(asked[0]["bypass_actors"], json!([]));
            assert_eq!(asked[0]["conditions"]["ref_name"]["include"], json!(["refs/heads/nightly-signing"]));
            assert_eq!(asked[1]["can_admins_bypass"], json!(false));
        }
    }
}

#[test]
fn the_key_is_not_stored_while_a_rule_is_missing_or_wider() {
    let policies = "environments_nightly-signing_deployment-branch-policies";
    let policy = |name: &str, kind: &str| json!({ "name": name, "type": kind });
    let own = policy("nightly-signing", "branch");
    let changes = [
        (
            "git_trees_nightly-signing",
            "/tree/0",
            json!({ "type": "blob", "path": "build.rs" }),
            "holds other files",
        ),
        ("rulesets_5", "/enforcement", json!("disabled"), "does not hold the branch for everybody"),
        (
            "rulesets_5",
            "/bypass_actors",
            json!([{ "actor_type": "RepositoryRole" }]),
            "does not hold the branch",
        ),
        ("rulesets_5", "/bypass_actors", json!(null), "does not hold the branch"),
        ("rulesets_5", "/rules", json!([{ "type": "deletion" }]), "does not hold the branch"),
        (
            "rulesets_5",
            "/conditions/ref_name/include",
            json!(["refs/heads/other"]),
            "does not hold the branch",
        ),
        ("environments_nightly-signing", "/can_admins_bypass", json!(true), "Allow administrators to bypass"),
        (
            "environments_nightly-signing",
            "/deployment_branch_policy",
            json!(null),
            "is not limited to chosen branches",
        ),
        (policies, "", json!({ "total_count": 0, "branch_policies": [] }), "is open to another"),
        (
            policies,
            "",
            json!({ "total_count": 2, "branch_policies": [own, policy("*", "branch")] }),
            "is open to another",
        ),
        (policies, "/branch_policies/0", policy("nightly", "branch"), "is open to another"),
        (policies, "/branch_policies/0", policy("nightly-signing", "tag"), "is open to another"),
    ];
    for (address, place, value, why) in changes {
        let mut now = ready();
        let (_, answer) = now.iter_mut().find(|(name, _)| *name == address).expect("the address");
        *answer.pointer_mut(place).expect("the field") = value;
        store(&now, &[], &key()).refused(why);
    }
    for (address, _) in ready() {
        let now: Vec<_> = ready().into_iter().filter(|(name, _)| *name != address).collect();
        store(&now, &[], &key()).refused("the key is not stored");
    }
}

#[test]
fn only_an_unencrypted_minisign_secret_key_is_stored() {
    let public = format!("RW{}", "A".repeat(54));
    let encrypted = format!("RWRTY0Iy{}=", "A".repeat(203));
    let two = format!("{0}\n{0}\n", key());
    for text in ["", "untrusted comment: a key\n", &public, &encrypted, &two] {
        store(&ready(), &[], text).refused("stdin holds no minisign secret key");
    }
}

/// Runs the check in a scratch home that `fill` readies, with `env`; what it said when it refused.
fn check(fill: impl Fn(&Path), env: &[(&str, &str)]) -> Result<(), String> {
    let home = tempfile::tempdir().expect("a scratch folder");
    fill(home.path());
    let output = Command::new("bash")
        .arg(script("check-signing-pc.sh"))
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("SCOPEWRIGHT_UPDATES_CHANNEL")
        .env("HOME", home.path())
        .env("SCOPEWRIGHT_ETC", home.path().join("etc"))
        .envs(env.iter().copied())
        .output()
        .expect("bash runs");
    if output.status.success() { Ok(()) } else { Err(said(&output)) }
}

#[test]
fn a_pc_that_runs_nightlies_does_not_sign_releases() {
    let person = ".config/scopewright/scopewright.toml";
    let says = |file: &'static str, text: &'static str| move |home: &Path| write(&home.join(file), text);
    let keeps = |release: &'static str| {
        move |home: &Path| write(&home.join(".local/lib/scopewright/releases").join(release).join("scopewright"), "")
    };
    assert_eq!(check(|_| {}, &[]), Ok(()));
    assert_eq!(check(says(person, "[updates]\nchannel = \"beta\"\n# channel = \"nightly\"\n"), &[]), Ok(()));
    assert_eq!(check(keeps("0.37.0-beta.2-ab12cd3"), &[]), Ok(()));

    let refused = |checked: Result<(), String>, why: &str| {
        let said = checked.expect_err("it passed");
        assert!(said.contains(why) && said.lines().count() == 1, "{said}");
    };
    refused(check(keeps("0.37.0-nightly.20261227.1-ab12cd3"), &[]), "it keeps the nightly");
    for text in [
        "[updates]\nchannel = \"nightly\"\n",
        "updates.channel='nightly'",
        "updates = { mode = \"off\", channel = \"nightly\" }\n",
    ] {
        refused(check(says(person, text), &[]), "its update channel is nightly");
        refused(check(says("etc/scopewright/scopewright.toml", text), &[]), "its update channel is nightly");
    }
    refused(
        check(|_| {}, &[("SCOPEWRIGHT_UPDATES_CHANNEL", "nightly")]),
        "SCOPEWRIGHT_UPDATES_CHANNEL is nightly",
    );
    // a settings file that does not read says nothing for this PC
    refused(check(|home| fs::create_dir_all(home.join(person)).expect("a folder"), &[]), "cannot be read");
}

#[test]
fn release_sign_checks_the_pc_first() {
    let justfile = fs::read_to_string(script("../justfile")).expect("the justfile");
    let (_, recipe) = justfile.split_once("\nrelease-sign version *flags:").expect("the recipe");
    let first = recipe.lines().nth(1).expect("its first line");
    assert_eq!(first.trim(), "deploy/check-signing-pc.sh");
    assert!(
        recipe.starts_with(" && (_release-sign version flags)\n"),
        "nothing is built or fetched before the check"
    );
}
