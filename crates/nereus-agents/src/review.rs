//! Local submission review with independent advisory reviewers.

use nereus_core::models::PedagogicalSmell;
use nereus_sandbox::ast::AstInspectionError;
use nereus_sandbox::{AstInspector, DiagnosticLevel, DiagnosticParser};
use serde::{Deserialize, Deserializer, Serialize};
use std::thread;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::{oneshot, Semaphore};
use tokio::time::{timeout_at, Instant};

const MAX_SOURCE_BYTES: usize = 16 * 1024;
/// Maximum size of caller-supplied compiler stderr, in bytes.
pub const MAX_COMPILER_STDERR_BYTES: usize = 32 * 1024;
const MAX_SOURCE_TOKENS: usize = 256;
const AST_WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;
const MAX_FINDINGS: usize = 32;
const WORKERS_PER_LANE: usize = 2;
const REVIEW_DEADLINE: Duration = Duration::from_secs(1);

static CODE_LANE: ReviewLane = ReviewLane::new("nereus-code-review", Some(AST_WORKER_STACK_BYTES));
static DIAGNOSTICS_LANE: ReviewLane = ReviewLane::new("nereus-compiler-evidence", None);

/// Explicit, local input to the advisory reviewers.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewRequest {
    pub source: String,
    #[serde(default, deserialize_with = "deserialize_compiler_stderr")]
    pub compiler_stderr: Option<String>,
}

fn deserialize_compiler_stderr<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(Some)
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ReviewInputError {
    #[error("review source exceeds {MAX_SOURCE_BYTES} bytes")]
    SourceTooLarge,
    #[error("review compiler_stderr exceeds {MAX_COMPILER_STDERR_BYTES} bytes")]
    CompilerStderrTooLarge,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ReviewReport {
    pub code_review: CodeReview,
    pub compiler_diagnostics: CompilerEvidence,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "status", content = "findings")]
pub enum CodeReview {
    Parsed(Vec<PedagogicalSmell>),
    ParsedTruncated(Vec<PedagogicalSmell>),
    InvalidSyntax,
    Busy,
    TimedOut,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "status", content = "findings")]
pub enum CompilerEvidence {
    NotProvided,
    /// Parsed from caller-supplied text. Its origin and association with the source are unverified.
    CallerSupplied(Vec<DiagnosticFinding>),
    /// The first findings from caller-supplied text, in parser order.
    CallerSuppliedTruncated(Vec<DiagnosticFinding>),
    Busy,
    TimedOut,
    Unavailable,
}

/// Caller-supplied compiler evidence projected onto a fixed set of metadata fields.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct DiagnosticFinding {
    pub level: DiagnosticLevel,
    pub code: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

/// Run two independent advisory lanes over a captured request within a Tokio runtime.
/// A collection deadline applies to the report. Bounded workers that are already
/// running continue until completion while retaining their lane's capacity.
pub async fn review_submission(request: ReviewRequest) -> Result<ReviewReport, ReviewInputError> {
    let ReviewRequest {
        source,
        compiler_stderr,
    } = request;
    if source.len() > MAX_SOURCE_BYTES {
        return Err(ReviewInputError::SourceTooLarge);
    }
    if compiler_stderr
        .as_ref()
        .is_some_and(|stderr| stderr.len() > MAX_COMPILER_STDERR_BYTES)
    {
        return Err(ReviewInputError::CompilerStderrTooLarge);
    }

    let deadline = Instant::now() + REVIEW_DEADLINE;
    let (code_review, compiler_diagnostics) = tokio::join!(
        collect_code_review(source, deadline),
        collect_compiler_evidence(compiler_stderr, deadline)
    );
    Ok(ReviewReport {
        code_review,
        compiler_diagnostics,
    })
}

