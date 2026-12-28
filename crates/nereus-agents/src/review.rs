//! Local submission review with independent advisory reviewers.

use nereus_core::models::PedagogicalSmell;
use nereus_sandbox::ast::AstInspectionError;
use nereus_sandbox::{AstInspector, DiagnosticLevel, DiagnosticParser};
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

const MAX_SOURCE_BYTES: usize = 16 * 1024;
const MAX_COMPILER_STDERR_BYTES: usize = 32 * 1024;
const MAX_SOURCE_TOKENS: usize = 256;
const AST_WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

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
    InvalidSyntax,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "status", content = "findings")]
pub enum CompilerEvidence {
    NotProvided,
    /// Parsed from caller-supplied text. Its origin and association with the source are unverified.
    CallerSupplied(Vec<DiagnosticFinding>),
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

    let (code_report, code_worker) = tokio::sync::oneshot::channel();
    // Rust's grammar can recurse even on short input. Reserve a fixed stack for the
    // token-bounded AST parser and visitor without enlarging the runtime's other workers.
    let _worker = std::thread::Builder::new()
        .name("nereus-code-review".to_owned())
        .stack_size(AST_WORKER_STACK_BYTES)
        .spawn(move || {
            let review = match AstInspector::inspect_with_token_limit(&source, MAX_SOURCE_TOKENS) {
                Ok(findings) => CodeReview::Parsed(findings),
                Err(AstInspectionError::InvalidSyntax) => CodeReview::InvalidSyntax,
                Err(AstInspectionError::TokenLimitExceeded) => CodeReview::Unavailable,
            };
            let _ = code_report.send(review);
        });
    let diagnostic_worker = tokio::task::spawn_blocking(move || {
        let Some(stderr) = compiler_stderr else {
            return CompilerEvidence::NotProvided;
        };
        let findings = DiagnosticParser::parse(&stderr)
            .into_iter()
            .map(|diagnostic| DiagnosticFinding {
                level: diagnostic.level,
                code: diagnostic.code,
                line: diagnostic.span.as_ref().map(|span| span.line),
                column: diagnostic.span.map(|span| span.column),
            })
            .collect();
        CompilerEvidence::CallerSupplied(findings)
    });
    let (code_review, compiler_diagnostics) = tokio::join!(code_worker, diagnostic_worker);
    Ok(ReviewReport {
        code_review: code_review.unwrap_or(CodeReview::Unavailable),
        compiler_diagnostics: compiler_diagnostics.unwrap_or(CompilerEvidence::Unavailable),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
