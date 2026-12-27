//! The steps of the nightly channel's workflow (PLAT-84), run as `.github/workflows/nightly.yml` holds them, on a scratch
//! repository with `gh`, `date` and `minisign` stood in for: which commit and version a run takes and when it takes
//! none, what the signing step refuses, and which releases the clean-up removes.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

/// The stand-in for `gh`: it answers from files in `$FAKE` and writes down each call.
const GH: &str = r#"#!/bin/bash
echo "$*" >> "$FAKE/calls"
case "$1 $2" in
  "release view") cat "$FAKE/assets" ;;
  "release download") for to; do :; done; cp "$FAKE/$to" "$to" ;;
  "release list") cat "$FAKE/releases.json" ;;
  "release delete" | "release create" | "release upload") ;;
  "run download") if [[ -d $FAKE/artifacts ]]; then cp -r "$FAKE/artifacts" artifacts; else mkdir -p built && cp "$FAKE/built.json" built/nightly.json; fi ;;
  "api repos/"*) cat "$FAKE/compare" ;;
  "api -H") cat "$FAKE/nightly.pub" ;;
  *) echo "no answer to gh $*" >&2; exit 1 ;;
esac
"#;

/// The clock: 27 Dec 2026, 21:17 UTC.
const DATE: &str = r#"#!/bin/bash
case "$*" in
  *yesterday*) echo 20261226 ;;
  *%H*) echo 2026-12-27T21:17:00Z ;;
  *) echo 20261227 ;;
esac
"#;

/// The stand-in for minisign: a signature is the key's own line, which the public key must equal.
const MINISIGN: &str = r#"#!/bin/bash
if [[ $1 == -S ]]; then
  [[ $2 == -W && $3 == -s && $5 == -m && $7 == -x ]] || exit 2
  echo "$4" > "$FAKE/key-path"
  tail -n 1 "$4" > "$8"
else
  [[ $1 == -V && $2 == -p && $7 == "" ]] || [[ $6 == -x ]] || exit 2
  [[ $(tail -n 1 "$3") == "$(cat "$7")" ]]
fi
"#;

const PUB: &str = "deploy/release-keys/nightly.pub";

/// The script of the step named `name` in nightly.yml.
fn step(name: &str) -> String {
    step_of("nightly.yml", name)
}

/// The script of the step named `name` in the workflow `file`.
fn step_of(file: &str, name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.github/workflows").join(file);
    let workflow = fs::read_to_string(path).expect("the workflow");
    let (_, rest) = workflow.split_once(&format!("- name: {name}\n")).unwrap_or_else(|| panic!("no step {name:?}"));
    let (_, body) = rest.split_once("        run: |\n").expect("the step's script");
    let indent = " ".repeat(10);
    let lines = body.lines().map_while(|line| line.strip_prefix(&indent).or(line.is_empty().then_some("")));
    lines.fold(String::new(), |script, line| script + line + "\n")
}

/// A repository on the branch nightly, the stand-ins, and what `gh` answers.
struct Scratch {
    dir: TempDir,
}

impl Scratch {
    fn new() -> Self {
        let scratch = Self { dir: tempfile::tempdir().expect("a scratch folder") };
        for (name, text) in [("gh", GH), ("date", DATE), ("minisign", MINISIGN)] {
            let file = scratch.path(&format!("bin/{name}"));
            scratch.write(&format!("bin/{name}"), text);
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).expect("a program");
        }
        scratch.write("fake/assets", "stable.json\nbeta.json\n");
        scratch.write("fake/calls", "");
        scratch.write("repo/Cargo.toml", &manifest("0.37.0-beta.2"));
        scratch.git(&["init", "-q", "-b", "nightly"]);
        scratch
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        fs::write(path, text).expect("a file");
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(self.path("repo"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("git runs");
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).expect("text").trim().to_owned()
    }

