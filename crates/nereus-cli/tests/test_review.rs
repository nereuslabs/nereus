use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use uuid::Uuid;

fn run_review(input: &[u8], db_path: &Path) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nereus"))
        .arg("--db")
        .arg(db_path)
        .arg("review")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn unused_db_path() -> std::path::PathBuf {
    std::env::temp_dir()
        .join(format!("nereus-review-{}", Uuid::new_v4()))
        .join("db.sqlite")
}

#[test]
fn review_is_deterministic_and_independent_of_sqlite() {
    let db = unused_db_path();
    let input = json!({
        "source": "fn copy(value: String) -> String { value.clone() }",
        "compiler_stderr": "error[E0308]: caller-only text\n --> private/path.rs:2:5\n"
    })
    .to_string();

    let first = run_review(input.as_bytes(), &db);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(first.stdout, run_review(input.as_bytes(), &db).stdout);
    assert!(!db.parent().unwrap().exists());

    let stdout = String::from_utf8(first.stdout).unwrap();
    assert!(!stdout.contains("caller-only"));
    assert!(!stdout.contains("private/path.rs"));
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["code_review"]["status"], "parsed");
    assert_eq!(
        report["code_review"]["findings"][0]["rule_id"],
        "CLONE_USAGE"
    );
    assert_eq!(
        report["compiler_diagnostics"],
        json!({
            "status": "caller_supplied",
            "findings": [{ "level": "error", "code": "E0308", "line": 2, "column": 5 }]
        })
    );
}

#[test]
fn review_reports_code_syntax_and_compiler_provenance_independently() {
    let db = unused_db_path();
    let report = run_review(
        br#"{"source":"fn broken(","compiler_stderr":"warning: supplied warning"}"#,
        &db,
    );
    assert!(report.status.success());
    let report: Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(report["code_review"], json!({ "status": "invalid_syntax" }));
    assert_eq!(report["compiler_diagnostics"]["status"], "caller_supplied");
    assert_eq!(
        report["compiler_diagnostics"]["findings"][0]["level"],
        "warning"
    );

    let report = run_review(b"\t\n {\"source\":\"fn clean() {}\"}", &db);
    assert!(report.status.success());
    let report: Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(
        report["code_review"],
        json!({ "status": "parsed", "findings": [] })
    );
    assert_eq!(
        report["compiler_diagnostics"],
        json!({ "status": "not_provided" })
    );

    let report = run_review(br#"{"source":"fn clean() {}","compiler_stderr":""}"#, &db);
    assert!(report.status.success());
    let report: Value = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(
        report["compiler_diagnostics"],
        json!({ "status": "caller_supplied", "findings": [] })
    );
}

#[test]
fn review_reports_when_either_lane_truncates_findings() {
    let db = unused_db_path();
    for (count, code_status, compiler_status) in [
        (32, "parsed", "caller_supplied"),
        (33, "parsed_truncated", "caller_supplied_truncated"),
    ] {
        let body = "value.clone();\n".repeat(count);
        let compiler_stderr = (1..=count).fold(String::new(), |mut stderr, line| {
            use std::fmt::Write as _;
            writeln!(stderr, "warning: caller detail\n --> scratch.rs:{line}:5").unwrap();
            stderr
        });
        let input = json!({
            "source": format!("fn duplicate(value: String) {{\n{body}}}"),
            "compiler_stderr": compiler_stderr,
        })
        .to_string();
        let output = run_review(input.as_bytes(), &db);
        assert!(output.status.success());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["code_review"]["status"], code_status);
        assert_eq!(report["compiler_diagnostics"]["status"], compiler_status);
        let smells = report["code_review"]["findings"].as_array().unwrap();
        let diagnostics = report["compiler_diagnostics"]["findings"]
            .as_array()
            .unwrap();
        assert_eq!(smells.len(), 32);
        assert_eq!(diagnostics.len(), 32);
        for (index, (smell, diagnostic)) in smells.iter().zip(diagnostics).enumerate() {
            assert_eq!(smell["line"], index + 2);
            assert_eq!(diagnostic["line"], index + 1);
        }
    }
    assert!(!db.parent().unwrap().exists());
}

#[test]
fn review_accepts_rust_scripts_with_bom_and_shebang() {
    let input = json!({
        "source": "\u{feff}#!/usr/bin/env -S rust-script (ignored by the Rust parser\n#! /* comment */ [allow(dead_code)]\nfn copy(value: String) -> String { value.clone() }"
    })
    .to_string();
    let output = run_review(input.as_bytes(), &unused_db_path());
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["code_review"]["status"], "parsed");
    assert_eq!(report["code_review"]["findings"][0]["line"], 3);
}

#[test]
fn review_handles_nested_rust_within_the_token_budget() {
    // Exercise both nested token groups and recursive type syntax without groups.
    let nested_expression = format!("fn check() {{ {}0{}; }}", "(".repeat(250), ")".repeat(250));
    let nested_type = format!("fn check() {{ let _: {}str; }}", "&".repeat(240));
    for source in [nested_expression, nested_type] {
        let input = json!({ "source": source }).to_string();
        let output = run_review(input.as_bytes(), &unused_db_path());
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["code_review"]["status"], "parsed");
    }
}

#[test]
fn review_rejects_bad_requests_without_echoing_input() {
    let db = unused_db_path();
    let malformed = br#"{"source": ["do not echo"], "unexpected": true}"#;
    let invalid_utf8 = b"{\"source\":\"\xff\"}";
    let array = br#"["fn clean() {}",""]"#;
    let null_diagnostics = br#"{"source":"fn clean() {}","compiler_stderr":null}"#;
    let duplicate_source = br#"{"source":"do not echo","source":"fn clean() {}"}"#;
    let duplicate_diagnostics =
        br#"{"source":"fn clean() {}","compiler_stderr":"","compiler_stderr":"do not echo"}"#;
    let oversized_request = vec![b' '; 64 * 1024 + 1];
    let oversized_source = json!({ "source": "x".repeat(16 * 1024 + 1) }).to_string();
    let oversized_stderr = json!({
        "source": "fn clean() {}",
        "compiler_stderr": "x".repeat(32 * 1024 + 1)
    })
    .to_string();
    for (input, expected) in [
        (malformed.as_slice(), "expected a JSON object"),
        (invalid_utf8, "expected a JSON object"),
        (array, "expected a JSON object"),
        (null_diagnostics, "expected a JSON object"),
        (duplicate_source, "expected a JSON object"),
        (duplicate_diagnostics, "expected a JSON object"),
        (oversized_request.as_slice(), "review request exceeds"),
        (oversized_source.as_bytes(), "review source exceeds"),
        (
            oversized_stderr.as_bytes(),
            "review compiler_stderr exceeds",
        ),
    ] {
        let output = run_review(input, &db);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(expected), "{stderr}");
        assert!(!stderr.contains("do not echo"), "{stderr}");
    }
    assert!(!db.parent().unwrap().exists());
}
