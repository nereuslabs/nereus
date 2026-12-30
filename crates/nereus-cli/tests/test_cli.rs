//! End-to-end integration tests for Nereus CLI session resume and explorer commands.
//! Copyright (c) 2026 Nereus Labs. Licensed under the MIT License.

use clap::Parser;
use nereus_cli::{run, Cli};
use nereus_core::models::UserProfile;
use nereus_core::state::StateMachineContext;
use nereus_storage::{AssessmentRecord, SqliteStorage};
use std::process::Command;
use uuid::Uuid;

fn temp_db_path() -> String {
    let filename = format!("nereus_test_cli_{}.db", Uuid::new_v4());
    std::env::temp_dir()
        .join(filename)
        .to_string_lossy()
        .to_string()
}

fn cleanup_db(path: &str) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(format!("{path}-wal"));
    let _ = std::fs::remove_file(format!("{path}-shm"));
}

#[tokio::test]
async fn search_matches_literal_punctuation_in_assessment_history() {
    let db = temp_db_path();
    let storage = SqliteStorage::new(&db).unwrap();
    let context = StateMachineContext::new(UserProfile::default(), false);
    storage.save_session_atomic(&context, None).await.unwrap();

    for (topic, feedback) in [
        ("percent-topic", "Reached the limit of 50%."),
        ("underscore_topic", "Practiced identifier naming."),
        ("backslash-topic", r"Used a path with a \ separator."),
        ("ordinary-topic", "Practiced borrowing."),
    ] {
        let assessment =
            AssessmentRecord::new(context.session_id, topic, 80.0, "pass", 1, feedback);
        storage.record_assessment(&assessment).await.unwrap();
    }
    drop(storage);

    for (query, expected_topic) in [
        ("%", Some("percent-topic")),
        ("_", Some("underscore_topic")),
        (r"\", Some("backslash-topic")),
        (r"%_\", None),
        ("limit", Some("percent-topic")),
        ("orrow", Some("ordinary-topic")),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_nereus"))
            .args(["--db", &db, "search", query])
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result);
        let stdout = String::from_utf8(result.stdout).unwrap();
        if let Some(topic) = expected_topic {
            assert!(
                stdout.contains("Found 1 matching assessment(s)") && stdout.contains(topic),
                "{query:?}: {stdout}"
            );
        } else {
            assert!(
                stdout.contains("No assessments found"),
                "{query:?}: {stdout}"
            );
        }
    }
    cleanup_db(&db);
}

#[tokio::test]
async fn test_cli_new_session_and_demo_execution() {
    let db = temp_db_path();
    let cli = Cli::parse_from([
        "nereus",
        "--skill",
        "Rust",
        "--offline",
        "--demo",
        "--db",
        &db,
    ]);

    let res = run(cli).await;
    assert!(res.is_ok(), "CLI run failed: {:?}", res);

    // Verify session was persisted to SQLite
    let storage = SqliteStorage::new(&db).unwrap();
    let sessions = storage.list_sessions().await.unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].user_skill, "Rust");

    // Verify assessment history was logged during demo
    let history = storage
        .get_assessment_history(sessions[0].session_id)
        .await
        .unwrap();
    assert!(!history.is_empty());
    assert_eq!(history[0].topic_id, "topic-1");
    assert_eq!(history[0].verdict, "retry");

    cleanup_db(&db);
}

#[tokio::test]
async fn test_cli_sessions_list_command() {
    let db = temp_db_path();

    // 1. Initial list on empty database
    let list_cli = Cli::parse_from(["nereus", "--db", &db, "sessions", "list"]);
    assert!(run(list_cli).await.is_ok());

    // 2. Populate with two sessions
    let run1 = Cli::parse_from(["nereus", "--skill", "Go", "--offline", "--db", &db]);
    run(run1).await.unwrap();

    let run2 = Cli::parse_from(["nereus", "--skill", "Rust", "--offline", "--db", &db]);
    run(run2).await.unwrap();

    // 3. List command with records
    let list_cli2 = Cli::parse_from(["nereus", "sessions", "list", "--db", &db]);
    assert!(run(list_cli2).await.is_ok());

    let storage = SqliteStorage::new(&db).unwrap();
    let sessions = storage.list_sessions().await.unwrap();
    assert_eq!(sessions.len(), 2);

    cleanup_db(&db);
}

