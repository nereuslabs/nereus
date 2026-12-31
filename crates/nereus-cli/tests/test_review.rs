use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use uuid::Uuid;

fn run_review(input: &[u8], db_path: &Path) -> Output {
    run_review_with_args(input, db_path, &[])
}

fn run_review_with_args(input: &[u8], db_path: &Path, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_nereus"))
        .arg("--db")
        .arg(db_path)
        .arg("review")
        .args(args)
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

fn assert_review_omits(output: &Output, sentinels: &[&str]) {
    for (stream, bytes) in [("stdout", &output.stdout), ("stderr", &output.stderr)] {
        let text = String::from_utf8_lossy(bytes);
        for sentinel in sentinels {
            assert!(!text.contains(sentinel), "{stream} exposed {sentinel}");
        }
    }
}

#[test]
fn review_raw_source_with_compiler_stderr_file() {
    let db = unused_db_path();
    let fixture = std::env::temp_dir().join(format!("nereus review evidence {}", Uuid::new_v4()));
    std::fs::create_dir(&fixture).unwrap();
    let evidence_name = "nereus accepted evidence sentinel.txt";
    let stderr_file = fixture.join(evidence_name);
    let args = [
        "--input",
        "rust",
        "--compiler-stderr-file",
        stderr_file.to_str().unwrap(),
    ];
    let source = b"fn copy(value: String) -> String { value.clone() }";
    let diagnostic_message = "nereus-accepted-diagnostic-sentinel";
    let diagnostic_path = "nereus-accepted-source-sentinel/input.rs";
    let stderr = format!("error[E0308]: {diagnostic_message}\n --> {diagnostic_path}:7:3\n");
    std::fs::write(&stderr_file, stderr).unwrap();

    let output = run_review_with_args(source, &db, &args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_review_omits(
        &output,
        &[evidence_name, diagnostic_message, diagnostic_path],
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["code_review"]["findings"][0]["rule_id"],
        "CLONE_USAGE"
    );
    assert_eq!(
        report["compiler_diagnostics"],
        json!({
            "status": "caller_supplied",
            "findings": [{ "level": "error", "code": "E0308", "line": 7, "column": 3 }]
        })
    );

    std::fs::write(&stderr_file, vec![b' '; 32 * 1024]).unwrap();
    assert!(run_review_with_args(source, &db, &args).status.success());

    let directory = run_review_with_args(
        b"",
        &db,
        &[
            "--input",
            "rust",
            "--compiler-stderr-file",
            fixture.to_str().unwrap(),
        ],
    );
    assert!(!directory.status.success());
    assert!(String::from_utf8_lossy(&directory.stderr)
        .contains("compiler stderr must be a regular file"));
    assert!(!db.parent().unwrap().exists());
    std::fs::remove_dir_all(fixture).unwrap();
}

fn assert_compiler_stderr_rejected(
    evidence_name: &str,
    payload_sentinel: &str,
    bytes: &[u8],
    expected_error: &str,
) {
    let db = unused_db_path();
    let fixture = std::env::temp_dir().join(format!("nereus review evidence {}", Uuid::new_v4()));
    std::fs::create_dir(&fixture).unwrap();
    let stderr_file = fixture.join(evidence_name);
    std::fs::write(&stderr_file, bytes).unwrap();
    let output = run_review_with_args(
        b"",
        &db,
        &[
            "--input",
            "rust",
            "--compiler-stderr-file",
            stderr_file.to_str().unwrap(),
        ],
    );
    std::fs::remove_dir_all(fixture).unwrap();

    assert!(!output.status.success());
    assert_review_omits(&output, &[evidence_name, payload_sentinel]);
    assert!(output.stdout.is_empty());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(expected_error), "{error}");
    assert!(!db.parent().unwrap().exists());
}

#[test]
fn review_rejects_oversized_compiler_stderr_without_disclosing_it() {
    let payload_sentinel = "nereus-oversized-diagnostic-sentinel";
    let mut bytes = payload_sentinel.as_bytes().to_vec();
    bytes.resize(32 * 1024 + 1, b' ');
    assert_compiler_stderr_rejected(
        "nereus oversized evidence sentinel.txt",
        payload_sentinel,
        &bytes,
        "compiler stderr file exceeds 32768 bytes",
    );
}

#[test]
fn review_rejects_invalid_utf8_compiler_stderr_without_disclosing_it() {
    let payload_sentinel = "nereus-invalid-utf8-diagnostic-sentinel";
    let mut bytes = payload_sentinel.as_bytes().to_vec();
    bytes.push(0xff);
    assert_compiler_stderr_rejected(
        "nereus invalid utf8 evidence sentinel.txt",
        payload_sentinel,
        &bytes,
        "expected UTF-8 compiler stderr",
    );
}

#[test]
fn review_rejects_compiler_stderr_file_with_json_before_reading_stdin() {
    let missing = unused_db_path();
    let mut child = Command::new(env!("CARGO_BIN_EXE_nereus"))
        .args(["review", "--compiler-stderr-file"])
        .arg(&missing)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let exited = loop {
        if child.try_wait().unwrap().is_some() {
            break true;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            break false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(exited, "input-mode validation must precede reading stdin");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("--compiler-stderr-file requires --input rust"));
}

#[test]
fn review_accepts_raw_rust_and_prints_a_plain_socratic_report() {
    let db = unused_db_path();
    let source = "fn copy(value: String) -> String { value.clone() }";
    let output = run_review_with_args(
        source.as_bytes(),
        &db,
        &["--input", "rust", "--format", "text"],
    );
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Static code review"));
    assert!(text.contains("1:42 [Warning] Explicit invocation of .clone() detected"));
    assert!(text.contains("Consider whether data ownership must be duplicated"));
    assert!(text.contains("No compiler evidence supplied."));
    assert!(!text.contains(source));

    let raw_json = run_review_with_args(source.as_bytes(), &db, &["--input", "rust"]);
    assert!(raw_json.status.success());
    let request = json!({ "source": source }).to_string();
    let explicit_json = run_review_with_args(
        request.as_bytes(),
        &db,
        &["--input", "json", "--format", "json"],
    );
    assert!(explicit_json.status.success());
    assert_eq!(raw_json.stdout, explicit_json.stdout);
    assert_eq!(
        explicit_json.stdout,
        run_review(request.as_bytes(), &db).stdout
    );
    assert!(!db.parent().unwrap().exists());
}

#[test]
fn review_text_preserves_caller_diagnostics_after_invalid_source() {
    let db = unused_db_path();
    let request = json!({
        "source": "fn invalid_source(",
        "compiler_stderr": "error[E0308]: \u{1b}[1mprivate message\n --> private/path.rs:7:3",
    })
    .to_string();
    let output = run_review_with_args(request.as_bytes(), &db, &["--format", "text"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("The Rust source could not be parsed."));
    assert!(text.contains("Caller-supplied, unverified findings"));
    assert!(text.contains("error E0308 at 7:3"));
    for private in ["private", "invalid_source", "\u{1b}"] {
        assert!(!text.contains(private));
    }
    assert!(!db.parent().unwrap().exists());
}

#[test]
fn review_raw_source_rejects_non_utf8_and_enforces_the_existing_source_limit() {
    let db = unused_db_path();
    let oversized = "x".repeat(16 * 1024 + 1);
    for (input, expected) in [
        (
            b"fn secret() {}\xff".as_slice(),
            "expected UTF-8 Rust source",
        ),
        (oversized.as_bytes(), "review source exceeds"),
    ] {
        let output = run_review_with_args(input, &db, &["--input", "rust"]);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains("secret"));
    }
    assert!(!db.parent().unwrap().exists());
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
