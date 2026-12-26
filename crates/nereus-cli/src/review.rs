//! JSON stdin boundary for local submission review.

use anyhow::{anyhow, bail, Context, Result};
use nereus_agents::review::{review_submission, ReviewRequest};
use std::io::{self, Read, Write};

const MAX_REQUEST_BYTES: usize = 64 * 1024;
const INVALID_REQUEST: &str =
    "expected a JSON object with a source string and optional compiler_stderr string";

pub async fn review_command() -> Result<()> {
    let mut input = Vec::new();
    io::stdin()
        .take((MAX_REQUEST_BYTES + 1) as u64)
        .read_to_end(&mut input)
        .context("could not read review request from stdin")?;
    if input.len() > MAX_REQUEST_BYTES {
        bail!("review request exceeds {MAX_REQUEST_BYTES} bytes");
    }
    if input.trim_ascii_start().first() != Some(&b'{') {
        bail!("{INVALID_REQUEST}");
    }
    let request: ReviewRequest =
        serde_json::from_slice(&input).map_err(|_| anyhow!("{INVALID_REQUEST}"))?;
    let report = review_submission(request).await?;
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, &report).context("could not write review report")?;
    writeln!(stdout).context("could not finish review report")?;
    Ok(())
}
