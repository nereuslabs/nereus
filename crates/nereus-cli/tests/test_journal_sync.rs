//! Offline tests of the Git learning journal through the real CLI binary.

use std::fs;
use std::path::PathBuf;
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
