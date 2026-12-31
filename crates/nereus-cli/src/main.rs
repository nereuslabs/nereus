//! Nereus 2.0 — The Terminal-First AI Programming Mentor Built in Rust
//! Copyright (c) 2026 Nereus Labs. Licensed under the MIT License.

#![deny(warnings)]

use anyhow::Result;
use clap::{value_parser, Arg, CommandFactory, FromArgMatches};
use nereus_cli::{review_with_compiler_stderr_file, run, Cli, Commands};
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    // Keep the file option on the executable without changing the public ReviewArgs type.
    let matches = Cli::command()
        .mut_subcommand("review", |command| {
            command.arg(
                Arg::new("compiler-stderr-file")
                    .long("compiler-stderr-file")
                    .value_name("FILE")
                    .value_parser(value_parser!(PathBuf))
                    .help(
                        "Read caller-supplied compiler stderr from a local file with --input rust",
                    ),
            )
        })
        .get_matches();
    let stderr_file = matches
        .subcommand_matches("review")
        .and_then(|review| review.get_one::<PathBuf>("compiler-stderr-file"));
    let args = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    if let (Some(Commands::Review(review)), Some(path)) = (&args.command, stderr_file) {
        return review_with_compiler_stderr_file(review, path).await;
    }
    run(args).await
}
