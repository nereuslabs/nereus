<div align="center">
  <img src="assets/logo.svg" width="128" height="128" alt="Nereus lighthouse" />

  <h1>Nereus</h1>

  <p>An open-source, terminal-first programming mentor written in Rust.</p>

  <p>
    <a href="https://github.com/nereuslabs/nereus/releases">Releases</a> ·
    <a href="https://nereuslabs.github.io/landing/">Project website</a> ·
    <a href="https://github.com/nereuslabs/nereus/issues">Issues</a>
  </p>
</div>

Nereus helps learners practice programming through exercises and Socratic questions. The Rust workspace contains the learning engine, terminal cockpit, and six teaching roles: Diagnostic, Coach, Tutor, Examiner, Librarian, and Adversary. The [architecture guide](docs/ARCHITECTURE.md) explains how these components fit together.

## Try Nereus

**Released alpha (v0.3.0).** After [installing the release](#install), run the deterministic terminal demo. It uses a test double for the language model and a mock exercise runner, so it needs no API key and simulates exercise results.

```sh
nereus --offline --demo
```

Use `nereus --help` to see the commands available in your release. The demo writes session data locally. Use `--db PATH` to choose a separate SQLite file.

For live inference in a learning session, set `OPENROUTER_API_KEY` and start `nereus` or run `cargo run -p nereus-cli` from a [source checkout](#contribute). The CLI uses the offline stub when no API key is configured. For key setup, see the [OpenRouter quickstart](https://openrouter.ai/docs/quickstart).

**Development preview.** The `develop` branch has a [browser exercise](playground/) that runs a bundled Rust guest through WASI Preview 1. Predict the result of `u8::checked_add` and compare it with the guest's output. Run the three preset cases from a local checkout.

### Review Rust locally

From a [development checkout](#contribute), run an offline code review or open the read-only cockpit with a Rust file of your own:

```sh
cargo run -p nereus-cli -- review --input rust --format text < submission.rs
cargo run -p nereus-cli -- cockpit --source submission.rs
```

The cockpit needs an interactive terminal. Use Tab to switch between source and guidance, Up/Down or Page Up/Page Down to scroll, and `q` to exit.

To include compiler stderr you already saved, pass its UTF-8 file with `--input rust`.

```sh
cargo run -p nereus-cli -- review --input rust --compiler-stderr-file compiler.stderr --format text < submission.rs
```

This reads the file locally and labels its diagnostic findings as caller-supplied and unverified. The file option accepts up to 32 KiB and the review does not start a compiler.

For scripts, `review` reads and writes JSON by default:

```sh
printf '%s\n' '{"source":"fn copy(value: String) -> String { value.clone() }"}' |
  cargo run -p nereus-cli -- review
```

The report keeps static source findings separate from any unverified diagnostics supplied in the optional `compiler_stderr` string. Standard input is limited to 64 KiB, with up to 16 KiB of source and 32 KiB of diagnostics. Use `cargo run -p nereus-cli -- review --help` to see the input and output options.

See the [changelog](CHANGELOG.md) for release history, the [roadmap](docs/ROADMAP.md) for planned work, and the [documentation index](docs/) for developer guides.

## Install

Download the archive and its matching `.sha256` file from the [v0.3.0 release assets](https://github.com/nereuslabs/nereus/releases/tag/v0.3.0).

| Platform | Release archive |
| --- | --- |
| Linux x86-64 | `nereus-v0.3.0-linux-x64.tar.gz` |
| macOS Apple Silicon | `nereus-v0.3.0-darwin-arm64.tar.gz` |
| Windows x86-64 | `nereus-v0.3.0-win32-x64.zip` |

On Linux, verify the download, extract the binary, and check its version:

```sh
sha256sum --check nereus-v0.3.0-linux-x64.tar.gz.sha256
tar -xzf nereus-v0.3.0-linux-x64.tar.gz
./nereus --version
```

On macOS, use `shasum -a 256 -c nereus-v0.3.0-darwin-arm64.tar.gz.sha256`. On Windows, compare the output of `Get-FileHash -Algorithm SHA256 .\nereus-v0.3.0-win32-x64.zip` to the published checksum before extracting and running `.\nereus.exe --version`. Run the demo with `./nereus` or `.\nereus.exe` from the extracted directory, or add the binary to your `PATH`.

## Contribute

Build from source with the stable Rust toolchain, then try the offline demo and run the test suite:

```sh
git clone --branch develop https://github.com/nereuslabs/nereus.git
cd nereus
cargo run -p nereus-cli -- --offline --demo
cargo test --workspace
```

Read the [contribution guide](CONTRIBUTING.md) for pull requests and quality gates, and use the [development guide](docs/DEVELOPMENT_GUIDE.md) for tooling and worktrees. Open pull requests against `develop` and review the [CI checks](https://github.com/nereuslabs/nereus/actions/workflows/ci.yml). The [cockpit PTY test](crates/nereus-cli/tests/cockpit_pty.py) can also be run locally on Linux with `python3 crates/nereus-cli/tests/cockpit_pty.py target/debug/nereus` after building the CLI.

## License

[MIT](LICENSE)