async fn collect_code_review(source: String, deadline: Instant) -> CodeReview {
    // A dedicated stack keeps Rust grammar recursion off the Tokio worker stacks.
    let job = CODE_LANE.start(move || {
        match AstInspector::inspect_with_token_limit(&source, MAX_SOURCE_TOKENS) {
            Ok(mut findings) if findings.len() > MAX_FINDINGS => {
                findings.truncate(MAX_FINDINGS);
                CodeReview::ParsedTruncated(findings)
            }
            Ok(findings) => CodeReview::Parsed(findings),
            Err(AstInspectionError::InvalidSyntax) => CodeReview::InvalidSyntax,
            Err(AstInspectionError::TokenLimitExceeded) => CodeReview::Unavailable,
        }
    });
    match collect(job, deadline).await {
        Ok(review) => review,
        Err(LaneFailure::Busy) => CodeReview::Busy,
        Err(LaneFailure::TimedOut) => CodeReview::TimedOut,
        Err(LaneFailure::Unavailable) => CodeReview::Unavailable,
    }
}

async fn collect_compiler_evidence(stderr: Option<String>, deadline: Instant) -> CompilerEvidence {
    let Some(stderr) = stderr else {
        return CompilerEvidence::NotProvided;
    };
    let job = DIAGNOSTICS_LANE.start(move || {
        let diagnostics = DiagnosticParser::parse(&stderr);
        let truncated = diagnostics.len() > MAX_FINDINGS;
        let findings = diagnostics
            .into_iter()
            .take(MAX_FINDINGS)
            .map(|diagnostic| DiagnosticFinding {
                level: diagnostic.level,
                code: diagnostic.code,
                line: diagnostic.span.as_ref().map(|span| span.line),
                column: diagnostic.span.map(|span| span.column),
            })
            .collect();
        if truncated {
            CompilerEvidence::CallerSuppliedTruncated(findings)
        } else {
            CompilerEvidence::CallerSupplied(findings)
        }
    });
    match collect(job, deadline).await {
        Ok(evidence) => evidence,
        Err(LaneFailure::Busy) => CompilerEvidence::Busy,
        Err(LaneFailure::TimedOut) => CompilerEvidence::TimedOut,
        Err(LaneFailure::Unavailable) => CompilerEvidence::Unavailable,
    }
}

type LaneResult<T> = Result<oneshot::Receiver<(Instant, T)>, LaneFailure>;

struct ReviewLane {
    name: &'static str,
    stack_size: Option<usize>,
    capacity: Semaphore,
}

#[derive(Debug, PartialEq, Eq)]
enum LaneFailure {
    Busy,
    TimedOut,
    Unavailable,
}

impl ReviewLane {
    const fn new(name: &'static str, stack_size: Option<usize>) -> Self {
        Self {
            name,
            stack_size,
            capacity: Semaphore::const_new(WORKERS_PER_LANE),
        }
    }

    fn start<T: Send + 'static>(
        &'static self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> LaneResult<T> {
        let permit = self.capacity.try_acquire().map_err(|_| LaneFailure::Busy)?;
        let (sender, receiver) = oneshot::channel();
        let mut worker = thread::Builder::new().name(self.name.to_owned());
        if let Some(stack_size) = self.stack_size {
            worker = worker.stack_size(stack_size);
        }
        worker
            .spawn(move || {
                // The job owns its slot even if the collector has gone away.
                let _permit = permit;
                let result = work();
                let completed = Instant::now();
                let _ = sender.send((completed, result));
            })
            .map_err(|_| LaneFailure::Unavailable)?;
        Ok(receiver)
    }
}