    /// Commits the repository as it is; the commit.
    fn commit(&self) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "work"]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// The repository with a nightly key, committed; the commit.
    fn with_key(&self) -> String {
        self.write(&format!("repo/{PUB}"), "untrusted comment: a test key\nKEY-A\n");
        self.write("repo/deploy/release-keys/backup.pub", "untrusted comment: a test key\nKEY-SPARE\n");
        self.commit()
    }

    /// Has the channel's last nightly be `version` of `commit`.
    fn published(&self, version: &str, commit: &str, serial: u64) {
        self.write("fake/last.json.minisig", "KEY-A\n");
        self.write("fake/assets", "stable.json\nnightly.json\nnightly.json.minisig\n");
        let last = json!({ "version": version, "commit": commit, "serial": serial });
        self.write("fake/last.json", &last.to_string());
    }

    /// Runs `script` in the repository as GitHub does, with `env`.
    fn run(&self, script: &str, env: &[(&str, &str)]) -> Ran {
        self.write("fake/output", "");
        let path = format!("{}:{}", self.path("bin").display(), std::env::var("PATH").unwrap_or_default());
        let output = Command::new("bash")
            .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", script])
            .current_dir(self.path("repo"))
            .env("PATH", path)
            .env("FAKE", self.path("fake"))
            .env("GITHUB_OUTPUT", self.path("fake/output"))
            .env("GITHUB_STEP_SUMMARY", self.path("fake/summary"))
            .env("GITHUB_REPOSITORY", "example/app")
            .env("GITHUB_REF", "refs/heads/nightly-signing")
            .env("GITHUB_SERVER_URL", "https://github.com")
            .env("GITHUB_RUN_ID", "7")
            .envs(env.iter().copied())
            .output()
            .expect("bash runs");
        Ran {
            output,
            outputs: fs::read_to_string(self.path("fake/output")).expect("the outputs"),
        }
    }

    /// Runs the plan's step over the checked out branch nightly; the run's own commit is one of another branch.
    fn plan(&self, chosen: &str) -> Ran {
        let env = [("GITHUB_SHA", COMMIT), ("CHOSEN", chosen), ("MINISIGN", "minisign")];
        self.run(&step("Choose the commit and the version"), &env)
    }
}

/// A Cargo.toml of a workspace at `version`, with a dependency of its own version.
fn manifest(version: &str) -> String {
    format!(
        "[workspace.package]\nedition = \"2024\"\nversion = \"{version}\"\n\n[workspace]\n[workspace.dependencies.x]\nversion = \"9.9.9\"\n"
    )
}

struct Ran {
    output: Output,
    outputs: String,
}

impl Ran {
    fn said(&self) -> String {
        String::from_utf8_lossy(&self.output.stdout).into_owned() + &String::from_utf8_lossy(&self.output.stderr)
    }

    /// The output `name` of a step that passed.
    fn get(&self, name: &str) -> &str {
        assert!(self.output.status.success(), "{}", self.said());
        let line = self.outputs.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('='));
        line.unwrap_or_else(|| panic!("no output {name}: {}", self.outputs))
    }

    /// Holds that the step stopped with a sentence that has `why`, and gave no output.
    fn refused(&self, why: &str) {
        assert!(!self.output.status.success(), "it passed: {}", self.said());
        assert!(self.said().contains(why), "{}", self.said());
        assert_eq!(self.outputs, "", "an output of a refused step");
    }
}

#[test]
fn the_newest_commit_gets_the_days_next_version() {
    let scratch = Scratch::new();
    let tip = scratch.with_key();
    let ran = scratch.plan("");
    assert_eq!(ran.get("version"), "0.37.0-nightly.20261227.1");
    assert_eq!(ran.get("serial"), "202612270001");
    assert_eq!((ran.get("commit"), ran.get("build"), ran.get("newest")), (tip.as_str(), "true", "true"));

    // the tags of the day count, whatever their X.Y.Z, and no other day's
    for tag in [
        "0.36.1-nightly.20261227.9",
        "0.37.0-nightly.20261227.10",
        "0.37.0-nightly.20261226.40",
        "v0.37.0-beta.2",
    ] {
        scratch.git(&["tag", tag]);
    }
    assert_eq!(scratch.plan("").get("version"), "0.37.0-nightly.20261227.11");
}

#[test]
fn a_finished_version_makes_nightlies_of_the_next_patch() {
    let scratch = Scratch::new();
    scratch.write("repo/Cargo.toml", &manifest("0.37.9"));
    scratch.with_key();
    assert_eq!(scratch.plan("").get("version"), "0.37.10-nightly.20261227.1");
}

