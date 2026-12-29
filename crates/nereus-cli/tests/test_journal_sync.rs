//! Offline tests of the Git learning journal through the real CLI binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use uuid::Uuid;

struct JournalFixture {
    root: PathBuf,
    journal: PathBuf,
    db: PathBuf,
}

impl JournalFixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("nereus-journal-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let fixture = Self {
            journal: root.join("journal"),
            db: root.join("session.db"),
            root,
        };
        let mut cli = fixture.command(env!("CARGO_BIN_EXE_nereus"));
        fixture.run(cli.arg("--offline").arg("--db").arg(&fixture.db));
        fixture
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        command
            .current_dir(&self.root)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.root.join("unused.gitconfig"))
            .env("GIT_CONFIG_COUNT", "3")
            .env("GIT_CONFIG_KEY_0", "init.templateDir")
            .env("GIT_CONFIG_VALUE_0", "")
            .env("GIT_CONFIG_KEY_1", "user.name")
            .env("GIT_CONFIG_VALUE_1", "Nereus Test")
            .env("GIT_CONFIG_KEY_2", "user.email")
            .env("GIT_CONFIG_VALUE_2", "test@example.invalid");
        command
    }

    fn run(&self, command: &mut Command) -> String {
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        self.run(self.command("git").current_dir(&self.journal).args(args))
    }

    fn sync_command(&self, options: &[&str]) -> Command {
        let mut command = self.command(env!("CARGO_BIN_EXE_nereus"));
        command
            .arg("--offline")
            .arg("--db")
            .arg(&self.db)
            .args(["sync", "--path"])
            .arg(&self.journal)
            .args(options);
        command
    }

    fn sync(&self, options: &[&str]) -> Output {
        self.sync_command(options).output().unwrap()
    }

    fn init_publisher(&self) {
        self.run(
            self.command("git")
                .args(["init", "--quiet", "--initial-branch=master", "--"])
                .arg(&self.journal),
        );
    }

    fn init_receiver(&self, name: &str) -> PathBuf {
        let receiver = self.root.join(name);
        self.run(
            self.command("git")
                .args(["init", "--bare", "--quiet", "--"])
                .arg(&receiver),
        );
        receiver
    }

    fn receiver_refs(&self, receiver: &Path) -> String {
        self.run(
            self.command("git")
                .arg("--git-dir")
                .arg(receiver)
                .args(["for-each-ref", "--format=%(refname) %(objectname)"]),
        )
    }

    fn publish(&self, receiver: &Path) -> Output {
        self.sync(&["--remote", receiver.to_str().unwrap()])
    }
}

impl Drop for JournalFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn sync_commits_only_generated_paths_and_preserves_other_changes() {
    let fixture = JournalFixture::new();
    fs::create_dir(&fixture.journal).unwrap();
    fixture.git(&["init", "--quiet"]);
    fs::write(fixture.journal.join("existing"), "original").unwrap();
    fixture.git(&["add", "--", "existing"]);
    fixture.git(&["commit", "-m", "Initial snapshot"]);

    fs::write(fixture.journal.join("existing"), "unstaged value").unwrap();
    fs::write(fixture.journal.join("staged"), "staged value").unwrap();
    fixture.git(&["add", "--", "staged"]);
    fs::write(fixture.journal.join("staged"), "working value").unwrap();
    fs::write(fixture.journal.join("untracked"), "untracked value").unwrap();

    let output = fixture.sync(&[]);
    assert!(output.status.success(), "{output:?}");
    let changed = fixture.git(&["diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD"]);
    let paths: Vec<_> = changed.lines().collect();
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert_eq!(paths[0], "README.md");
    assert!(paths[1].starts_with("session_") && paths[1].ends_with(".md"));
    assert_eq!(fixture.git(&["show", ":staged"]), "staged value");
    assert_eq!(fixture.git(&["show", "HEAD:existing"]), "original");
    assert_eq!(
        fixture.git(&["status", "--short"]),
        " M existing\nAM staged\n?? untracked\n"
    );
    for (path, expected) in [
        ("staged", "working value"),
        ("existing", "unstaged value"),
        ("untracked", "untracked value"),
    ] {
        assert_eq!(
            fs::read_to_string(fixture.journal.join(path)).unwrap(),
            expected
        );
    }
}