async fn collect<T>(job: LaneResult<T>, deadline: Instant) -> Result<T, LaneFailure> {
    let (completed, result) = timeout_at(deadline, job?)
        .await
        .map_err(|_| LaneFailure::TimedOut)?
        .map_err(|_| LaneFailure::Unavailable)?;
    if completed > deadline {
        return Err(LaneFailure::TimedOut);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn deadline_preserves_completed_sibling_and_slow_worker_capacity() {
        static SLOW_LANE: ReviewLane = ReviewLane::new("review-test-slow", None);
        let (release, held) = std::sync::mpsc::channel::<()>();
        let slow = SLOW_LANE.start(move || held.recv().unwrap());
        let (sender, fast) = oneshot::channel();
        sender.send((Instant::now(), "evidence")).unwrap();

        let deadline = Instant::now();
        let (slow, fast) = tokio::join!(collect(slow, deadline), collect(Ok(fast), deadline));
        assert_eq!(slow, Err(LaneFailure::TimedOut));
        assert_eq!(fast, Ok("evidence"));
        assert_eq!(SLOW_LANE.capacity.available_permits(), WORKERS_PER_LANE - 1);
        release.send(()).unwrap();
    }

    #[tokio::test]
    async fn deadline_rejects_a_ready_result_completed_too_late() {
        let deadline = Instant::now();
        let (sender, receiver) = oneshot::channel();
        sender
            .send((deadline + Duration::from_secs(1), ()))
            .unwrap();
        assert_eq!(
            collect(Ok(receiver), deadline).await,
            Err(LaneFailure::TimedOut)
        );
    }

    #[tokio::test]
    async fn dropped_collector_keeps_capacity_reserved_until_work_finishes() {
        static LANE: ReviewLane = ReviewLane::new("review-test-capacity", None);
        let (release_cancelled, held_cancelled) = std::sync::mpsc::channel::<()>();
        let (release_active, held_active) = std::sync::mpsc::channel::<()>();

        let cancelled = LANE.start(move || held_cancelled.recv().unwrap()).unwrap();
        let active = LANE.start(move || held_active.recv().unwrap()).unwrap();
        drop(cancelled);
        assert!(matches!(LANE.start(|| ()), Err(LaneFailure::Busy)));

        release_active.send(()).unwrap();
        active.await.unwrap();
        drop(LANE.capacity.acquire().await.unwrap());
        let next = LANE.start(|| "new review").unwrap();
        assert_eq!(next.await.unwrap().1, "new review");
        release_cancelled.send(()).unwrap();
    }

    #[tokio::test]
    async fn checks_decoded_input_limits_for_library_callers() {
        for (request, expected) in [
            (
                ReviewRequest {
                    source: "🦀".repeat(MAX_SOURCE_BYTES / 4 + 1),
                    compiler_stderr: None,
                },
                ReviewInputError::SourceTooLarge,
            ),
            (
                ReviewRequest {
                    source: String::new(),
                    compiler_stderr: Some(" ".repeat(MAX_COMPILER_STDERR_BYTES + 1)),
                },
                ReviewInputError::CompilerStderrTooLarge,
            ),
        ] {
            assert_eq!(review_submission(request).await, Err(expected));
        }
    }

    #[tokio::test]
    async fn counts_flat_tokens_and_nested_groups_before_ast_parsing() {
        // fn, identifier, parameter group and body group are four tokens.
        let at_limit = format!("fn review() {{ {} }}", ";".repeat(MAX_SOURCE_TOKENS - 4));
        let too_many_flat = format!("fn review() {{ {} }}", ";".repeat(MAX_SOURCE_TOKENS - 3));
        let too_many_groups = format!(
            "fn review() {{ {}{} }}",
            "(".repeat(MAX_SOURCE_TOKENS),
            ")".repeat(MAX_SOURCE_TOKENS)
        );
        for (source, expected) in [
            (at_limit, CodeReview::Parsed(Vec::new())),
            (too_many_flat, CodeReview::Unavailable),
            (too_many_groups, CodeReview::Unavailable),
        ] {
            let report = review_submission(ReviewRequest {
                source,
                compiler_stderr: Some(String::new()),
            })
            .await
            .unwrap();
            assert_eq!(report.code_review, expected);
            assert_eq!(
                report.compiler_diagnostics,
                CompilerEvidence::CallerSupplied(Vec::new())
            );
        }
    }
}