#[test]
fn a_commit_the_channel_has_already_is_not_built_again() {
    let scratch = Scratch::new();
    let older = scratch.with_key();
    scratch.write("repo/more", "work");
    let tip = scratch.commit();
    scratch.published("0.37.0-nightly.20261226.1", &tip, 202_612_260_001);
    for chosen in ["", &tip] {
        let ran = scratch.plan(chosen);
        assert_eq!(ran.get("build"), "false");
        assert!(ran.said().contains("has 0.37.0-nightly.20261226.1 of this commit already"), "{}", ran.said());
    }
    // the way back to an older commit, and from there to the newest
    assert_eq!(scratch.plan(&older).get("version"), "0.37.0-nightly.20261227.1");
    scratch.published("0.37.0-nightly.20261227.1", &older, 202_612_270_001);
    scratch.git(&["tag", "0.37.0-nightly.20261227.1"]);
    let ran = scratch.plan("");
    assert_eq!((ran.get("commit"), ran.get("version")), (tip.as_str(), "0.37.0-nightly.20261227.2"));
}

#[test]
fn a_run_on_another_branch_stops_with_the_way_to_start_one() {
    let scratch = Scratch::new();
    scratch.with_key();
    for branch in ["refs/heads/main", "refs/heads/nightly"] {
        let env = [("GITHUB_REF", branch), ("CHOSEN", ""), ("MINISIGN", "minisign")];
        let ran = scratch.run(&step("Choose the commit and the version"), &env);
        ran.refused(&format!("not on {branch}: start one with 'just nightly'"));
    }
}

#[test]
fn a_chosen_commit_must_lie_on_the_branch_and_be_named_whole() {
    let scratch = Scratch::new();
    let older = scratch.with_key();
    scratch.git(&["checkout", "-q", "-b", "other"]);
    let other = scratch.commit();
    scratch.git(&["checkout", "-q", "nightly"]);
    scratch.write("repo/more", "work");
    scratch.commit();
    let ran = scratch.plan(&older);
    assert_eq!((ran.get("commit"), ran.get("newest")), (older.as_str(), "false"));
    scratch.plan(&other).refused("is not on the branch nightly");
    scratch.plan(&older[..12]).refused("is no commit's 40 digits");
    scratch.plan("$(touch hit)").refused("is no commit's 40 digits");
    assert!(!scratch.path("repo/hit").exists());
}

#[test]
fn a_commit_without_the_nightly_key_is_refused_in_words() {
    let scratch = Scratch::new();
    scratch.commit();
    scratch.plan("").refused("deploy/release-keys/nightly.pub is not in");
    let first = scratch.with_key();
    scratch.write(&format!("repo/{PUB}"), "untrusted comment: a test key\nKEY-B\n");
    scratch.commit();
    scratch.plan(&first).refused(&format!("{first} has another nightly key than the branch"));
}

#[test]
fn a_version_or_serial_not_above_the_last_nightly_is_refused() {
    let scratch = Scratch::new();
    scratch.with_key();
    scratch.published("0.38.0-nightly.20261226.1", "0", 202_612_260_001);
    scratch
        .plan("")
        .refused("0.37.0-nightly.20261227.1 is not above the last nightly, 0.38.0-nightly.20261226.1");
    scratch.published("0.36.0-nightly.20270101.1", "0", 202_701_010_001);
    scratch.plan("").refused("the serial 202612270001 is not above the last nightly's");
}

/// What the attest job measured of the packages of `version`.
fn packages(version: &str) -> Value {
    let package = |target: &str, kind: &str| json!({ "file": format!("scopewright-{version}-{target}.{kind}"), "size": 24, "sha256": "ab".repeat(32) });
    json!({
        "x86_64-unknown-linux-gnu": package("x86_64-unknown-linux-gnu", "tar.gz"),
        "aarch64-unknown-linux-gnu": package("aarch64-unknown-linux-gnu", "tar.gz"),
        "x86_64-pc-windows-msvc": package("x86_64-pc-windows-msvc", "zip"),
    })
}

