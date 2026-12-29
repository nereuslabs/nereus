//! Git-backed session synchronization command.
//! Copyright (c) 2026 Nereus Labs. Licensed under the MIT License.

use anyhow::{bail, Context, Result};
use nereus_storage::SqliteStorage;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use uuid::Uuid;

/// Resolves the default journal path `~/.nereus/journal` or user-supplied path.
pub fn resolve_journal_path(custom_path: Option<&str>) -> PathBuf {
    if let Some(p) = custom_path {
        crate::db::expand_tilde(p)
    } else if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".nereus").join("journal")
    } else {
        PathBuf::from(".nereus_journal")
    }
}

/// Executes the `nereus sync` command to persist Markdown learning journals to Git.
pub async fn sync_command(
    storage: &Arc<SqliteStorage>,
    custom_path: Option<&str>,
    remote: Option<&str>,
    commit_msg: &str,
    dry_run: bool,
) -> Result<()> {
    let journal_dir = resolve_journal_path(custom_path);
    let sessions = storage.list_sessions().await?;

    println!(
        "🔄 Git Session Sync: Preparing journal at {}",
        journal_dir.display()
    );

    if dry_run {
        println!("🧪 Dry-run mode enabled: No journal files or Git changes will be written.");
        println!(
            "📊 Discovered {} session(s) eligible for synchronization.",
            sessions.len()
        );
        for s in &sessions {
            println!(
                "   - Session {} (skill: {}, updated: {})",
                s.session_id, s.user_skill, s.updated_at
            );
        }
        return Ok(());
    }

    fs::create_dir_all(&journal_dir).with_context(|| {
        format!(
            "Failed to create journal directory: {}",
            journal_dir.display()
        )
    })?;

    let journal_dir = journal_dir.canonicalize().with_context(|| {
        format!(
            "Failed to resolve journal directory: {}",
            journal_dir.display()
        )
    })?;
    let has_repository = discover_journal_repository(&journal_dir)?;

    let mut generated = Vec::with_capacity(sessions.len() + 1);
    for s in &sessions {
        let ctx = s
            .context()
            .with_context(|| format!("Failed to read journal session {}", s.session_id))?;
        let history = storage
            .get_assessment_history(s.session_id)
            .await
            .with_context(|| {
                format!(
                    "Failed to read journal assessment history for {}",
                    s.session_id
                )
            })?;
        let md = crate::export::render_session_markdown(&ctx, &history);
        let filename = format!("session_{}.md", s.session_id);
        write_journal_file(&journal_dir.join(&filename), &md)?;
        generated.push(filename);
    }

    // Write index README.md
    let synced_count = generated.len();
    let index_content = format!(
        "# Nereus Learning Journal\n\nAutomatically synchronized at {}\n\nTotal Sessions: {}\n",
        chrono::Utc::now().to_rfc3339(),
        synced_count
    );
    write_journal_file(&journal_dir.join("README.md"), &index_content)?;
    generated.push("README.md".into());

    // Initialize git repository if not already initialized
    if !has_repository {
        let output = journal_git(&journal_dir)
            .arg("init")
            .output()
            .context("Failed to run Git init for journal")?;
        check_git("init", &output)?;
        if !discover_journal_repository(&journal_dir)? {
            bail!("Git init did not create the journal repository");
        }
    }

    let add = journal_git(&journal_dir)
        .args(["add", "--"])
        .args(&generated)
        .output()
        .context("Failed to run Git add for journal files")?;
    check_git("add", &add)?;

    let diff = journal_git(&journal_dir)
        .args(["diff", "--cached", "--quiet", "--"])
        .args(&generated)
        .output()
        .context("Failed to check staged journal changes")?;
    if diff.status.code() == Some(1) {
        let commit = journal_git(&journal_dir)
            .args(["commit", "--only", "-m", commit_msg, "--"])
            .args(&generated)
            .output()
            .context("Failed to run Git commit for journal files")?;
        check_git("commit", &commit)?;
    } else {
        check_git("diff", &diff)?;
    }

    println!(
        "✅ Synchronized {} session journal(s) locally at {}",
        synced_count,
        journal_dir.display()
    );

    if let Some(remote_url) = remote {
        publish_journal(&journal_dir, remote_url)
            .context("Remote journal publication failed after local synchronization")?;
        println!("🚀 Published the journal to the requested remote's main branch");
    }

    Ok(())
}