#[test]
fn sync_dry_run_skips_journal_writes_and_real_run_reports_index_collision() {
    let fixture = JournalFixture::new();
    let dry = fixture.sync(&["--dry-run"]);
    assert!(dry.status.success(), "{dry:?}");
    assert!(!fixture.journal.exists());

    fs::create_dir_all(fixture.journal.join("README.md")).unwrap();
    let real = fixture.sync(&[]);
    assert!(!real.status.success(), "{real:?}");
    let stderr = String::from_utf8(real.stderr).unwrap();
    assert!(stderr.contains("Failed to write journal file") && stderr.contains("README.md"));
    assert!(!String::from_utf8(real.stdout)
        .unwrap()
        .contains("Synchronized"));
    assert!(!fixture.journal.join(".git").exists());
}

#[test]
fn sync_initializes_its_own_repository_and_preserves_parent_index() {
    let fixture = JournalFixture::new();
    fixture.run(fixture.command("git").args(["init", "--quiet"]));
    fs::write(fixture.root.join("parent-staged"), "parent value").unwrap();
    fixture.run(fixture.command("git").args(["add", "--", "parent-staged"]));
    let parent_index = fixture.run(fixture.command("git").args(["ls-files", "--stage"]));
    let output = fixture
        .sync_command(&[])
        .env("GIT_DIR", fixture.root.join(".git"))
        .env("GIT_WORK_TREE", &fixture.root)
        .env("GIT_INDEX_FILE", fixture.root.join(".git/index"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fixture.run(fixture.command("git").args(["ls-files", "--stage"])),
        parent_index
    );
    assert!(!fixture
        .command("git")
        .args(["rev-parse", "--verify", "HEAD"])
        .output()
        .unwrap()
        .status
        .success());
    let files = fixture.git(&["ls-tree", "--name-only", "HEAD"]);
    assert!(files.lines().any(|line| line == "README.md"));
    assert!(!files.contains("parent-staged"));
}

#[test]
fn sync_reports_git_add_and_commit_failures() {
    let fixture = JournalFixture::new();
    fs::create_dir(&fixture.journal).unwrap();
    fixture.git(&["init", "--quiet"]);
    fs::write(fixture.journal.join(".git/index.lock"), "locked").unwrap();
    let add = fixture.sync(&[]);
    assert!(!add.status.success(), "{add:?}");
    assert!(String::from_utf8(add.stderr)
        .unwrap()
        .contains("Git add failed"));
    assert!(!String::from_utf8(add.stdout)
        .unwrap()
        .contains("Synchronized"));

    fs::remove_file(fixture.journal.join(".git/index.lock")).unwrap();
    fixture.git(&["config", "commit.gpgSign", "true"]);
    fixture.git(&[
        "config",
        "gpg.program",
        "nereus-nonexistent-signing-program",
    ]);
    let commit = fixture.sync(&[]);
    assert!(!commit.status.success(), "{commit:?}");
    assert!(String::from_utf8(commit.stderr)
        .unwrap()
        .contains("Git commit failed"));
    assert!(!String::from_utf8(commit.stdout)
        .unwrap()
        .contains("Synchronized"));
}

#[test]
fn sync_publishes_master_to_explicit_main_without_changing_local_git_settings() {
    let fixture = JournalFixture::new();
    fixture.init_publisher();
    let origin = fixture.init_receiver("original origin.git");
    let destination = fixture.init_receiver("explicit receiver.git");
    fixture.git(&["remote", "add", "origin", origin.to_str().unwrap()]);
    fixture.git(&["config", "push.followTags", "true"]);
    fixture.git(&[
        "config",
        &format!("url.{}.pushInsteadOf", origin.display()),
        destination.to_str().unwrap(),
    ]);

    let local = fixture.sync(&[]);
    assert!(local.status.success(), "{local:?}");
    assert!(fixture.receiver_refs(&origin).is_empty());
    fixture.git(&["tag", "-a", "local-tag", "-m", "Keep this tag local"]);
    let config_path = fixture.journal.join(".git/config");
    let config_before = fs::read(&config_path).unwrap();

    let dry_run = fixture.sync(&["--dry-run", "--remote", destination.to_str().unwrap()]);
    assert!(dry_run.status.success(), "{dry_run:?}");
    assert!(fixture.receiver_refs(&destination).is_empty());

    let output = fixture.publish(&destination);
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .contains("Published the journal"));
    assert_eq!(fixture.git(&["branch", "--show-current"]), "master\n");
    assert_eq!(
        fixture.receiver_refs(&destination),
        format!("refs/heads/main {}", fixture.git(&["rev-parse", "HEAD"]))
    );
    assert!(fixture.receiver_refs(&origin).is_empty());
    assert_eq!(fs::read(config_path).unwrap(), config_before);
    assert!(fixture.git(&["for-each-ref", "refs/remotes"]).is_empty());
}