#[tokio::test]
async fn test_cli_sessions_history_and_delete() {
    let db = temp_db_path();

    // Seed session with demo assessments
    let run_cli = Cli::parse_from([
        "nereus",
        "--skill",
        "Rust",
        "--offline",
        "--demo",
        "--db",
        &db,
    ]);
    run(run_cli).await.unwrap();

    let storage = SqliteStorage::new(&db).unwrap();
    let sessions = storage.list_sessions().await.unwrap();
    let sid = sessions[0].session_id;

    // History command
    let hist_cli = Cli::parse_from([
        "nereus",
        "sessions",
        "history",
        &sid.to_string(),
        "--db",
        &db,
    ]);
    assert!(run(hist_cli).await.is_ok());

    // History for non-existent session
    let random_id = Uuid::new_v4().to_string();
    let hist_missing = Cli::parse_from(["nereus", "sessions", "history", &random_id, "--db", &db]);
    assert!(run(hist_missing).await.is_ok());

    // Delete session
    let del_cli = Cli::parse_from([
        "nereus",
        "sessions",
        "delete",
        &sid.to_string(),
        "--db",
        &db,
    ]);
    assert!(run(del_cli).await.is_ok());

    // Verify session and history are gone
    let sessions_after = storage.list_sessions().await.unwrap();
    assert!(sessions_after.is_empty());
    let history_after = storage.get_assessment_history(sid).await.unwrap();
    assert!(history_after.is_empty());

    // Delete non-existent session
    let del_again = Cli::parse_from([
        "nereus",
        "sessions",
        "delete",
        &sid.to_string(),
        "--db",
        &db,
    ]);
    assert!(run(del_again).await.is_ok());

    cleanup_db(&db);
}

#[tokio::test]
async fn test_cli_resume_most_recent_session() {
    let db = temp_db_path();

    // Session 1: Skill Python
    let run1 = Cli::parse_from(["nereus", "--skill", "Python", "--offline", "--db", &db]);
    run(run1).await.unwrap();

    // Small delay to ensure timestamp differs
    tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

    // Session 2: Skill Rust
    let run2 = Cli::parse_from(["nereus", "--skill", "Rust", "--offline", "--db", &db]);
    run(run2).await.unwrap();

    // Resume most recent (should be Rust session)
    let resume_cli = Cli::parse_from(["nereus", "--resume", "--offline", "--demo", "--db", &db]);
    let res = run(resume_cli).await;
    assert!(res.is_ok(), "Resume failed: {:?}", res);

    cleanup_db(&db);
}

#[tokio::test]
async fn test_cli_resume_specific_session_id() {
    let db = temp_db_path();

    // Session 1: Skill Go
    let run1 = Cli::parse_from(["nereus", "--skill", "Go", "--offline", "--db", &db]);
    run(run1).await.unwrap();

    let storage = SqliteStorage::new(&db).unwrap();
    let sessions = storage.list_sessions().await.unwrap();
    let session_1_id = sessions[0].session_id;

    // Session 2: Skill Rust
    let run2 = Cli::parse_from(["nereus", "--skill", "Rust", "--offline", "--db", &db]);
    run(run2).await.unwrap();

    // Explicitly resume Session 1 by UUID
    let resume_cli = Cli::parse_from([
        "nereus",
        "--session-id",
        &session_1_id.to_string(),
        "--offline",
        "--demo",
        "--db",
        &db,
    ]);
    let res = run(resume_cli).await;
    assert!(res.is_ok(), "Resume by session-id failed: {:?}", res);

    cleanup_db(&db);
}

#[tokio::test]
async fn test_cli_resume_errors() {
    let db = temp_db_path();

    // 1. Resume on empty database returns error
    let resume_empty = Cli::parse_from(["nereus", "--resume", "--offline", "--db", &db]);
    let res1 = run(resume_empty).await;
    assert!(res1.is_err());
    assert!(res1
        .unwrap_err()
        .to_string()
        .contains("No saved sessions found"));

    // 2. Specific session ID not found
    let random_id = Uuid::new_v4().to_string();
    let resume_missing = Cli::parse_from([
        "nereus",
        "--session-id",
        &random_id,
        "--offline",
        "--db",
        &db,
    ]);
    let res2 = run(resume_missing).await;
    assert!(res2.is_err());
    assert!(res2
        .unwrap_err()
        .to_string()
        .contains("not found in database"));

    cleanup_db(&db);
}

