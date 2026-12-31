//! Standard input and report formatting for local submission review.

use crate::args::{ReviewArgs, ReviewFormat, ReviewInput};
use anyhow::{anyhow, bail, ensure, Context, Result};
use nereus_agents::review::{
    review_submission, CodeReview, CompilerEvidence, DiagnosticFinding, ReviewReport,
    ReviewRequest, MAX_COMPILER_STDERR_BYTES,
};
use nereus_core::models::PedagogicalSmell;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

const MAX_REQUEST_BYTES: usize = 64 * 1024;
const INVALID_REQUEST: &str =
    "expected a JSON object with a source string and optional compiler_stderr string";

pub async fn review_command(args: &ReviewArgs) -> Result<()> {
    review_with_evidence(args, None).await
}

/// Review Rust source from stdin alongside an explicitly supplied local stderr file.
pub async fn review_with_compiler_stderr_file(args: &ReviewArgs, path: &Path) -> Result<()> {
    ensure!(
        args.input == ReviewInput::Rust,
        "--compiler-stderr-file requires --input rust"
    );
    let file = open_regular_file(
        path,
        "compiler stderr",
        "compiler stderr must be a regular file",
    )?;
    let bytes = read_bounded_input(
        file,
        MAX_COMPILER_STDERR_BYTES,
        "compiler stderr file",
        "could not read the compiler stderr file",
    )?;
    let stderr = String::from_utf8(bytes).context("expected UTF-8 compiler stderr")?;
    review_with_evidence(args, Some(stderr)).await
}

async fn review_with_evidence(args: &ReviewArgs, compiler_stderr: Option<String>) -> Result<()> {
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
            compiler_stderr,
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
    read_bounded_input(input, MAX_REQUEST_BYTES, "review request", read_error)
}

fn read_bounded_input(
    input: impl Read,
    limit: usize,
    name: &'static str,
    read_error: &'static str,
) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .context(read_error)?;
    if bytes.len() > limit {
        bail!("{name} exceeds {limit} bytes");
    }
    Ok(bytes)
}

pub(crate) fn open_regular_file(path: &Path, name: &str, type_error: &str) -> Result<File> {
    ensure!(
        path.metadata()
            .with_context(|| format!("could not access the {name} file"))?
            .is_file(),
        "{type_error}"
    );
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Do not block if a FIFO replaces the path after the initial check.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .with_context(|| format!("could not open the {name} file"))?;
    ensure!(
        file.metadata()
            .with_context(|| format!("could not inspect the {name} file"))?
            .is_file(),
        "{type_error}"
    );
    Ok(file)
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
