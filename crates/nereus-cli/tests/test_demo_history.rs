//! Binary integration tests for the SQLite checkpoints written by the offline demo.
//! Copyright (c) 2026 Nereus Labs. Licensed under the MIT License.

use nereus_core::models::{RoadmapTopic, UserProfile};
use nereus_core::state::{LearningState, StateMachineContext};
use nereus_core::traits::StorageBackend;
use nereus_storage::SqliteStorage;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

struct DemoDatabase(PathBuf);

impl DemoDatabase {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("nereus_demo_{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> PathBuf {
        self.0.join("sessions.db")
    }
}

impl Drop for DemoDatabase {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_demo(db: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_nereus"))
        .args(["--offline", "--demo", "--db"])
        .arg(db)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "Demo failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[tokio::test]
async fn default_demo_records_both_retries_with_the_tutoring_guidance() {
    let db = DemoDatabase::new();
    let path = db.path();
    let stdout = run_demo(&path, &[]);
    assert!(stdout.contains("New State: Tutoring"));

    let storage = SqliteStorage::new(&path).unwrap();
    let sessions = storage.list_sessions().await.unwrap();
    assert_eq!(sessions.len(), 1);
    let ctx = sessions[0].context().unwrap();
    assert_eq!(ctx.current_topic_index, 0);
    let LearningState::Tutoring {
        topic,
        material,
        retry_count,
        ..
    } = ctx.state
    else {
        panic!("Expected the demo to checkpoint Tutoring after the retry");
    };
    assert_eq!(topic.id, "topic-1");
    assert_eq!(retry_count, 1);

    let history = storage
        .get_assessment_history(ctx.session_id)
        .await
        .unwrap();
    assert_eq!(history.len(), 2);
    assert_ne!(history[0].id, history[1].id);
    for record in history {
        assert_eq!(record.topic_id, topic.id);
        assert_eq!(record.score, 55.0);
        assert_eq!(record.verdict, "retry");
        assert_eq!(record.attempts, 1);
        assert!(!record.feedback.is_empty());
        assert!(material.ends_with(&format!("Socratic Hint: {}", record.feedback)));
    }
}

#[tokio::test]
async fn resumed_final_examination_records_one_pass_and_completes_the_same_session() {
    let db = DemoDatabase::new();
    let path = db.path();
    let storage = SqliteStorage::new(&path).unwrap();
    let mut ctx = StateMachineContext::new(UserProfile::default(), false);
    let topic = RoadmapTopic {
        id: "final-topic".into(),
        title: "Final topic".into(),
        description: "Exercise the last roadmap transition".into(),
        difficulty: 0.7,
        prerequisites: vec![],
        estimated_hours: 1.0,
    };
    ctx.roadmap.topics.push(topic.clone());
    ctx.state = LearningState::Examining {
        topic,
        task: "Submit the final solution".into(),
        submission: Some("fn pass() {}".into()),
        assessment: None,
    };
    storage.save_session(&ctx).await.unwrap();

    let session_id = ctx.session_id.to_string();
    let stdout = run_demo(&path, &["--session-id", &session_id]);
    assert!(stdout.contains("New State: Completed"));

    let sessions = storage.list_sessions().await.unwrap();
    assert_eq!(sessions.len(), 1);
    let saved = sessions[0].context().unwrap();
    assert_eq!(saved.session_id, ctx.session_id);
    assert!(saved.is_completed());
    assert_eq!(saved.current_topic_index, 1);

    let history = storage
        .get_assessment_history(saved.session_id)
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].topic_id, "final-topic");
    assert_eq!(history[0].score, 90.0);
    assert_eq!(history[0].verdict, "pass");
    assert_eq!(history[0].attempts, 1);
}