const VERSION: &str = "0.37.0-nightly.20261227.3";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// The manifest release.yml writes of [`packages`].
fn built() -> Value {
    let url = "https://github.com/example/app";
    let mut targets = packages(VERSION);
    for (_, target) in targets.as_object_mut().expect("the targets") {
        let file = target["file"].as_str().expect("a file").to_owned();
        *target = json!({ "url": format!("{url}/releases/download/{VERSION}/{file}"), "size": target["size"], "sha256": target["sha256"] });
    }
    json!({
        "schema": 1, "app": "scopewright", "channel": "nightly", "serial": 202_612_270_003_u64, "version": VERSION,
        "commit": COMMIT, "published": "2026-12-27T20:00:00Z", "notes_url": format!("{url}/blob/{COMMIT}/CHANGELOG.md"),
        "targets": targets,
    })
}

/// Runs the signing job's check of `manifest` with `env` over the good values.
fn checked(manifest: &Value, compare: &str, env: &[(&str, &str)]) -> (Scratch, Ran) {
    let scratch = Scratch::new();
    scratch.write("fake/built.json", &manifest.to_string());
    scratch.write("fake/compare", compare);
    scratch.write("fake/nightly.pub", "untrusted comment: a test key\nKEY-A\n");
    let measured = packages(VERSION).to_string();
    let good = [
        ("COMMIT", COMMIT),
        ("VERSION", VERSION),
        ("PACKAGES", &measured),
        ("REPO_URL", "https://github.com/example/app"),
    ];
    let env: Vec<_> = good.into_iter().chain(env.iter().copied()).collect();
    let ran = scratch.run(&step("Write the manifest from checked values, and hold the built one to it"), &env);
    (scratch, ran)
}

#[test]
fn the_manifest_signed_is_written_from_the_checked_values() {
    for compare in ["ahead", "identical"] {
        let (scratch, ran) = checked(&built(), compare, &[]);
        assert!(ran.output.status.success(), "{}", ran.said());
        let text = fs::read_to_string(scratch.path("repo/nightly.json")).expect("the manifest");
        let mut written: Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(written["published"], "2026-12-27T21:17:00Z");
        written["published"] = built()["published"].clone();
        assert_eq!(written, built());
    }
}

#[test]
fn a_manifest_that_differs_in_anything_is_not_signed() {
    let changes: [(&str, Value); 8] = [
        ("/channel", json!("beta")),
        ("/channel", json!("stable")),
        ("/app", json!("other")),
        ("/serial", json!(202_612_270_004_u64)),
        ("/version", json!("0.37.0-beta.3")),
        ("/commit", json!("f".repeat(40))),
        ("/targets/x86_64-unknown-linux-gnu/sha256", json!("cd".repeat(32))),
        ("/targets/x86_64-pc-windows-msvc/url", json!("https://example.org/app.zip")),
    ];
    for (place, value) in changes {
        let mut manifest = built();
        *manifest.pointer_mut(place).expect("the field") = value;
        checked(&manifest, "ahead", &[]).1.refused("the manifest built is not the one of these packages");
    }
    let mut more = built();
    more["launcher"] = json!({ "version": 2 });
    checked(&more, "ahead", &[]).1.refused("the manifest built is not the one of these packages");
}

#[test]
fn the_signing_job_checks_the_branch_the_version_the_commit_and_the_packages_itself() {
    let refuses = |compare: &str, env: (&str, &str), why: &str| checked(&built(), compare, &[env]).1.refused(why);
    refuses(
        "ahead",
        ("GITHUB_REF", "refs/heads/nightly"),
        "refs/heads/nightly is not the branch nightly-signing",
    );
    refuses("diverged", ("COMMIT", COMMIT), "is not on the branch nightly");
    refuses("behind", ("COMMIT", COMMIT), "is not on the branch nightly");
    refuses("ahead", ("COMMIT", "nightly"), "is no commit's 40 digits");
    for version in [
        "0.37.0",
        "0.37.0-beta.3",
        "0.37.0-nightly.20261227",
        "0.37.0-nightly.20261227.0",
        "0.37.0-nightly.20261227.3\n1",
    ] {
        refuses("ahead", ("VERSION", version), "is no nightly's version");
    }
    refuses("ahead", ("VERSION", "0.37.0-nightly.20261220.3"), "is not of today");
    let mut fewer = packages(VERSION);
    fewer.as_object_mut().expect("the targets").remove("x86_64-pc-windows-msvc");
    let mut lines = packages(VERSION);
    lines["x86_64-pc-windows-msvc"]["sha256"] = json!("ab".repeat(32) + "\n");
    let mut elsewhere = packages(VERSION);
    elsewhere["x86_64-pc-windows-msvc"]["file"] = json!("../other.zip");
    for measured in [fewer, lines, elsewhere, json!({})] {
        refuses("ahead", ("PACKAGES", &measured.to_string()), "the packages measured are not the three");
    }
}