#[test]
fn sync_reports_missing_or_rejecting_publication_and_retains_local_commits() {
    let fixture = JournalFixture::new();
    fixture.init_publisher();
    let receiver = fixture.init_receiver("receiver.git");
    let missing = fixture.root.join("private-destination-marker.git");
    let missing_output = fixture.publish(&missing);
    assert_publication_failure(&missing_output, "Git journal push failed");
    assert!(!String::from_utf8_lossy(&missing_output.stdout).contains("private-destination-marker"));
    assert!(!String::from_utf8_lossy(&missing_output.stderr).contains("private-destination-marker"));
    assert!(fixture
        .git(&["show", "HEAD:README.md"])
        .contains("Total Sessions: 1"));
    let initial = fixture.publish(&receiver);
    assert!(initial.status.success(), "{initial:?}");
    let published_refs = fixture.receiver_refs(&receiver);

    let unrelated = JournalFixture::new();
    unrelated.init_publisher();
    let rejected = unrelated.publish(&receiver);
    assert_publication_failure(&rejected, "Git journal push failed");
    assert_eq!(fixture.receiver_refs(&receiver), published_refs);
    assert!(unrelated
        .git(&["show", "HEAD:README.md"])
        .contains("Total Sessions: 1"));
    assert!(!published_refs.contains(unrelated.git(&["rev-parse", "HEAD"]).trim_end()));
}

#[test]
fn sync_refuses_rewritten_or_invalid_publication_destinations() {
    let fixture = JournalFixture::new();
    fixture.init_publisher();
    let destination = fixture.init_receiver("requested.git");
    let rewrite = fixture.init_receiver("rewritten.git");
    fixture.git(&[
        "config",
        &format!("url.{}.insteadOf", rewrite.display()),
        destination.to_str().unwrap(),
    ]);

    let output = fixture.publish(&destination);
    assert_publication_failure(
        &output,
        "Git resolved a different journal publication destination",
    );
    assert!(fixture.receiver_refs(&rewrite).is_empty());
    assert!(fixture.receiver_refs(&destination).is_empty());

    for invalid in [
        "--remote=",
        "--remote=-option",
        "--remote=contains\nnewline",
    ] {
        let output = fixture.sync(&[invalid]);
        assert_publication_failure(&output, "Invalid journal publication destination");
    }
}

#[test]
fn sync_keeps_publication_destination_out_of_git_traces() {
    let fixture = JournalFixture::new();
    fixture.init_publisher();
    let marker = "synthetic-credential-marker";
    let receiver = fixture.init_receiver(&format!("{marker}.git"));
    let inherited_trace = fixture.root.join("inherited-event.trace");
    let configured_trace = fixture.root.join("configured-event.trace");
    fixture.run(fixture.command("git").args([
        "config",
        "--global",
        "trace2.eventTarget",
        configured_trace.to_str().unwrap(),
    ]));

    let options = ["--remote", receiver.to_str().unwrap()];
    let inherited = fixture
        .sync_command(&options)
        .env("GIT_TRACE2_EVENT", &inherited_trace)
        .output()
        .unwrap();
    assert!(inherited.status.success(), "{inherited:?}");
    let configured = fixture.sync(&options);
    assert!(configured.status.success(), "{configured:?}");

    for path in [&inherited_trace, &configured_trace] {
        let trace = fs::read_to_string(path).unwrap();
        assert!(
            trace.contains("rev-parse"),
            "Local Git tracing should remain active"
        );
        assert!(
            !trace.contains(marker),
            "Publication destination leaked into Git trace"
        );
        assert!(
            !trace.contains("ls-remote"),
            "Publication tracing should be disabled"
        );
    }
    // Inspect the receiver after reading the traces; its Git invocation includes the marker path.
    assert_eq!(
        fixture.receiver_refs(&receiver),
        format!("refs/heads/main {}", fixture.git(&["rev-parse", "HEAD"]))
    );
}

fn assert_publication_failure(output: &Output, cause: &str) {
    assert!(!output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("locally"), "{output:?}");
    assert!(!stdout.contains("Published the journal"), "{output:?}");
    assert!(
        stderr.contains("Remote journal publication failed after local synchronization"),
        "{output:?}"
    );
    assert!(stderr.contains(cause), "{output:?}");
}