#[tokio::test]
async fn test_cli_hot_switch_providers_integration() {
    use nereus_cli::{switch_llm_provider, switch_sandbox_runner};
    use nereus_llm::StubLLMClient;
    use nereus_plugin::ModuleRegistry;
    use nereus_sandbox::MockSandboxRunner;
    use std::sync::Arc;

    let db = temp_db_path();
    let storage = Arc::new(SqliteStorage::new(&db).unwrap());
    let registry = ModuleRegistry::new(
        Arc::new(StubLLMClient::new()),
        Arc::new(MockSandboxRunner::new(false)),
        storage,
    );

    // 1. Hot-switch LLM provider
    let switched = switch_llm_provider(&registry, "stub").await.unwrap();
    assert_eq!(switched, "stub");

    let switched = switch_llm_provider(&registry, "openrouter").await.unwrap();
    assert_eq!(switched, "openrouter");

    let switched = switch_llm_provider(&registry, "anthropic").await.unwrap();
    assert_eq!(switched, "anthropic");

    let switched = switch_llm_provider(&registry, "ollama").await.unwrap();
    assert_eq!(switched, "ollama");

    // 2. Hot-switch Sandbox runner
    let s_switched = switch_sandbox_runner(&registry, "mock").await.unwrap();
    assert_eq!(s_switched, "mock");

    let s_switched = switch_sandbox_runner(&registry, "host").await.unwrap();
    assert_eq!(s_switched, "host");

    let s_switched = switch_sandbox_runner(&registry, "wasmtime").await.unwrap();
    assert_eq!(s_switched, "wasmtime");

    cleanup_db(&db);
}

#[tokio::test]
async fn test_cli_bench_subcommand_e2e() {
    let cli = Cli::parse_from(["nereus", "bench", "--offline", "--format", "json"]);
    let res = run(cli).await;
    assert!(res.is_ok(), "Benchmark command failed: {:?}", res);
}

#[tokio::test]
async fn test_cli_sessions_export_e2e() {
    let db = temp_db_path();

    // 1. Run a session to persist context and assessments
    let init_cli = Cli::parse_from([
        "nereus",
        "--skill",
        "Rust Concurrency",
        "--offline",
        "--demo",
        "--db",
        &db,
    ]);
    run(init_cli).await.unwrap();

    let storage = SqliteStorage::new(&db).unwrap();
    let sessions = storage.list_sessions().await.unwrap();
    assert_eq!(sessions.len(), 1);
    let session_id = sessions[0].session_id;

    // 2. Export Markdown to file
    let md_path = std::env::temp_dir()
        .join(format!("test_export_{}.md", session_id))
        .to_string_lossy()
        .to_string();
    let export_md = Cli::parse_from([
        "nereus",
        "--db",
        &db,
        "sessions",
        "export",
        &session_id.to_string(),
        "--format",
        "markdown",
        "--output",
        &md_path,
    ]);
    let res_md = run(export_md).await;
    assert!(res_md.is_ok());
    assert!(std::path::Path::new(&md_path).exists());
    let md_content = std::fs::read_to_string(&md_path).unwrap();
    assert!(md_content.contains("# 🌊 Nereus Learning Session Report"));
    assert!(md_content.contains("Rust Concurrency"));
    let _ = std::fs::remove_file(&md_path);

    // 3. Export Asciinema Cast to stdout
    let export_cast = Cli::parse_from([
        "nereus",
        "--db",
        &db,
        "sessions",
        "export",
        &session_id.to_string(),
        "--format",
        "cast",
    ]);
    let res_cast = run(export_cast).await;
    assert!(res_cast.is_ok());

    // 4. Export SVG
    let svg_path = std::env::temp_dir()
        .join(format!("test_export_{}.svg", session_id))
        .to_string_lossy()
        .to_string();
    let export_svg = Cli::parse_from([
        "nereus",
        "--db",
        &db,
        "sessions",
        "export",
        &session_id.to_string(),
        "--format",
        "svg",
        "--output",
        &svg_path,
    ]);
    let res_svg = run(export_svg).await;
    assert!(res_svg.is_ok());
    assert!(std::path::Path::new(&svg_path).exists());
    let svg_content = std::fs::read_to_string(&svg_path).unwrap();
    assert!(svg_content.contains("<svg"));
    assert!(svg_content.contains("</svg>"));
    let _ = std::fs::remove_file(&svg_path);

    cleanup_db(&db);
}