#[test]
fn only_the_key_of_the_builds_nightly_pub_signs_and_it_stays_on_no_disk() {
    let sign = |key: &str| {
        let scratch = Scratch::new();
        scratch.write("repo/nightly.json", "{}");
        scratch.write("repo/nightly.pub", "untrusted comment: a test key\nKEY-A\n");
        let ran = scratch.run(
            &step("Sign it with the nightly key, and check the signature with the build's nightly.pub"),
            &[("KEY", key), ("VERSION", VERSION), ("MINISIGN", "minisign")],
        );
        if let Ok(path) = fs::read_to_string(scratch.path("fake/key-path")) {
            assert!(path.starts_with("/dev/shm/"), "{path}");
            assert!(!Path::new(path.trim()).exists(), "the key file is left");
        }
        ran
    };
    for key in ["KEY-A", "KEY-A\n", "untrusted comment: minisign secret key\nKEY-A\n"] {
        let ran = sign(key);
        assert_eq!((ran.get("manifest"), ran.get("signature")), ("e30=", "S0VZLUEK"));
    }
    sign("").refused("the environment nightly-signing holds no secret NIGHTLY_SIGNING_KEY");
    sign("KEY-B").refused("the secret NIGHTLY_SIGNING_KEY is not the key of deploy/release-keys/nightly.pub");
}

#[test]
fn the_clean_up_removes_old_nightlies_and_nothing_else() {
    let scratch = Scratch::new();
    let release = |tag: &str| json!({ "tagName": tag, "isPrerelease": true, "isDraft": false });
    let mut releases: Vec<Value> = (1..=12).map(|n| release(&format!("0.37.0-nightly.20261227.{n}"))).collect();
    releases.extend(
        [
            "manifest",
            "v0.37.0-beta.2",
            "v0.36.0",
            "v0.37.0-nightly.20200101.1",
            "0.37.0-nightly.20200101",
            "0.37.0-nightly.20200101.1.2",
            "0.37.0-nightly.20200101.1\n",
            "x0.37.0-nightly.20200101.1",
            "0.37.0-beta.20200101.1",
        ]
        .map(release),
    );
    releases.push(json!({ "tagName": "0.36.0-nightly.20200101.1", "isPrerelease": false, "isDraft": false }));
    releases.push(json!({ "tagName": "0.36.0-nightly.20200101.2", "isPrerelease": true, "isDraft": true }));
    releases.push(release("0.36.0-nightly.20261226.1"));
    scratch.write("fake/releases.json", &Value::from(releases).to_string());
    // the one just made stays whatever its place
    let ran = scratch.run(&step("Remove nightlies past the newest 7"), &[("VERSION", "0.37.0-nightly.20261227.2")]);
    assert!(ran.output.status.success(), "{}", ran.said());
    let calls = fs::read_to_string(scratch.path("fake/calls")).expect("the calls");
    let removed: Vec<&str> = calls.lines().filter(|call| call.starts_with("release delete")).collect();
    let expected = [
        "0.37.0-nightly.20261227.5",
        "0.37.0-nightly.20261227.4",
        "0.37.0-nightly.20261227.3",
        "0.37.0-nightly.20261227.1",
        "0.36.0-nightly.20261226.1",
    ];
    // no --cleanup-tag: every tag stays
    assert_eq!(removed, expected.map(|tag| format!("release delete {tag} --yes")));
}

