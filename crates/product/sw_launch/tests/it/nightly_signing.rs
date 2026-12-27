//! The scripts around the nightly key (PLAT-84): `deploy/nightly-signing.sh` stores it only once GitHub holds the branch
//! and the environment, which a stand-in for `gh` answers for, `deploy/check-signing-pc.sh` refuses to sign releases on
//! a PC that runs nightlies, and `deploy/nightly-gone-back.sh` says when a nightly would undo the way back.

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
[[ $address != compare/* || -f $file ]] || file=$FAKE/compare.json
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

/// The commit and the tree of the branch nightly-signing.
const TIP: &str = "cccccccccccccccccccccccccccccccccccccccc";
const TREE: &str = "git_trees_dddddddddddddddddddddddddddddddddddddddd";

/// The two workflow files of the checkout, each with its text and git's hash of it.
const FILES: [(&str, &str, &str); 2] = [
    (".github/workflows/nightly.yml", "name: Nightly\n", "78f62a4519f13d8c62c79f02b90b9e868231faa6"),
    (".github/workflows/release.yml", "name: Release\n", "1e484d05e4e249460acdf7837d7fc49e4199ba32"),
];

/// GitHub as the script leaves it: each address and its answer.
fn ready() -> [(&'static str, Value); 13] {
    let file = |(path, _, sha): (&str, &str, &str)| json!({ "type": "blob", "path": path, "sha": sha });
    [
        ("git_ref_heads_nightly", json!({ "object": { "sha": "e".repeat(40) } })),
        ("compare", json!({ "status": "ahead" })),
        ("git_ref_heads_nightly-signing", json!({ "object": { "sha": TIP } })),
        ("git_commits_cccccccccccccccccccccccccccccccccccccccc", json!({ "tree": { "sha": "d".repeat(40) } })),
        (
            TREE,
            json!({ "tree": [{ "type": "tree", "path": ".github", "sha": "0" }, file(FILES[0]), file(FILES[1])] }),
        ),
        (
            "actions_runs",
            json!({ "workflow_runs": [run(1, TIP, "in_progress", "2999-01-01"), run(2, OLD, "completed", "2020-01-01")] }),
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
        (
            "pulls",
            json!([{ "state": "closed", "merged_at": null, "html_url": "https://github.com/example/app/pull/3" }]),
        ),
        ("environments", json!({ "environments": [{ "name": "nightly-signing" }] })),
        ("environments_nightly-signing_secrets", json!({ "secrets": [] })),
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

/// Another commit of the branch, from before the rule.
const OLD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn run(id: u32, commit: &str, status: &str, day: &str) -> Value {
    json!({
        "id": id, "head_sha": commit, "status": status, "created_at": format!("{day}T00:00:00Z"),
        "html_url": format!("https://github.com/example/app/actions/runs/{id}"),
    })
}

/// A made-up line in the form of an unencrypted secret key.
fn key() -> String {
    format!("RWQAAEI{:A<204}=", "y")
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
        assert!(said.contains(why) && said.ends_with("this run stored no key"), "{said}");
        assert_eq!(self.read("secret"), None);
        assert!(!self.read("calls").unwrap_or_default().contains("secret set"));
    }
}

/// Runs the script against `now`, which a change turns into `after`, with `stdin`.
fn store(now: &[(&str, Value)], after: &[(&str, Value)], stdin: &str) -> Stored {
    store_from(|_| {}, now, after, stdin)
}

fn git(checkout: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(checkout)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .status();
    assert!(done.expect("git runs").success(), "git {args:?}");
}

/// As [`store`], from a checkout that `change` changed after its commit.
fn store_from(change: impl Fn(&Path), now: &[(&str, Value)], after: &[(&str, Value)], stdin: &str) -> Stored {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let checkout = dir.path().join("checkout");
    for (path, text, _) in FILES {
        write(&checkout.join(path), text);
    }
    write(
        &checkout.join("deploy/nightly-signing.sh"),
        &fs::read_to_string(script("nightly-signing.sh")).expect("the script"),
    );
    git(&checkout, &["init", "-q"]);
    git(&checkout, &["add", "-A"]);
    git(&checkout, &["commit", "-q", "-m", "work"]);
    change(&checkout);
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
        .arg(checkout.join("deploy/nightly-signing.sh"))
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
    let made = |name: &str| name.starts_with("rulesets") || name.starts_with("environments_");
    let (after, mut bare): (Vec<_>, Vec<_>) = ready().into_iter().partition(|(name, _)| made(name));
    bare.retain(|(name, _)| *name != "environments");
    bare.extend([("rulesets", json!([])), ("environments", json!({ "environments": [] }))]);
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
            TREE,
            "/tree/0",
            json!({ "type": "blob", "path": "build.rs", "sha": "0" }),
            "does not hold exactly the nightly.yml and release.yml of this checkout",
        ),
        (TREE, "/tree/1/sha", json!("b".repeat(40)), "does not hold exactly the nightly.yml"),
        (TREE, "/tree/1/path", json!("nightly.yml"), "does not hold exactly the nightly.yml"),
        ("compare", "/status", json!("diverged"), "is not on the branch nightly"),
        ("compare", "/status", json!("behind"), "is not on the branch nightly"),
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
        store(&now, &[], &key()).refused("this run stored no key");
    }
}

/// [`ready`] with `value` in place of the answer of `address`.
fn ready_but(address: &str, value: Value) -> Vec<(&'static str, Value)> {
    let mut now = ready().to_vec();
    now.iter_mut().find(|(name, _)| *name == address).expect("the address").1 = value;
    now
}

const SECRETS: &str = "environments_nightly-signing_secrets";
const POLICIES: &str = "environments_nightly-signing_deployment-branch-policies";
const LEAKED: &str = "it counts as leaked, so make a new one";

fn a_key() -> Value {
    json!({ "secrets": [{ "name": "NIGHTLY_SIGNING_KEY" }] })
}

/// GitHub lists the run of a merged pull request under the branch it came from.
#[test]
fn a_pull_request_merged_into_the_branch_or_open_stops_the_key() {
    let pull = |id: u32, state: &str, merged: Value| json!({ "state": state, "merged_at": merged, "html_url": format!("https://github.com/example/app/pull/{id}") });
    let open = store(&ready_but("pulls", json!([pull(4, "open", json!(null))])), &[], &key());
    open.refused("is open: open https://github.com/example/app/pull/4. Close it without a merge, then run this again");
    let both = json!([pull(4, "open", json!(null)), pull(5, "closed", json!("2020-01-01T00:00:00Z"))]);
    let mut now = ready_but("pulls", both);
    let merged = store(&now, &[], &key());
    merged.refused("merged https://github.com/example/app/pull/5. It cannot be deleted");
    assert!(said(&merged.output).contains("need another branch name"));
    assert!(!said(&merged.output).contains(LEAKED));
    now.iter_mut().find(|(name, _)| *name == SECRETS).expect("the secrets").1 = a_key();
    store(&now, &[], &key()).refused(LEAKED);
}

/// A later change of the files closes the environment first: only the script opens it, once all is checked.
#[test]
fn a_closed_environment_gets_its_branch_back_last_and_keeps_its_key() {
    let mut closed = ready_but(POLICIES, json!({ "total_count": 0, "branch_policies": [] }));
    let opened: Vec<_> = ready().into_iter().filter(|(name, _)| *name == POLICIES).collect();
    let empty = store(&closed, &opened, &key());
    assert!(empty.output.status.success(), "{}", said(&empty.output));

    closed.iter_mut().find(|(name, _)| *name == SECRETS).expect("the secrets").1 = a_key();
    let stored = store(&closed, &opened, "");
    assert!(stored.output.status.success(), "{}", said(&stored.output));
    assert!(String::from_utf8_lossy(&stored.output.stdout).contains("keeps the key stored before"));
    assert_eq!(stored.read("secret"), None);
    let calls = stored.read("calls").expect("the calls");
    let at = |part: &str| calls.lines().position(|call| call.contains(part)).unwrap_or_else(|| panic!("no {part}: {calls}"));
    let order = ["/git/trees/", "/pulls?state=all&base=nightly-signing", "/actions/runs?", "-X POST"].map(at);
    assert!(order.is_sorted(), "{calls}");
    assert!(!calls.contains("DELETE"), "{calls}");

    // what is not right leaves it closed
    let foreign = json!({ "workflow_runs": [run(7, OLD, "completed", "2999-01-01")] });
    for (address, value) in [
        ("actions_runs", foreign),
        (TREE, json!({ "tree": [] })),
        ("pulls", json!([{ "state": "open", "html_url": "x" }])),
    ] {
        let mut now = closed.clone();
        now.iter_mut().find(|(name, _)| *name == address).expect("the address").1 = value;
        let stored = store(&now, &opened, "");
        stored.refused("");
        assert!(!stored.read("calls").expect("the calls").contains("-X"), "{address}");
    }
}

/// What could have reached a stored key counts as if it had; nothing says to delete the environment that holds it.
#[test]
fn a_stored_key_that_something_foreign_could_reach_counts_as_leaked() {
    let foreign = json!({ "workflow_runs": [run(7, OLD, "completed", "2999-01-01")] });
    let wide = json!({ "total_count": 1, "branch_policies": [{ "name": "*", "type": "branch" }] });
    let unlimited = json!({ "can_admins_bypass": false, "deployment_branch_policy": null });
    for (address, value) in [
        ("actions_runs", foreign),
        (POLICIES, wide),
        ("environments_nightly-signing", unlimited),
    ] {
        for (secrets, leaked) in [(a_key(), true), (json!({ "secrets": [] }), false)] {
            let mut now = ready_but(address, value.clone());
            now.iter_mut().find(|(name, _)| *name == SECRETS).expect("the secrets").1 = secrets;
            let stored = store(&now, &[], &key());
            stored.refused("");
            let said = said(&stored.output);
            assert_eq!(said.contains(LEAKED), leaked, "{address}: {said}");
            assert!(!said.contains("delete the environment"), "{said}");
            assert_eq!(said.contains("delete it, then run this again"), address == "actions_runs" && !leaked, "{said}");
        }
    }
}

/// A run of a commit that was on the branch before the rule: it would take the key once its last job starts, or once it
/// is started again.
#[test]
fn a_run_of_another_commit_stops_the_key_and_is_named() {
    for (status, day) in [("in_progress", "2020-01-01"), ("queued", "2999-01-01"), ("completed", "2999-01-01")] {
        let mut now = ready();
        let (_, runs) = now.iter_mut().find(|(name, _)| *name == "actions_runs").expect("the runs");
        runs["workflow_runs"] = json!([
            run(1, TIP, "completed", "2999-01-01"),
            run(7, OLD, status, day),
            run(8, OLD, status, day)
        ]);
        let stored = store(&now, &[], &key());
        stored.refused(&format!("Run 7, {status}, https://github.com/example/app/actions/runs/7; run 8, "));
        assert!(said(&stored.output).contains("cancel it if it is not over, delete it, then run this again"));
    }
}

/// The branch is looked at once nobody can change it any more, and before the key is read.
#[test]
fn the_branch_and_its_runs_are_read_after_the_rule() {
    let stored = store(&ready(), &[], &key());
    let calls = stored.read("calls").expect("the calls");
    let at = |part: &str| calls.lines().position(|call| call.contains(part)).unwrap_or_else(|| panic!("no {part}: {calls}"));
    let order = [
        "/rulesets/5",
        "/git/ref/heads/nightly-signing",
        "/git/trees/",
        "/pulls?state=all",
        "/actions/runs?branch=nightly-signing",
        "secret set",
    ]
    .map(at);
    assert!(order.is_sorted(), "{calls}");
}

/// Other files than the checkout's: the checkout is newer than the branch, or somebody else put them there.
#[test]
fn other_files_beside_a_stored_key_say_what_they_may_mean() {
    let mut now = ready_but(TREE, json!({ "tree": [] }));
    let why = "If they were never copied from nightly, the key stored there counts as leaked";
    assert!(!said(&store(&now, &[], "").output).contains(why));
    now.iter_mut().find(|(name, _)| *name == SECRETS).expect("the secrets").1 = a_key();
    store(&now, &[], "").refused(why);
}

#[test]
fn a_checkout_with_changes_stores_no_key() {
    let changed = |file: &'static str| move |checkout: &Path| write(&checkout.join(file), "name: Other\n");
    for file in [FILES[0].0, "deploy/more.sh"] {
        store_from(changed(file), &ready(), &[], &key()).refused("has changes: commit or remove them first");
    }
    // committed, it is another file than the branch's
    let commit = |checkout: &Path| {
        write(&checkout.join(FILES[1].0), "name: Other\n");
        git(checkout, &["commit", "-qam", "more"]);
    };
    store_from(commit, &ready(), &[], &key()).refused("does not hold exactly the nightly.yml and release.yml");
}

/// What `deploy/nightly-gone-back.sh` says of kept nightlies, each a version and a commit, where `newer` holds the pairs
/// of commits of which the second is the newer.
fn gone_back(nightlies: &[(&str, char)], newer: &[(char, &str)]) -> String {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let sha = |c: char| c.to_string().repeat(40);
    let release = |(tag, commit): &(&str, char)| {
        let body = format!(
            "Built from [{commit}](https://github.com/example/app/commit/{}) of the branch.\n\nMore.",
            sha(*commit)
        );
        json!({ "tag_name": tag, "prerelease": true, "draft": false, "body": body })
    };
    let mut releases: Vec<Value> = nightlies.iter().map(release).collect();
    releases.push(json!({ "tag_name": "v0.37.0-beta.2", "prerelease": true, "draft": false, "body": null }));
    write(&dir.path().join("releases.json"), &Value::from(releases).to_string());
    write(&dir.path().join("compare.json"), r#"{ "status": "behind" }"#);
    for (older, newer) in newer {
        let newer = if newer.len() == 1 { newer.repeat(40) } else { (*newer).to_owned() };
        write(&dir.path().join(format!("compare_{}...{newer}.json", sha(*older))), r#"{ "status": "ahead" }"#);
    }
    let gh = dir.path().join("bin/gh");
    write(&gh, GH);
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("a program");
    let path = format!("{}:{}", dir.path().join("bin").display(), std::env::var("PATH").unwrap_or_default());
    let output = Command::new("bash")
        .arg(script("nightly-gone-back.sh"))
        .env("PATH", path)
        .env("FAKE", dir.path())
        .env("GH_REPO", "example/app")
        .output()
        .expect("bash runs");
    assert!(output.status.success(), "it stops nothing: {}", said(&output));
    said(&output)
}

#[test]
fn a_nightly_that_undoes_the_way_back_is_announced() {
    let [first, second, third] = [
        "0.37.0-nightly.20261226.1",
        "0.37.0-nightly.20261227.9",
        "0.37.0-nightly.20261227.10",
    ];
    // the commits a, b and c in the order of the branch
    let newer = [
        ('a', "b"),
        ('a', "c"),
        ('b', "c"),
        ('a', "nightly"),
        ('b', "nightly"),
        ('c', "nightly"),
    ];
    let back = gone_back(&[(second, 'b'), (first, 'a'), (third, 'a')], &newer);
    assert_eq!(
        back,
        format!(
            "nightly: the newest commit holds bbbbbbbbb of {second}, which the channel went back from: cancel the run if that is not meant"
        )
    );
    // forward all the way, or past the commit gone back from
    assert_eq!(gone_back(&[(first, 'a'), (second, 'b'), (third, 'c')], &newer), "");
    assert_eq!(gone_back(&[(first, 'b'), (second, 'a'), (third, 'c')], &newer), "");
    // the branch no longer holds it
    assert_eq!(gone_back(&[(second, 'b'), (third, 'a')], &[('a', "b")]), "");
    assert_eq!(gone_back(&[], &[]), "");
}

#[test]
fn only_an_unencrypted_minisign_secret_key_is_stored() {
    let public = format!("RW{}", "A".repeat(54));
    let encrypted = format!("RWRTY0I{:A<204}=", "y");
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
    // the releases on another disk, behind a link
    let linked = |home: &Path| {
        write(&home.join("disk/releases/0.37.0-nightly.20261227.1-ab12cd3/scopewright"), "");
        fs::create_dir_all(home.join(".local/lib")).expect("a folder");
        std::os::unix::fs::symlink(home.join("disk"), home.join(".local/lib/scopewright")).expect("a link");
    };
    refused(check(linked, &[]), "it keeps the nightly");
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
