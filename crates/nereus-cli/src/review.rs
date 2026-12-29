//! Standard input and report formatting for local submission review.

use crate::args::{ReviewArgs, ReviewFormat, ReviewInput};
use anyhow::{anyhow, bail, Context, Result};
use nereus_agents::review::{
    review_submission, CodeReview, CompilerEvidence, DiagnosticFinding, ReviewReport, ReviewRequest,
};
use nereus_core::models::PedagogicalSmell;
use std::io::{self, Read, Write};

const MAX_REQUEST_BYTES: usize = 64 * 1024;
const INVALID_REQUEST: &str =
    "expected a JSON object with a source string and optional compiler_stderr string";

pub async fn review_command(args: &ReviewArgs) -> Result<()> {
    let input = read_review_input(io::stdin(), "could not read review request from stdin")?;
    let request = match args.input {
        ReviewInput::Json => {
            if input.trim_ascii_start().first() != Some(&b'{') {
                bail!("{INVALID_REQUEST}");
            }
            serde_json::from_slice(&input).map_err(|_| anyhow!("{INVALID_REQUEST}"))?
        }
        ReviewInput::Rust => ReviewRequest {
            source: String::from_utf8(input).map_err(|_| anyhow!("expected UTF-8 Rust source"))?,
            compiler_stderr: None,
        },
    };
    let report = review_submission(request).await?;
    let mut stdout = io::stdout().lock();
    match args.format {
        ReviewFormat::Json => {
            serde_json::to_writer(&mut stdout, &report).context("could not write review report")?;
            writeln!(stdout).context("could not finish review report")?;
        }
        ReviewFormat::Text => {
            write_text_report(&mut stdout, &report).context("could not write review report")?;
        }
    }
    Ok(())
}

pub(crate) fn read_review_input(input: impl Read, read_error: &'static str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input
        .take((MAX_REQUEST_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .context(read_error)?;
    if bytes.len() > MAX_REQUEST_BYTES {
        bail!("review request exceeds {MAX_REQUEST_BYTES} bytes");
    }
    Ok(bytes)
}

pub(crate) fn write_text_report(out: &mut impl Write, report: &ReviewReport) -> io::Result<()> {
    let (code_status, smells): (&str, &[PedagogicalSmell]) = match &report.code_review {
        CodeReview::Parsed(findings) if findings.is_empty() => ("No findings.", &[]),
        CodeReview::Parsed(findings) => ("Findings", findings.as_slice()),
        CodeReview::ParsedTruncated(findings) => ("Findings truncated.", findings.as_slice()),
        CodeReview::InvalidSyntax => ("The Rust source could not be parsed.", &[]),
        CodeReview::Busy => ("Review workers are busy.", &[]),
        CodeReview::TimedOut => ("The review timed out.", &[]),
        CodeReview::Unavailable => ("Review unavailable.", &[]),
    };

    writeln!(out, "Static code review")?;
    writeln!(out, "{code_status}")?;
    for smell in smells {
        // Rust AST spans use zero-based columns. Show one-based locations to learners.
        writeln!(
            out,
            "- {}:{} [{:?}] {}",
            smell.line,
            smell.column + 1,
            smell.severity,
            smell.message
        )?;
        writeln!(out, "  {}", smell.socratic_hint)?;
    }

    let (diagnostic_status, diagnostics): (&str, &[DiagnosticFinding]) =
        match &report.compiler_diagnostics {
            CompilerEvidence::NotProvided => ("No compiler evidence supplied.", &[]),
            CompilerEvidence::CallerSupplied(findings) if findings.is_empty() => {
                ("Caller-supplied, unverified. No findings.", &[])
            }
            CompilerEvidence::CallerSupplied(findings) => {
                ("Caller-supplied, unverified findings", findings.as_slice())
            }
            CompilerEvidence::CallerSuppliedTruncated(findings) => (
                "Caller-supplied, unverified findings truncated.",
                findings.as_slice(),
            ),
            CompilerEvidence::Busy => ("Review workers are busy.", &[]),
            CompilerEvidence::TimedOut => ("The review timed out.", &[]),
            CompilerEvidence::Unavailable => ("Review unavailable.", &[]),
        };

    writeln!(out, "\nCompiler diagnostics")?;
    writeln!(out, "{diagnostic_status}")?;
    for diagnostic in diagnostics {
        write!(out, "- {}", diagnostic.level)?;
        if let Some(code) = &diagnostic.code {
            write!(out, " {code}")?;
        }
        if let (Some(line), Some(column)) = (diagnostic.line, diagnostic.column) {
            write!(out, " at {line}:{column}")?;
        }
        writeln!(out)?;
    }
    Ok(())
}