#[tokio::test]
async fn search_prints_a_single_line_unicode_snippet() {
    use nereus_core::{models::UserProfile, state::StateMachineContext};
    use nereus_storage::AssessmentRecord;

    let db = temp_db_path();
    let storage = SqliteStorage::new(std::path::Path::new(&db)).unwrap();
    let ctx = StateMachineContext::new(UserProfile::default(), false);
    storage.save_session_atomic(&ctx, None).await.unwrap();
    // Byte 57 is inside the emoji, where the old byte slice panicked.
    let feedback = format!("borrow\n {}🦀 ownership rules", "a".repeat(48));
    let record = AssessmentRecord::new(ctx.session_id, "rust", 90.0, "pass", 1, &feedback);
    storage.record_assessment(&record).await.unwrap();
    drop(storage);

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_nereus"))
        .args(["--offline", "--db", &db, "search", "borrow"])
        .output()
        .unwrap();
    cleanup_db(&db);
    assert!(
        output.status.success(),
        "{:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains(&format!("borrow {}🦀...", "a".repeat(48))),
        "{stdout}"
    );
}

#[tokio::test]
async fn session_exports_and_local_journal_handle_unicode_text() {
    use nereus_core::{models::UserProfile, state::StateMachineContext};
    use nereus_storage::AssessmentRecord;
    use std::process::Command;

    let db = temp_db_path();
    let journal = std::env::temp_dir().join(format!("nereus_journal_{}", Uuid::new_v4()));
    let storage = SqliteStorage::new(&db).unwrap();
    let profile = UserProfile {
        skill: "Rust & WebAssembly".into(),
        goal: format!("Read Vec<T> & {}", "界".repeat(70)),
        ..UserProfile::default()
    };
    let ctx = StateMachineContext::new(profile, false);
    storage.save_session_atomic(&ctx, None).await.unwrap();

    let short = "界".repeat(24);
    let prefix = format!("borrow | {}🦀", "a".repeat(51));
    let spaced_ascii = format!("a{}b", " ".repeat(63));
    for (topic, feedback) in [
        ("short", short.as_str()),
        ("long", &format!("{prefix}\n  ownership rules")),
        ("ascii", &spaced_ascii),
        ("table", "first line\nlast | cell"),
    ] {
        let record = AssessmentRecord::new(ctx.session_id, topic, 90.0, "pass", 1, feedback);
        storage.record_assessment(&record).await.unwrap();
    }
    drop(storage);

    let export = |format| {
        Command::new(env!("CARGO_BIN_EXE_nereus"))
            .args([
                "--offline",
                "--db",
                &db,
                "sessions",
                "export",
                &ctx.session_id.to_string(),
                "--format",
                format,
            ])
            .output()
            .unwrap()
    };
    let output = export("markdown");
    let svg = export("svg");
    let sync = Command::new(env!("CARGO_BIN_EXE_nereus"))
        .args(["--offline", "--db", &db, "sync", "--path"])
        .arg(&journal)
        .env("GIT_AUTHOR_NAME", "Nereus Test")
        .env("GIT_AUTHOR_EMAIL", "nereus@example.invalid")
        .env("GIT_COMMITTER_NAME", "Nereus Test")
        .env("GIT_COMMITTER_EMAIL", "nereus@example.invalid")
        .output()
        .unwrap();
    let saved = std::fs::read_to_string(journal.join(format!("session_{}.md", ctx.session_id)));
    let _ = std::fs::remove_dir_all(&journal);
    cleanup_db(&db);

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        sync.status.success(),
        "{}",
        String::from_utf8_lossy(&sync.stderr)
    );
    assert!(
        svg.status.success(),
        "{}",
        String::from_utf8_lossy(&svg.stderr)
    );
    let markdown = String::from_utf8(output.stdout).unwrap();
    assert!(markdown.contains(&format!("| {short} |")));
    assert!(markdown.contains(&format!("| {}... |", prefix.replace('|', "\\|"))));
    assert!(markdown.contains(&format!("| a{}... |", " ".repeat(60))));
    assert!(markdown.contains("| first line last \\| cell |"));
    assert!(!markdown.contains("ownership rules"));
    assert_eq!(saved.unwrap().trim_end(), markdown.trim_end());
    let svg = String::from_utf8(svg.stdout).unwrap();
    assert!(svg.contains(">Rust &amp; WebAssembly</tspan>"));
    assert!(svg.contains(&format!(
        "Goal: Read Vec&lt;T&gt; &amp; {}...",
        "界".repeat(47)
    )));
}