fn publish_journal(directory: &Path, destination: &str) -> Result<()> {
    if destination.trim().is_empty()
        || destination.starts_with('-')
        || destination.chars().any(char::is_control)
    {
        bail!("Invalid journal publication destination");
    }

    // A process-local remote keeps the destination independent of origin and its push settings.
    let remote = format!("nereus-journal-{}", Uuid::new_v4());
    let destination_env = "NEREUS_JOURNAL_PUBLICATION_DESTINATION";
    let url_setting = format!("--config-env=remote.{remote}.url={destination_env}");
    let push_url_setting = format!("--config-env=remote.{remote}.pushurl={destination_env}");
    let publication_git = || {
        let mut git = journal_git(directory);
        git.args([&url_setting, &push_url_setting])
            .env(destination_env, destination);
        // Transport traces can expose credentials or write to externally configured sinks.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_TRACE") {
                git.env_remove(&name);
            }
        }
        git.env("GIT_TRACE2", "0")
            .env("GIT_TRACE2_EVENT", "0")
            .env("GIT_TRACE2_PERF", "0")
            .env_remove("GIT_CURL_VERBOSE");
        git
    };

    // Git applies insteadOf to both URLs. The explicit pushurl disables pushInsteadOf.
    let resolved = publication_git()
        .args(["ls-remote", "--get-url", "--", &remote])
        .output()
        .context("Failed to resolve the journal publication destination")?;
    if !resolved.status.success() {
        bail!(
            "Git could not resolve the journal publication destination ({})",
            resolved.status
        );
    }
    let resolved_url = resolved.stdout.strip_suffix(b"\n");
    if resolved_url != Some(destination.as_bytes()) {
        bail!("Git resolved a different journal publication destination");
    }

    let push = publication_git()
        .args([
            "push",
            "--no-follow-tags",
            "--recurse-submodules=no",
            "--",
            &remote,
            "HEAD:refs/heads/main",
        ])
        .output()
        .context("Failed to start Git journal publication")?;
    // A transport can include credentials or destination details in its output.
    if !push.status.success() {
        bail!("Git journal push failed ({})", push.status);
    }
    Ok(())
}

fn write_journal_file(path: &Path, contents: &str) -> Result<()> {
    // Replace the directory entry so a pre-existing link cannot redirect the write.
    let temp = path.with_file_name(format!(".nereus-journal-{}.tmp", Uuid::new_v4()));
    let explain = || format!("Failed to write journal file: {}", path.display());
    let mut file = fs::File::create_new(&temp).with_context(explain)?;
    let result = (|| -> std::io::Result<()> {
        match path.symlink_metadata() {
            Ok(metadata) if metadata.is_file() => file.set_permissions(metadata.permissions())?,
            Ok(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "journal output path is not a regular file",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        file.write_all(contents.as_bytes())?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.with_context(explain)
}

fn journal_git(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(directory)
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES");
    command
}

fn check_git(operation: &str, output: &Output) -> Result<()> {
    if !output.status.success() {
        bail!(
            "Git {operation} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim_end()
        );
    }
    Ok(())
}

fn discover_journal_repository(directory: &Path) -> Result<bool> {
    let marker = directory.join(".git");
    let has_marker = match marker.symlink_metadata() {
        Ok(metadata) if metadata.is_file() || metadata.is_dir() => true,
        Ok(_) => bail!("Invalid Git repository marker at {}", marker.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            return Err(error).context("Failed to inspect the journal's Git repository marker")
        }
    };
    let result = journal_git(directory)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .context("Failed to discover the Git repository for the journal")?;
    if !has_marker
        && String::from_utf8_lossy(&result.stderr).starts_with("fatal: not a git repository")
    {
        return Ok(false);
    }
    check_git("repository discovery", &result)?;

    let root_line =
        std::str::from_utf8(&result.stdout).context("Git journal repository path is not UTF-8")?;
    let root = root_line
        .strip_suffix("\r\n")
        .or_else(|| root_line.strip_suffix('\n'))
        .context("Git journal repository root is missing")?;
    let root = Path::new(root)
        .canonicalize()
        .context("Failed to resolve Git repository root")?;
    if root == directory {
        return Ok(true);
    }
    if !has_marker && directory.starts_with(&root) {
        return Ok(false);
    }
    bail!(
        "Git repository root {} does not match journal directory {}",
        root.display(),
        directory.display()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use nereus_core::models::UserProfile;
    use nereus_core::state::StateMachineContext;
    use uuid::Uuid;

    #[tokio::test]
    async fn test_sync_command_dry_run() {
        let storage = Arc::new(SqliteStorage::in_memory().unwrap());
        let session_id = Uuid::new_v4();
        let mut ctx = StateMachineContext::new(UserProfile::default(), false);
        ctx.session_id = session_id;
        storage.save_session_atomic(&ctx, None).await.unwrap();

        let temp_dir = std::env::temp_dir().join(format!("nereus-test-sync-{}", Uuid::new_v4()));
        let journal_path = temp_dir.to_str().unwrap();

        let dry_res = sync_command(&storage, Some(journal_path), None, "test", true).await;
        assert!(dry_res.is_ok());
        assert!(!temp_dir.exists());
    }
}