#[test]
fn a_stamped_checkout_builds_that_version_and_is_not_dirty() {
    let scratch = Scratch::new();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/stamp-version.sh");
    fs::create_dir_all(scratch.path("repo/deploy")).expect("a folder");
    fs::copy(script, scratch.path("repo/deploy/stamp-version.sh")).expect("the script");
    let lock =
        |version: &str| format!("[[package]]\nname = \"a\"\nversion = \"{version}\"\n\n[[package]]\nname = \"b\"\nversion = \"0.37.0\"\n");
    scratch.write("repo/Cargo.lock", &lock("0.37.0-beta.2"));
    scratch.commit();
    let stamp = |version: &str| scratch.run(&format!("deploy/stamp-version.sh '{version}'"), &[]);
    stamp("0.37.0-beta.3").refused("0.37.0-beta.3 is no nightly's version");
    let ran = stamp(VERSION);
    assert!(ran.output.status.success(), "{}", ran.said());
    let read = |file: &str| fs::read_to_string(scratch.path(file)).expect("a file");
    assert_eq!(read("repo/Cargo.toml"), manifest(VERSION));
    assert_eq!(read("repo/Cargo.lock"), lock(VERSION));
    assert_eq!(scratch.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_run_says_when_the_workflow_on_nightly_is_another_than_its_own() {
    let scratch = Scratch::new();
    scratch.write("repo/.github/workflows/nightly.yml", "name: Nightly\n");
    scratch.with_key();
    scratch.git(&["update-ref", "refs/remotes/origin/nightly-signing", "HEAD"]);
    let warning = "nightly has another nightly.yml or release.yml than nightly-signing";
    let ran = scratch.plan("");
    assert_eq!(ran.get("build"), "true");
    assert!(!ran.said().contains(warning), "{}", ran.said());
    scratch.write("repo/.github/workflows/nightly.yml", "name: Nightly 2\n");
    scratch.commit();
    let ran = scratch.plan("");
    assert_eq!(ran.get("build"), "true");
    assert!(ran.said().contains(warning), "{}", ran.said());
}

#[test]
fn a_half_upload_or_a_manifest_of_another_key_holds_no_build_back() {
    let scratch = Scratch::new();
    let tip = scratch.with_key();
    scratch.published("0.38.0-nightly.20261226.1", &tip, 202_612_260_001);
    let builds = || {
        let ran = scratch.plan("");
        assert_eq!(ran.get("version"), "0.37.0-nightly.20261227.1");
        assert!(ran.said().contains("no whole nightly signed with today's key"), "{}", ran.said());
    };
    // the signature is another manifest's, or another key's
    scratch.write("fake/last.json.minisig", "KEY-B\n");
    builds();
    scratch.write("fake/last.json.minisig", "KEY-A\n");
    scratch.write("fake/assets", "nightly.json\n");
    builds();
    // the backup key's manifest counts as the nightly key's own
    scratch.published("0.37.0-nightly.20261226.1", &tip, 202_612_260_001);
    scratch.write("fake/last.json.minisig", "KEY-SPARE\n");
    assert_eq!(scratch.plan("").get("build"), "false");
}

/// Runs the publishing step over the build's files with `more` put in after the measuring; the calls of `gh`.
fn publish(more: &[(&str, &str)]) -> (Ran, Vec<String>) {
    let scratch = Scratch::new();
    let sha256 = |name: &str| {
        scratch
            .run(&format!("sha256sum < '{}' | cut -c1-64", scratch.path(name).display()), &[])
            .said()
            .trim()
            .to_owned()
    };
    let mut manifest = built();
    let (mut files, mut web) = (json!({ "nightly.json": "0".repeat(64) }), json!({}));
    for (target, package) in packages(VERSION).as_object().expect("the targets") {
        let name = package["file"].as_str().expect("a file");
        let path = format!("fake/artifacts/package-{target}/{name}");
        scratch.write(&path, target);
        files[name] = json!(sha256(&path));
        manifest["targets"][target]["sha256"] = files[name].clone();
    }
    scratch.write("fake/artifacts/web/web.tar.gz", "web");
    web["web.tar.gz"] = json!(sha256("fake/artifacts/web/web.tar.gz"));
    scratch.write("fake/artifacts/manifest/install.sh", "install");
    files["install.sh"] = json!(sha256("fake/artifacts/manifest/install.sh"));
    for (name, text) in more {
        scratch.write(&format!("fake/artifacts/{name}"), text);
    }
    scratch.write("fake/text", &manifest.to_string());
    let text = scratch.run(&format!("base64 -w0 '{}'", scratch.path("fake/text").display()), &[]).said();
    let env = [
        ("MANIFEST", text.as_str()),
        ("SIGNATURE", "S0VZLUEK"),
        ("FILES", &files.to_string()),
        ("WEB_FILES", &web.to_string()),
        ("REPO_URL", "https://github.com/example/app"),
        ("COMMIT", COMMIT),
        ("VERSION", VERSION),
    ];
    let ran = scratch.run(&step("Publish the nightly as a prerelease, then move the channel to it"), &env);
    let calls = fs::read_to_string(scratch.path("fake/calls")).expect("the calls");
    (ran, calls.lines().filter(|call| call.starts_with("release ")).map(str::to_owned).collect())
}

#[test]
fn the_release_is_whole_before_the_channel_moves_to_it() {
    let (ran, calls) = publish(&[]);
    assert!(ran.output.status.success(), "{}", ran.said());
    assert!(calls[0].starts_with(&format!("release create {VERSION} ")), "{calls:?}");
    assert!(calls[0].contains("--prerelease --latest=false"), "{calls:?}");
    let moved = "release upload manifest signed/nightly.json signed/nightly.json.minisig --clobber";
    assert_eq!(calls[1..], [moved]);
    let text =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.github/workflows/nightly.yml")).expect("nightly.yml");
    assert!(
        text.contains("are of the default branch, not of this build"),
        "the text says what the source archives hold"
    );
}

#[test]
fn a_file_that_is_not_the_one_measured_is_not_published() {
    for file in ["web/web.tar.gz", "manifest/install.sh", "web/more.sh", "package-x/more.exe"] {
        let (ran, calls) = publish(&[(file, "changed")]);
        ran.refused("the files to publish are not the ones measured after the build");
        assert_eq!(calls, Vec::<String>::new(), "{file}");
    }
}

/// `sha256sum` writes such a name in another form, so the comparison alone would not see the file.
#[test]
fn a_file_whose_name_cannot_be_measured_stops_the_measuring_and_the_publishing() {
    for name in ["install.sh\nx", "inst\\all.sh", ".hidden"] {
        let (ran, calls) = publish(&[(&format!("web/{name}"), "more")]);
        if name == ".hidden" {
            assert!(calls.iter().all(|call| !call.contains(name)), "{calls:?}");
        } else {
            ran.refused("has a name that cannot be measured");
            assert_eq!(calls, Vec::<String>::new(), "{name}");
        }

        for step in [
            "Measure every file of the web build",
            "Measure every file, and the package of each target",
        ] {
            let scratch = Scratch::new();
            for package in packages(VERSION).as_object().expect("the targets").values() {
                scratch.write(&format!("repo/dist/{}", package["file"].as_str().expect("a file")), "package");
            }
            let env = [("VERSION", VERSION)];
            assert!(scratch.run(&step_of("release.yml", step), &env).get("files").contains(VERSION));
            scratch.write(&format!("repo/dist/{name}"), "more");
            scratch.run(&step_of("release.yml", step), &env).refused("cannot be measured");
        }
    }
}

#[test]
fn nothing_runs_the_packages_before_they_are_measured() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.github/workflows/release.yml");
    let workflow = fs::read_to_string(path).expect("release.yml");
    for job in ["smoke", "install"] {
        let (_, rest) = workflow.split_once(&format!("\n  {job}:\n")).expect("the job");
        let needs = rest.lines().find(|line| line.starts_with("    needs: ")).expect("its needs");
        assert!(needs.contains("attest, attest-web]"), "{job}: {needs}");
    }
}

#[test]
fn install_sh_fetches_from_the_tag_of_its_own_release() {
    let scratch = Scratch::new();
    let script = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/install.sh")).expect("install.sh");
    scratch.write("bin/curl", "#!/bin/sh\necho \"$*\" >> \"$FAKE/calls\"\nexit 22\n");
    fs::set_permissions(scratch.path("bin/curl"), fs::Permissions::from_mode(0o755)).expect("a program");
    for (version, tag) in [("0.37.0", "v0.37.0"), (VERSION, VERSION)] {
        scratch.write("fake/calls", "");
        scratch.write("repo/install.sh", &script.replace("@VERSION@", version).replace("@TAG@", tag));
        assert!(
            !scratch.run("sh ./install.sh", &[]).output.status.success(),
            "the stand-in for curl fetches nothing"
        );
        let calls = fs::read_to_string(scratch.path("fake/calls")).expect("the calls");
        assert!(
            calls.contains(&format!("https://github.com/romixlab/scopewright/releases/download/{tag}/scopewright-{version}-")),
            "{calls}"
        );
    }
}
